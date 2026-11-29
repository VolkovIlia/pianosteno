#!/usr/bin/env python3
"""Pinned CC0 music corpus ETL from OpenScore Lieder.

Downloads 50 MusicXML (.mxl) scores at one commit, verifies each archive,
normalizes notes to 480-PPQ ticks, and writes checksummed JSON + manifest.
The corpus is real Lieder for note/voice statistics, not a graded piano method.
"""
from __future__ import annotations
import hashlib, io, json, pathlib, re, time, urllib.parse, urllib.request, zipfile
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "data/music"
COUNT = 50
API = "https://api.github.com/repos/OpenScore/Lieder"

def get(url: str) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": "PianoSteno-research/0.1"})
    for attempt in range(5):
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                return r.read()
        except Exception as e:
            print("retry", url, e)
            time.sleep(5 * (attempt + 1))
    raise RuntimeError(url)

def tag(e) -> str:
    return e.tag.rsplit("}", 1)[-1]

def text(e, name, default=""):
    for c in e:
        if tag(c) == name:
            return (c.text or default).strip()
    return default

def child(e, name):
    return next((c for c in e if tag(c) == name), None)

def note_pitch(n):
    p = child(n, "pitch")
    if p is None:
        return None
    step = text(p, "step")
    alter = int(float(text(p, "alter", "0") or 0))
    octave = int(text(p, "octave", "4"))
    semis = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}
    midi = (octave + 1) * 12 + semis.get(step, 0) + alter
    return midi if 0 <= midi <= 127 else None

def score_parts(root) -> dict:
    parts = {}
    for sp in root.iter():
        if tag(sp) == "score-part":
            pid = sp.attrib.get("id", "P1")
            parts[pid] = text(sp, "part-name", pid)
    return parts

def parse_measure(measure, pid: str, divisions: int, start: int):
    cursor = 0
    last_onset = 0
    attrs = child(measure, "attributes")
    if attrs is not None:
        d = text(attrs, "divisions")
        if d:
            divisions = max(1, int(d))
    notes = []
    for n in [e for e in measure if tag(e) in ("note", "backup", "forward")]:
        if tag(n) == "backup":
            cursor -= int(text(n, "duration", "0") or 0)
            continue
        if tag(n) == "forward":
            cursor += int(text(n, "duration", "0") or 0)
            continue
        dur = int(text(n, "duration", "0") or 0)
        if child(n, "rest") is not None or dur <= 0:
            if child(n, "chord") is None:
                cursor += dur
            continue
        onset = cursor
        if child(n, "chord") is not None:
            onset = last_onset
        else:
            last_onset = cursor
            cursor += dur
        pitch = note_pitch(n)
        if pitch is not None:
            notes.append({
                "part": pid,
                "staff": int(text(n, "staff", "1") or 1),
                "voice": text(n, "voice", "1"),
                "onset": round((start + onset) * 480 / divisions),
                "duration": max(1, round(dur * 480 / divisions)),
                "pitch": pitch,
                "chord": child(n, "chord") is not None,
            })
    return notes, divisions, cursor

def parse_part(part):
    pid = part.attrib.get("id", "P1")
    divisions = 1
    measure_start = 0
    notes = []
    for measure in [e for e in part if tag(e) == "measure"]:
        got, divisions, extent = parse_measure(measure, pid, divisions, measure_start)
        notes.extend(got)
        measure_start += max(extent, 0)
    return notes

def parse_mxl(data: bytes, piece_id: str, source_url: str) -> dict:
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        names = [n for n in z.namelist() if n.lower().endswith(".xml") and "META-INF" not in n]
        if not names:
            raise ValueError("no MusicXML root")
        raw = z.read(names[0])
    root = ET.fromstring(raw)
    parts = score_parts(root)
    notes = []
    for part in [e for e in root if tag(e) == "part"]:
        notes.extend(parse_part(part))
    if not notes:
        raise ValueError("no notes")
    return {
        "schema_version": 1,
        "piece_id": piece_id,
        "composer": "",
        "title": pathlib.Path(source_url).parent.name,
        "source": "OpenScore Lieder Corpus",
        "license": "CC0-1.0",
        "source_url": source_url,
        "divisions": 480,
        "parts": parts,
        "notes": notes,
    }

def main():
    OUT.mkdir(parents=True, exist_ok=True)
    ref = json.loads(get(API + "/git/ref/heads/main"))["object"]["sha"]
    tree = json.loads(get(f"{API}/git/trees/{ref}?recursive=1"))
    paths = [x["path"] for x in tree["tree"] if x["path"].endswith(".mxl")]
    if len(paths) < COUNT:
        raise RuntimeError(f"only {len(paths)} MXL files")
    # Deterministic spread across composers instead of taking one folder.
    step = max(1, len(paths) // COUNT)
    selected = paths[::step][:COUNT]
    manifest = []
    for i, rel in enumerate(selected, 1):
        url = f"https://raw.githubusercontent.com/OpenScore/Lieder/{ref}/{urllib.parse.quote(rel, safe='/,._-()')}"
        try:
            data = get(url)
            sha = hashlib.sha256(data).hexdigest()
            piece_id = pathlib.Path(rel).stem
            parsed = parse_mxl(data, piece_id, url)
        except Exception as e:
            print("skip", rel, e)
            continue
        parts = pathlib.Path(rel).parts
        parsed["composer"] = parts[1] if len(parts) > 1 else ""
        parsed["title"] = parts[-2] if len(parts) > 2 else piece_id
        note_bytes = (json.dumps(parsed, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
        note_sha = hashlib.sha256(note_bytes).hexdigest()
        (OUT / f"{piece_id}.jsonl").write_bytes(note_bytes)
        manifest.append({
            "piece_id": piece_id, "composer": parsed["composer"], "title": parsed["title"],
            "part_count": len(parsed["parts"]), "notes": len(parsed["notes"]),
            "mxl_url": url, "mxl_sha256": sha, "notes_sha256": note_sha,
            "license": "CC0-1.0", "source": "OpenScore Lieder Corpus",
            "transformation": "MXL unzip; MusicXML note/backup/forward/chord parse; ticks at 480 PPQ",
        })
        print(i, piece_id, len(parsed["notes"]), sha[:10])
        time.sleep(0.15)
    (OUT / "manifest.json").write_text(json.dumps({
        "schema_version": 1, "source": "OpenScore Lieder Corpus", "repo": "https://github.com/OpenScore/Lieder",
        "revision": ref, "license": "CC0-1.0", "retrieved_at": "2026-11-30",
        "transformation": "see entries", "pieces": manifest,
    }, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print("wrote", len(manifest), "pieces")

if __name__ == "__main__":
    main()

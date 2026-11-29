#!/usr/bin/env python3
"""Reproducible fetch of public-domain Russian held-out documents.

Pinned Wikisource chapter pages, PD-old (Dostoevsky died 1881). The script
retries with backoff and writes data/texts/manifest.json with SHA-256 and size.
It does not alter the train/held-out split in data/manifest.json.
"""
from __future__ import annotations
import hashlib, html, json, pathlib, re, time, urllib.parse, urllib.request

BASE = "https://ru.wikisource.org/w/api.php"
TITLES = [
    "Преступление и наказание (Достоевский)/Часть I/Глава I",
    "Преступление и наказание (Достоевский)/Часть I/Глава II",
    "Преступление и наказание (Достоевский)/Часть II/Глава I",
    "Преступление и наказание (Достоевский)/Часть III/Глава I",
    "Преступление и наказание (Достоевский)/Часть V/Глава I",
]
ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "data/texts"
OUT.mkdir(parents=True, exist_ok=True)

def strip_html(s: str) -> str:
    s = re.sub(r"<script.*?</script>", "", s, flags=re.S | re.I)
    s = re.sub(r"<style.*?</style>", "", s, flags=re.S | re.I)
    s = re.sub(r"<sup.*?</sup>", "", s, flags=re.S | re.I)
    s = re.sub(r"<[^>]+>", "", s)
    s = html.unescape(s)
    s = re.sub(r"\n{3,}", "\n\n", s)
    lines = s.strip().splitlines()
    while lines and ("→" in lines[0] or "Преступление и наказание" in lines[0] or "автор" in lines[0]):
        lines.pop(0)
    while lines and ("→" in lines[-1] or "Преступление и наказание" in lines[-1]):
        lines.pop()
    return "\n".join(lines).strip() + "\n"

def fetch(title: str) -> str:
    q = urllib.parse.urlencode({
        "action": "parse", "page": title, "prop": "text",
        "format": "json", "formatversion": "2", "disableeditsection": "1",
    })
    req = urllib.request.Request(BASE + "?" + q, headers={"User-Agent": "PianoSteno-research/0.1 (offline ETL)"})
    last = None
    for attempt in range(6):
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                return json.load(r)["parse"]["text"]
        except Exception as e:  # rate limits are transient
            last = e
            time.sleep(min(60, 5 * 2**attempt))
    raise RuntimeError(f"failed {title}: {last}")

records = []
for i, title in enumerate(TITLES, 1):
    text = strip_html(fetch(title))
    p = OUT / f"dostoevsky_ch{i}.txt"
    p.write_text(text, encoding="utf-8")
    records.append({
        "file": str(p.relative_to(ROOT)),
        "title": title,
        "url": BASE + "?" + urllib.parse.urlencode({"action": "parse", "page": title, "prop": "text", "format": "json"}),
        "sha256": hashlib.sha256(text.encode()).hexdigest(),
        "chars": len(text),
        "license": "PD-old (author died 1881)",
        "source": "ru.wikisource.org",
        "retrieved_at": "2026-11-29",
    })
    print(i, len(text), records[-1]["sha256"][:12])
    time.sleep(12)
(OUT / "manifest.json").write_text(json.dumps(records, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

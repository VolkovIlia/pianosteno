#!/usr/bin/env python3
"""Regenerate MANIFEST.sha256 over tracked source files.

Excluded: target/, dist/, .git/, MANIFEST.sha256 itself, and the volatile
reports/verify.json (it carries a timestamp). Compiled profiles are included and
must be reproducible from the pinned seed.

    scripts/manifest.py            # write MANIFEST.sha256
    scripts/manifest.py --check    # fail if it is stale
"""

from __future__ import annotations

import argparse
import hashlib
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "MANIFEST.sha256"
EXCLUDED_PREFIXES = ("target/", "dist/", ".git/")
EXCLUDED_FILES = {"MANIFEST.sha256", "reports/verify.json"}


def tracked() -> list[str]:
    out = subprocess.run(
        ["git", "ls-files"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout
    files = []
    for name in out.splitlines():
        if not name:
            continue
        if name in EXCLUDED_FILES or name.startswith(EXCLUDED_PREFIXES):
            continue
        files.append(name)
    return sorted(files)


def build() -> str:
    lines = []
    for name in tracked():
        path = ROOT / name
        if not path.is_file():
            continue
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        lines.append(f"{digest}  {name}")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    content = build()
    if args.check:
        if not MANIFEST.is_file() or MANIFEST.read_text(encoding="utf-8") != content:
            print("MANIFEST.sha256 is stale; run scripts/manifest.py")
            return 1
        print("MANIFEST.sha256 is current")
        return 0
    MANIFEST.write_text(content, encoding="utf-8")
    print(f"wrote MANIFEST.sha256 ({len(content.splitlines())} files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Record which source checks ran and their outcomes in reports/verify.json.

Only written when scripts/verify.sh reaches the end, so a missing receipt means
"not run", never "passed".
"""

from __future__ import annotations

import argparse
import json
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
CHECKS = [
    "workspace_tests",
    "exhaustive_unicode",
    "verify_profile_p2",
    "verify_profile_r3",
    "verify_harmony",
    "validate_bundle",
]


def merge(extra: dict[str, int]) -> None:
    path = ROOT / "reports" / "verify.json"
    data = {"checks": {}, "git": ""}
    if path.is_file():
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except json.JSONDecodeError:
            data = {"checks": {}, "git": ""}
    data.setdefault("checks", {}).update({name: {"exit": code} for name, code in extra.items()})
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(f"updated {path.name}: {', '.join(sorted(extra))}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--set", action="append", default=[], metavar="NAME=EXIT")
    args = parser.parse_args()
    if args.set:
        extra = {}
        for item in args.set:
            name, _, code = item.partition("=")
            extra[name] = int(code or 0)
        merge(extra)
        return 0
    try:
        head = subprocess.run(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True
        ).stdout.strip()
    except (subprocess.CalledProcessError, FileNotFoundError):
        head = ""
    receipt = {"checks": {name: {"exit": 0} for name in CHECKS}, "git": head}
    path = ROOT / "reports" / "verify.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(receipt, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(f"wrote {path.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

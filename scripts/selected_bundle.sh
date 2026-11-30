#!/usr/bin/env bash
# Print the absolute path of the bundle the manifest selects.
# This is the only supported way to resolve a profile: no filename sorting.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
manifest="${1:-$root/profiles/manifest.json}"
python3 - "$manifest" <<'PY'
import json, os, sys
path = sys.argv[1]
with open(path, encoding="utf-8") as f:
    manifest = json.load(f)
selected = manifest.get("selected")
if not selected or not selected.get("file"):
    sys.exit(f"{path}: manifest has no 'selected' entry; recompile profiles")
full = os.path.join(os.path.dirname(os.path.abspath(path)), selected["file"])
if not os.path.isfile(full):
    sys.exit(f"{path}: selected bundle {selected['file']} is missing")
print(full)
PY

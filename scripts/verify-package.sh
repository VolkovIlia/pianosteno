#!/usr/bin/env bash
# Extract a release tarball somewhere outside the repository and prove it works
# on its own: checksums, CLI, profile validation and a text round trip.
set -euo pipefail

TARBALL="${1:?usage: verify-package.sh <tarball>}"
TARBALL="$(cd "$(dirname "$TARBALL")" && pwd)/$(basename "$TARBALL")"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { echo "PASS: $*"; }

tar -xzf "$TARBALL" -C "$WORK"
PKG="$(find "$WORK" -maxdepth 1 -mindepth 1 -type d | head -1)"
[ -n "$PKG" ] || fail "tarball has no top-level directory"

cd /tmp
( cd "$PKG" && sha256sum -c SHA256SUMS --quiet ) || fail "checksum verification"
ok "checksums match"

"$PKG/bin/pianosteno-cli" --help >/dev/null || fail "--help"
ok "CLI starts"

[ -x "$PKG/bin/pianosteno-desktop" ] || fail "desktop binary missing"
[ -x "$PKG/bin/pianosteno-ime-service" ] || fail "IME service binary missing"
"$PKG/bin/pianosteno-ime-service" --help >/dev/null || fail "IME service --help"
ok "desktop and IME service start"

for f in fixtures/frequency_sample.tsv docs/15_UIUX_CONTRACT.md \
         docs/16_PLATFORM_ADAPTERS.md docs/05_SYSTEM_IME.md \
         packaging/systemd/pianosteno-ime.service scripts/install-ime-user.sh \
         package-manifest.json; do
    [ -f "$PKG/$f" ] || fail "required packaged file missing: $f"
done
ok "fixtures, UI/platform docs, systemd unit, install script and manifest present"

python3 - "$PKG/package-manifest.json" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    m = json.load(f)
assert m["ime"]["fcitx_addon"] in ("BUILT", "NOT_BUILT"), m
assert m["tsf"] == "NOT_BUILT" and m["imk"] == "NOT_BUILT", m
assert m["binaries"], m
PY
ok "package manifest is honest about the Fcitx/TSF/IMK build state"

BUNDLE="$(python3 - "$PKG/profiles/manifest.json" "$PKG" <<'PY'
import json, os, sys
manifest, root = sys.argv[1], sys.argv[2]
with open(manifest, encoding="utf-8") as f:
    sel = json.load(f)["selected"]
print(os.path.join(root, "profiles", sel["file"]))
PY
)"
[ -f "$BUNDLE" ] || fail "packaged selected bundle is missing"
"$PKG/bin/pianosteno-cli" validate-bundle --bundle "$BUNDLE" >/dev/null || fail "validate-bundle"
ok "selected bundle validates"

"$PKG/bin/pianosteno-cli" verify-profile --profile R3 >/dev/null || fail "verify-profile R3"
ok "carrier profile verifies"

DIGITS="$("$PKG/bin/pianosteno-cli" encode --text "я не знаю." --profile R3 --lexicon "$BUNDLE" | python3 -c 'import json,sys; print(json.load(sys.stdin)["digits"])')"
[ -n "$DIGITS" ] || fail "encode produced nothing"
ok "encode smoke"

REPLAY="$WORK/smoke.replay.jsonl"
"$PKG/bin/pianosteno-cli" encode --text "я не знаю." --profile R3 --lexicon "$BUNDLE" --replay "$REPLAY" >/dev/null     || fail "replay export"
TEXT="$("$PKG/bin/pianosteno-cli" decode --replay "$REPLAY" --profile R3 --lexicon "$BUNDLE")"
[ "$TEXT" = "я не знаю." ] || fail "decode returned \"$TEXT\""
ok "encode -> replay -> decode round trip"


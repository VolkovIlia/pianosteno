#!/usr/bin/env bash
# Deterministic Linux release package. No audio, model weights or private data.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
TAG="v${VERSION}"
NAME="pianosteno-${VERSION}-linux-x86_64"
OUT="dist/${NAME}"
BUNDLE="$(scripts/selected_bundle.sh)"

if [ "${SKIP_TAG_CHECK:-0}" != "1" ]; then
    if ! git tag --points-at HEAD | grep -qx "$TAG"; then
        echo "error: HEAD is not tagged $TAG (set SKIP_TAG_CHECK=1 to override)" >&2
        exit 1
    fi
fi

rm -rf "$OUT" "dist/${NAME}.tar.gz" "dist/${NAME}.tar.gz.sha256"
mkdir -p "$OUT/bin" "$OUT/profiles" "$OUT/data/music" "$OUT/docs" "$OUT/reports" "$OUT/scripts"

cargo build --release -p pianosteno-cli -p pianosteno-desktop -p pianosteno-ime-service
install -m 0755 target/release/pianosteno-cli "$OUT/bin/"
install -m 0755 target/release/pianosteno-desktop "$OUT/bin/"
install -m 0755 target/release/pianosteno-ime-service "$OUT/bin/"
mkdir -p "$OUT/fixtures" "$OUT/lib/fcitx5" "$OUT/share/fcitx5/addon" "$OUT/share/fcitx5/inputmethod" "$OUT/share/fcitx5/icons" "$OUT/packaging/systemd" "$OUT/scripts"
cp fixtures/frequency_sample.tsv "$OUT/fixtures/"
cp packaging/systemd/pianosteno-ime.service "$OUT/packaging/systemd/"
cp scripts/install-ime-user.sh "$OUT/scripts/"
cp 05_SYSTEM_IME.md "$OUT/docs/05_SYSTEM_IME.md" 2>/dev/null || true

FCITX_STATUS="NOT_BUILT"
FCITX_REASON="scripts/build-fcitx5-addon.sh did not produce .deps/build-fcitx5/libpianosteno.so"
if [ -f .deps/build-fcitx5/libpianosteno.so ]; then
    install -m 0755 .deps/build-fcitx5/libpianosteno.so "$OUT/lib/fcitx5/"
    cp packaging/fcitx5/pianosteno-addon.conf "$OUT/share/fcitx5/addon/" 2>/dev/null || \
        cp packaging/fcitx5/pianosteno-addon.conf.in "$OUT/share/fcitx5/addon/pianosteno-addon.conf"
    cp packaging/fcitx5/pianosteno.conf "$OUT/share/fcitx5/inputmethod/" 2>/dev/null || \
        cp packaging/fcitx5/pianosteno.conf.in "$OUT/share/fcitx5/inputmethod/pianosteno.conf"
    cp packaging/fcitx5/fcitx-pianosteno.svg "$OUT/share/fcitx5/icons/" 2>/dev/null || true
    FCITX_STATUS="BUILT"
    FCITX_REASON="built by scripts/build-fcitx5-addon.sh"
fi
python3 - "$OUT/package-manifest.json" "$FCITX_STATUS" "$FCITX_REASON" <<'PY'
import json, sys
out, status, reason = sys.argv[1], sys.argv[2], sys.argv[3]
entries = {
    "schema_version": 1,
    "binaries": ["pianosteno-cli", "pianosteno-desktop", "pianosteno-ime-service"],
    "fixtures": ["fixtures/frequency_sample.tsv"],
    "docs": ["docs/15_UIUX_CONTRACT.md", "docs/16_PLATFORM_ADAPTERS.md", "docs/05_SYSTEM_IME.md"],
    "ime": {
        "service": "bin/pianosteno-ime-service",
        "systemd": "packaging/systemd/pianosteno-ime.service",
        "install": "scripts/install-ime-user.sh",
        "fcitx_addon": status,
        "fcitx_reason": reason,
    },
    "tsf": "NOT_BUILT",
    "imk": "NOT_BUILT",
}
with open(out, "w", encoding="utf-8") as f:
    json.dump(entries, f, ensure_ascii=False, indent=2, sort_keys=True)
    f.write("\n")
PY

for f in LICENSE README.md AGENTS.md DECISIONS.md EVIDENCE.md BENCHMARKS.md STATUS.json STATUS.md MANIFEST.sha256; do
    cp "$f" "$OUT/"
done

# Only the manifest-selected bundle ships, plus the manifest that pins it.
cp profiles/manifest.json profiles/README.md "$OUT/profiles/"
cp "$BUNDLE" "$OUT/profiles/"

cp data/manifest.json data/LICENSE.md "$OUT/data/"
cp data/texts/manifest.json "$OUT/data/"
cp data/music/manifest.json data/music/README.md "$OUT/data/music/"
cp data/music/*.jsonl "$OUT/data/music/"
cp -r docs/. "$OUT/docs/"
cp scripts/verify-package.sh "$OUT/scripts/"
cp reports/deadlion-issue-fixes.md "$OUT/reports/" 2>/dev/null || true

(cd "$OUT" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)

tar -C dist --sort=name --mtime='UTC 1970-01-01' --owner=0 --group=0 --numeric-owner \
    -cf - "$NAME" | gzip -n > "dist/${NAME}.tar.gz"
( cd dist && sha256sum "${NAME}.tar.gz" > "${NAME}.tar.gz.sha256" )
echo "wrote dist/${NAME}.tar.gz (fcitx addon: ${FCITX_STATUS})"
cat "dist/${NAME}.tar.gz.sha256"

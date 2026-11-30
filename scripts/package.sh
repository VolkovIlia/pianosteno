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

cargo build --release -p pianosteno-cli -p pianosteno-desktop
install -m 0755 target/release/pianosteno-cli "$OUT/bin/"
install -m 0755 target/release/pianosteno-desktop "$OUT/bin/"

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
echo "wrote dist/${NAME}.tar.gz"
cat "dist/${NAME}.tar.gz.sha256"

#!/usr/bin/env bash
# Local Linux release bundle. No audio, model weights or private corpora.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
NAME="pianosteno-${VERSION}-linux-x86_64"
OUT="dist/${NAME}"
rm -rf "$OUT"
mkdir -p "$OUT/bin" "$OUT/profiles" "$OUT/data" "$OUT/docs" "$OUT/reports"

cargo build --release -p pianosteno-cli -p pianosteno-desktop
cp target/release/pianosteno-cli "$OUT/bin/"
cp target/release/pianosteno-desktop "$OUT/bin/"
cp LICENSE README.md AGENTS.md DECISIONS.md EVIDENCE.md BENCHMARKS.md STATUS.json "$OUT/"
cp profiles/*.json profiles/README.md "$OUT/profiles/" 2>/dev/null || true
cp data/manifest.json data/LICENSE.md "$OUT/data/"
cp data/texts/manifest.json "$OUT/data/" 2>/dev/null || true
mkdir -p "$OUT/data/music"
cp data/music/manifest.json data/music/README.md "$OUT/data/music/"
cp data/music/*.jsonl "$OUT/data/music/"
cp -r docs "$OUT/docs/"
cp reports/deadlion-pass.json reports/deadlion-pass-p45.json reports/deadlion-policy.json reports/deadlion-policy-p45.json reports/deadlion-pass-music.json reports/deadlion-policy-music.json reports/deadlion-pass-p1.json reports/deadlion-policy-p1.json reports/gui-wayland.png reports/vmpk-test.md reports/vmpk-events.log reports/vmpk-wayland.png "$OUT/reports/" 2>/dev/null || true
cp scripts/verify.sh "$OUT/"
(cd "$OUT" && sha256sum bin/pianosteno-cli bin/pianosteno-desktop profiles/*.json > SHA256SUMS)
tar -C dist -czf "dist/${NAME}.tar.gz" "$NAME"
sha256sum "dist/${NAME}.tar.gz" > "dist/${NAME}.tar.gz.sha256"
echo "wrote dist/${NAME}.tar.gz"
cat "dist/${NAME}.tar.gz.sha256"

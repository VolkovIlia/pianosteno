#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
python3 reference.py >/dev/null
python3 reference/verify_artifacts.py
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --release -p pianosteno-stenocode --test exhaustive -- --ignored
cargo run --release -p pianosteno-cli -- verify-profile --profile P2 >/dev/null
cargo run --release -p pianosteno-cli -- verify-profile --profile R3 >/dev/null
cargo run --release -p pianosteno-cli -- verify-harmony >/dev/null
BUNDLE="$(scripts/selected_bundle.sh)"
cargo run --release -p pianosteno-cli -- validate-bundle --bundle "$BUNDLE" >/dev/null
mkdir -p reports
python3 scripts/write_verify_receipt.py
echo "all checks passed"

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
cargo run --release -p pianosteno-cli -- validate-bundle --bundle profiles/transition_aware_swap-6da30aa94c25.json >/dev/null
echo "all checks passed"

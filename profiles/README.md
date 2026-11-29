# Compiled R3 dictionaries

These are deterministic artifacts from `pianosteno-cli compile --seed 42 --iterations 3000 --bpm 72`. Verify each independently before use:

```bash
cargo run --release -p pianosteno-cli -- validate-bundle --bundle profiles/transition_aware_swap-6da30aa94c25.json
```

| Bundle | Policy | Held-out coverage | Cells/word | Reduction vs literal | SHA-256 |
|---|---|---:|---:|---:|---|
| `frequency-02dc1bcefe06.json` | frequency | 80.93% | 9.009 | 45.55% | `6f5de9b6…11114` |
| `benefit_greedy-a8b76c38e6db.json` | benefit greedy | 79.98% | 8.990 | 45.67% | `ae7d4b8e…f1cf7a` |
| `transition_aware_swap-6da30aa94c25.json` | transition-aware | 79.98% | 8.990 | 45.67% | `ffcbfe9d…b701d` |

`transition_aware_swap-6da30aa94c25.json` is the default desktop/CLI bundle. It has 25,351 total entries (25,141 words), 64 R3 cells, 544 fingering steps, and 0 independent-checker violations. Its boundary proxy improved from 249,463.6528 to 248,979.6889.

Licenses: dictionary data derived from FrequencyWords is CC BY-SA 4.0; held-out texts are PD-old. See `data/LICENSE.md` and `profiles/manifest.json`. The code is AGPL-3.0-or-later. Do not assume the whole bundle is AGPL-only.

Limitations: this is one C-major symbolic carrier with a known-grid single-edit proof. It is not a hardware or human-performance certificate.

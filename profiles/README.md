# Compiled R3 dictionaries

These are deterministic artifacts from `pianosteno-cli compile --seed 42 --iterations 3000 --bpm 72`. Verify each independently before use:

```bash
cargo run --release -p pianosteno-cli -- validate-bundle --bundle "$(scripts/selected_bundle.sh)"
```

| Bundle | Policy | Held-out coverage | Cells/word | Reduction vs literal | SHA-256 |
|---|---|---:|---:|---:|---|
| `frequency-4c61ff204433.json` | frequency | 80.93% | 7.516 | 56.44% | `1101a074…8dc46` |
| `benefit_greedy-902762082799.json` | benefit_greedy | 79.98% | 7.750 | 55.08% | `af2dfdf9…2c69c` |
| `transition_aware_swap-a0f814f7369a.json` | transition_aware_swap | 79.98% | 7.750 | 55.08% | `ace411fd…f5283` |

`transition_aware_swap-a0f814f7369a.json` is the manifest's `selected` bundle and the only one the desktop and CLI resolve. `scripts/selected_bundle.sh` prints its path; nothing sorts filenames. It has 25,351 total entries (25,141 words), 64 R3 cells, 544 fingering path steps, all 1024 carrier edges certified at 72 BPM, and 0 independent-checker violations.

Licenses: dictionary data derived from FrequencyWords is CC BY-SA 4.0; held-out texts are PD-old. See `data/LICENSE.md` and `profiles/manifest.json`. The code is AGPL-3.0-or-later. Do not assume the whole bundle is AGPL-only.

Limitations: this is one C-major symbolic carrier with a known-grid single-edit proof. It is not a hardware or human-performance certificate.

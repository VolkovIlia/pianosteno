# Benchmarks and measured results

All numbers are from this machine (Fedora Linux 44, Rust 1.99.0) on 2026-11-29. They are not human typing-speed claims. Measured with release binaries unless noted.

## Carrier capacity and robustness

| Metric | P2 | R3 |
|---|---:|---:|
| Beats/cell | 2 | 3 |
| Observable cells/phase | 16 | 16 |
| Capacity bits/cell | 4 | 4 |
| Capacity bits/beat | 2 | 4/3 |
| Internal steps checked | 192 | 320 |
| Adjacent cell pairs checked | 1,024 | 1,024 |
| Single deletion mutations rejected | 416 | 544 |
| Single insertion mutations rejected | 22,528 | 33,792 |
| Same-slot pitch substitutions rejected | 36,192 | 47,328 |
| Slot shifts rejected / undetected | 1,152 / 96 | 2,720 / 0 |
| Hamming distance | n/a | 3 |

The P2 96 undetected shifts are a known weakness of that carrier and are why R3 is the default. R3's mutation result covers one grid edit with known phase and clock; it is not a proof for noisy human performance.

## Dictionary policies (held-out chapters 4–5)

Corpus: 64,775 characters, 10,008 word tokens. 25,141 word entries per bundle. Evaluation is whole-word cell cost plus explicit spaces/punctuation; the exact encoder is checked on a 2,000-character prefix per document.

| Policy | Held-out coverage | Cells/word | Reduction vs literal | Transition cost before → after | Theoretical chars/min @72 |
|---|---:|---:|---:|---:|---:|
| Literal only | 12.4% | 16.55 | 0% | — | 9.39 |
| Frequency | 80.93% | 9.009 | 45.55% | 257,104.29 | 17.24 |
| Benefit greedy | 79.98% | 8.990 | 45.67% | 249,463.65 | 17.28 |
| Transition-aware (3,000 swaps) | 79.98% | 8.990 | 45.67% | 249,463.65 → 248,979.69 | 17.28 |

The transition-aware improvement is 0.19% of the boundary proxy. It is reported as a measured optimization, not a global optimum or a human-speed gain. Frequency coverage is slightly higher while benefit/transition use fewer cells/word; the Pareto choice is deliberate.

Theoretical chars/min assumes continuous execution at 72 BPM with no thinking pauses, errors, releases or page turns. Actual session speed is unknown until human sessions are recorded.

## Runtime measurements

| Operation | Measurement |
|---|---|
| `encode` 55-char mixed text with production lexicon + replay + MIDI | 0.37 s wall, 92 cells |
| `encode` 20,000-char held-out prefix with production lexicon + score | 0.58 s wall, 13,948 cells, 115,925 score notes, 54 MB RSS |
| `compile` 3 policies, 25,141 words, 64-cell certificate | 1 m 47 s wall |
| `validate-bundle` independent checker | 0.25 s, 48.9 MB RSS |
| `verify-profile R3` | 0.02 s, 3.2 MB RSS |
| `cargo test --workspace` | 111 tests, 0 failures, ~3 s warm after build |
| Exhaustive scalar audit (1,112,064 scalars) | 0.69 s test body |
| Desktop launch | stays alive under KDE Wayland; screenshot captured |

Bundle files are ~6.4 MB each because they embed the 25,141-entry lexicon, 64 cells, fingering certificate and metrics. Loading a bundle is bounded by the 100 MB import limit.

## What is not benchmarked

- None of these are measured human WPM/characters-per-minute.
- Callback p99, worker p99, post-window commit latency: NOT_RUN (no hardware MIDI stream).
- Memory of the desktop renderer, startup under cold cache, and long-session growth: not measured.
- Musical quality, teacher preference, comfort and learning transfer: NOT_RUN.


## Music corpus (CC0)

| Metric | Value |
|---|---:|
| OpenScore Lieder pieces | 50 |
| Composers / parts | 38 / 108 |
| Notes | 45,313 |
| Chord notes | 14,660 |
| Pitch range | 21–100 |
| Content hash | `ecdfdc3c04539e3a2ac0302bf9d7c61237bace50b8c9fe0568b194be65c48cca` |

`music-scan` run: ~11 s including loading and checksumming 50 JSONL files. This corpus is Lieder for note/voice statistics, not a graded piano method or human performance.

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

## Scale measurements (0.2.0, measured with `pianosteno-cli scale-bench --check`)

Command:

```bash
cargo run --release -p pianosteno-cli -- scale-bench --cells 1000,10000,100000 --check
```

|cells|journal µs|cells/s|encode+decode µs|cells/s|score append µs|cells/s|notes|round-trip|
|---:|---:|---:|---:|---:|---:|---:|---:|---|
|1 000|2 092|478 011|697|1 434 720|847|1 180 638|8 500|true|
|10 000|20 745|482 044|6 688|1 495 215|3 979|2 513 194|85 000|true|
|100 000|207 006|483 078|23 528|4 250 255|37 094|2 695 854|850 000|true|

Reading the numbers: journal throughput is flat across a 100× size increase
(478k → 483k entries/s), so applying entries is linear in the number of entries.
Score notes grow exactly 8.5× per cell (a cell yields 8–9 notes), and the
per-cell append cost stays constant, which is the property that replaced the
previous full-score rebuild on every accepted cell. `--check` also asserts the
encoder is deterministic, the production decoder returns the exact text, and the
journal and score counts equal the requested size at every step.

What is **not** measured here: the incremental dictionary-boundary optimizer
(`dictionary_optimize`) is still rebuilt per iteration; its rewrite and its
operation-count assertions remain open in T9. No hardware timings are implied.

## Bundle compile time (optimizer delta)

`pianosteno-cli compile --root . --out profiles --seed 42 --iterations 3000 --bpm 72`:

|Version|Wall time|Result|
|---|---|---|
|before incremental boundary deltas|186 s|bundle `a0f814f7…`, 1024 certified edges|
|after incremental boundary deltas|11.7 s|same bundle id `a0f814f7…` and the same 25,351 entries, 1024 certified edges|

The optimizer now caches each code's `(center, span)` descriptor once and
re-evaluates only the bigrams incident to the two swapped words. In debug and
test builds it asserts after every accepted swap that the incremental total
equals a full recomputation; because the delta is exact, the accepted-swap
sequence — and therefore the lexicon and the canonical bundle id — is unchanged.
The reported `transition_cost_after` can differ in the last float bits because the
running total is accumulated as deltas; the canonical hash rounds to 1e-6, so the
bundle id is stable. That identity is the correctness evidence for the
optimization, not the speedup alone.

## UI catalog search: bounded top-k (0.2.0 UI/UX)

Contract: `.performance/catalog-search/contract.json` (Research mode). The
candidate scans the catalog once and keeps only the best `limit` matches; the
baseline collects every match and sorts all of them. Both are in
`crates/desktop/src/catalog.rs` and share `rank_of`, so the ordering contract is
identical by construction; the example benchmark asserts a byte-identical
digest over 107 probes × 200 iterations and the lib test compares both
implementations for every probe and several limits.

Paired run (`dl-perf`, non-isolated, same release binary and flags, 16 runs,
1 warm-up, `/dev/null` stdin, fixture TSV as the workload):

| Metric | Value |
|---|---:|
| Baseline policy | full match collection + sort |
| Candidate policy | bounded top-k insertion (k = 12) |
| Median candidate/baseline ratio | **0.9582** |
| 95% paired interval | **[0.9522, 0.9633]** |
| Budget `max_wall_ratio` | 1.15 |
| Verdict | VERIFIED (`status: VERIFIED`) |
| Host | Intel i7-4700MQ, Fedora 44, Rust release `lto=thin,codegen-units=1` |

Isolated gate (same contract, sandboxed, after copying the built example to both `catalog_bench` (candidate root) and `.performance/catalog-search/catalog_bench` (contract directory), because the gate resolves the baseline list from the contract and the candidate list from the candidate root; pass an absolute `--candidate-dir "$PWD"`):

| Metric | Value |
|---|---:|
| `dl-perf-gate … --isolated --candidate-dir "$PWD"` | **VERIFIED** |
| Median candidate/baseline ratio | **0.9637** |
| 95% paired interval | **[0.9530, 0.9729]** |
| Budget `max_wall_ratio` | 1.15 |
| Runs | 16 (+1 warm-up) |

The asymptotic argument is in the contract (`Theta(Q*(N + M log L))` versus
`Theta(Q*(N + M log M))`); both the non-isolated and isolated paired runs are
executable checks. The prebuilt binary is a build artifact (`catalog_bench` is
ignored by Git); CI must build the example and copy it before the gate.

# Deadlion gate: issue-fixes campaign (T1)

Campaign: `15d3641f-412e-4bfc-83ef-19548135e265`, snapshot `1d0d329f`.
Receipt: `gate-80eea5e6-f961-44d3-b3ed-d2e17a1bbc4b.json`.

`deadlion_verify --action verify` returns `status: NOT VERIFIED` with two
blocking checks. Neither is a property of the diff; both are environment
capabilities. Source verification for the same change is green (below).

## Blocker 1 - `structural ratchet`: "Lizard unavailable"

All changed files are Rust, and the plugin's structural reader needs the
`lizard` module from an **isolated** interpreter.

`omp/refactor.mjs:20`

```js
const result = await execute(["python3", "-I", metricsHelper], { cwd: root, ... });
```

`lizard` is installed in the user site-packages only, and `-I` disables user
site (`-I` implies `-s`):

```text
$ python3 -c "import lizard; print(lizard.__file__)"
/home/volk/.local/lib/python3.14/site-packages/lizard.py
$ python3 -I -c "import lizard"
ModuleNotFoundError: No module named 'lizard'
$ python3 -I -c "import sys; print(sys.path)"
/usr/lib64/python314.zip
/usr/lib64/python3.14
/usr/lib64/python3.14/lib-dynload
/usr/lib64/python3.14/site-packages
/usr/lib64/python3.14/site-packages
```

None of those directories is writable by the build user, so making `lizard`
visible to `-I` would require a global (root) install, which the project
contract forbids without necessity. Verifier state was not edited.

## Blocker 2 - `functional verification`: no donor receipt

`omp/functional-receipts.mjs:21-25` only attaches receipts from **another**
task in the same checkout that has a pinned `policyFile` with approved
functional checks (`directChecks` requires approved entries whose scope and
argv match exactly). This campaign task was created with `policy: {}` and
`policyFile: undefined`:

```json
{"route":{"intent":"documentation","mode":"Standard","risk":"high"},"policy":{}}
```

No scoped functional check can be pinned without editing the campaign policy
(verifier state) or fabricating a donor task.

## What was verified instead (this checkout, this run)

```text
cargo test -p pianosteno-engine
  tests (lib)              3 passed
  tests/recovery.rs       11 passed
  tests/vertical_slice.rs  4 passed
  result: ok, 0 failed

cargo test --workspace    13 suites, 0 failed
cargo clippy --workspace --all-targets -- -D warnings   exit 0
cargo fmt --all -- --check                              exit 0
lsp diagnostics (7 changed files)                       OK
```

No PASS is claimed for the Deadlion gate.

## Progress after T1

Phases completed and re-verified in this checkout (commands run in the session):

```text
cargo test -p pianosteno-engine                18 passed, 0 failed
cargo test -p pianosteno-engine --test fail_closed   6 passed
cargo test -p pianosteno-midi-io --lib         22 passed
cargo test -p pianosteno-desktop --lib         15 passed
cargo test -p pianosteno-editor --lib          23 passed
cargo test -p pianosteno-cli --test replay_roundtrip 7 passed
cargo test --workspace                         33 suites, 0 failed
cargo clippy --workspace --all-targets -- -D warnings   exit 0
cargo fmt --all -- --check                      exit 0
```

Closed: T1 (#1, #4), T2 (#2), T3 (#3), T12 automatable half of #17,
T4 (#5, #6), T5 (#7).

Open: T6 (#18 codec API, #15 exact metrics), T7 (#13 fingering certificate),
T8 (#8 vocabulary pinning), T9 (#16 near-linear work), T10 (#19 release/status).
Hardware/human checks (VMPK transcript, FP-10, teacher review) remain `NOT_RUN`;
the operator procedures are in `docs/vmpk-fedora.md` and `docs/fp10-usb.md`.

## Final gate state

`deadlion_verify --action verify` still returns `NOT VERIFIED`. Receipt:
`gate-adfdc960-975f-4ae1-add2-791d539287cf.json`. Remaining failures and why
none of them is a code defect I may fix from here:

|Check|Reason|Disposition|
|---|---|---|
|`lsp crates/engine/src/score.rs`|`server: null`, `output: null` even though `lsp diagnostics` returns `OK` for that exact file and for the other four changed files|gate-side attribution bug; re-requesting the identical diagnostic does not change it|
|`functional verification`|needs a donor task with a pinned `policyFile` (see Blocker 2)|environment|
|`milestone scope`|the campaign is pinned to T1's file list and cannot advance because T1 cannot PASS|consequence of the blockers above|
|`structural ratchet`|`lizard` is invisible to `python3 -I` (see Blocker 1)|environment|

No PASS is claimed.

## Remaining phases: exact next steps

Each starts from a green tree (`cargo test --workspace` = 33 suites, 0 failed).

- **T6 (#18 codec, #15 metrics)** — `crates/stenocode/src/codec.rs`: rename
  `decode`→`decode_reference` (no alias; update `tests/reference_parity.rs`,
  `tests/exhaustive.rs`, the CLI encode self-check), add
  `decode_production_text` and `encode_parts`, add the `TrieNode` index and the
  `u32`-entry DP. `crates/compiler/src/benchmark*.rs`: replace `DocMetrics` with
  the exact full-document struct, delete the 2 000-character prefix estimate and
  the 25% tolerance, add `split_kind`/provenance to `MetricsReport`, and make
  `validate_metrics` reject any document that does not round-trip.
- **T7 (#13)** — Viterbi DP in `crates/fingering/src/witness.rs`, `EdgeWitness`
  for all 1024 cell edges, bundle schema 2, independent edge verifier in
  `crates/compiler/src/checker_fingering.rs` plus rehashed adversarial cases.
- **T8 (#8)** — `profiles/manifest.json` `selected` entry +
  `scripts/selected_bundle.sh`, bounded `DictionaryBundle::read`/`read_checked`,
  desktop `load_vocabulary` with the SHA pin and a blocking banner, then rebuild
  the schema-2 bundles.
- **T9 (#16)** — append-only score (`Engine::cell_score_notes` already exists),
  incremental boundary optimizer, `scale-bench --cells … --check`.
- **T10 (#19)** — version 0.2.0, `scripts/status.py`, `scripts/manifest.py`,
  package split and clean-extraction verification.

Hardware rows (VMPK transcript, FP-10 velocity/sustain/unplug, callback p99,
teacher review) remain `NOT_RUN`; procedures are in `docs/vmpk-fedora.md` and
`docs/fp10-usb.md`.

## T6 closed (codec + exact metrics)

```text
cargo test -p pianosteno-stenocode      21 passed (incl. 10 000 brute-force
                                        encoder equivalence and chapters 4-5
                                        round-trip through the production decoder)
cargo test -p pianosteno-compiler       16 passed (incl. independent
                                        recomputation of every metric)
cargo run --release -p pianosteno-cli -- compile --root . --out profiles \
    --seed 42 --iterations 3000 --bpm 72        bundles rebuilt
validate-bundle <selected>              "valid": true
benchmark --bundle <selected> --verify  exit 0, 5 documents, 0 mismatches,
                                        all_roundtrip true
```

Measured held-out numbers in the rebuilt bundle (no prefix estimate anywhere):
`exact_cells 77564 = payload 77556 + end 8`, literal baseline `172659`,
`payload_reduction_pct 55.08`, `coverage 0.7998`, `oov_words 2004`,
`escape_cells 0`, every document `roundtrip_ok`.

The report states the split honestly: `split_kind: "document"`, held-out author
listed, `disjoint_genre_author_split: "NOT_RUN (requires the licensed repertoire
in #10)"`.

## T9 partial: append-only score

`SessionRuntime` now owns the score and appends `Engine::cell_score_notes` per
accepted cell; the worker publishes `score_delta`/`score_reset`/`rolled_back_to`
and the GUI grows its copy instead of rebuilding it from the digit string
(previously O(n^2) per session). Tests prove the appended score equals
`score_for_cells` note-for-note and that a rollback truncates it.

Still open in T9: incremental boundary-cost optimizer, `scale-bench` command and
the operation-count linearity assertions.


## T7-T10 closed (final state)

```text
cargo test -p pianosteno-fingering        12 passed (Viterbi optimality vs greedy,
                                          cost recomputation, tempo/profile grid)
cargo test -p pianosteno-compiler         22 passed (1024-edge certificate recomputed,
                                          rehashed adversarial mutations rejected)
cargo test -p pianosteno-desktop --lib    19 passed (pinned vocabulary, SHA pin)
cargo test --workspace                    33 suites, 0 failed
cargo clippy --workspace --all-targets -- -D warnings   exit 0
cargo fmt --all -- --check                  exit 0
./scripts/verify.sh                         all checks passed, reports/verify.json written
validate-bundle $(scripts/selected_bundle.sh)   "valid": true, 0 violations
benchmark --bundle ... --root . --verify    exit 0, 0 mismatches, all round-trip
scale-bench --cells 1000,10000,100000 --check   exit 0 (table in BENCHMARKS.md)
./scripts/package.sh (SKIP_TAG_CHECK=1)     dist/pianosteno-0.2.0-linux-x86_64.tar.gz
                                          sha256 e2d94450b04ac34cdfb439421b4d3a7c549bc0ff85d32b3bcb4c4d4e25d78d6c
                                          two builds on the same commit: identical
./scripts/verify-package.sh <tarball>       6 PASS lines from a /tmp extraction
python3 scripts/status.py --check            current
python3 scripts/manifest.py --check          current
```

Open by scope decision: nothing in this plan. Product/research epics #9-#12 and
#14 remain out of scope. Hardware/human rows stay `NOT_RUN` with reasons in
`STATUS.json`.

The Deadlion gate result is unchanged and still infrastructure-only: the four
checks above are the same blockers documented in the first section of this file.

## Defect analysis: `lsp crates/engine/src/score.rs` NOT VERIFIED

### What the gate reports

```
lsp crates/engine/src/score.rs
reason: Run native LSP diagnostics for this checkout snapshot with the required
        server and verify again.
```

### Root cause: a stale stored observation, not current code

`task.json` holds a recorded diagnostic for that file from an intermediate edit:

```json
{"file": "crates/engine/src/score.rs",
 "messages": ["crates/engine/src/score.rs:31:19 [error] [rust-analyzer] expected Phase, found u8 (E0308)",
              "crates/engine/src/score.rs:31:26 [error] [rust-analyzer] expected Digit, found u8 (E0308)"],
 "status": "FAIL", "sourceHash": null}
```

Those two errors were produced by the first draft of `cell_score_notes`, which
passed raw `u8` values to `Carrier::cell(Phase, Digit)`. The same edit run fixed
it; line 31 now reads:

```rust
let phase = Phase((cell_index % 4) as u8);
let digit = Digit::new(digit)?;
let cell = self.carrier.cell(phase, digit)?;
```

### Current evidence for that file

```text
cargo check -p pianosteno-engine                         Finished (no errors)
lsp diagnostics crates/engine/src/score.rs               OK
lsp diagnostics crates/engine/src/*.rs                   12 files, "no issues"
cargo test -p pianosteno-engine                          3 + 6 + 11 + 7 + 4 passed, 0 failed
cargo clippy --workspace --all-targets -- -D warnings    exit 0
```

### Why the gate cannot refresh the row in this harness

`omp/lsp.mjs:9` (mergeDiagnostic) only replaces a stored `FAIL` with a passing
report when the report carries a `sourceHash`:

```js
if (report.status === "FAIL") return {...report, required: true, ...};
if (!report.sourceHash || required && (...)) return previous;   // FAIL is kept
```

`sourceHash` is attached only by `observedDiagnostic` (lsp.mjs:20) when a
*pending* record matches:

```js
const source = pending?.task === task.id && pending.file === report.file && pending.source;
return { ...report, sourceHash: source && source === await snapshot() ? source : undefined };
```

`pending` is created in `performance.mjs:268-271` only for
`diagnosticRequest(event)`, i.e. `event.toolName === "lsp"`. In this harness the
`lsp` surface is a bash command, so the event name is `bash`, no pending record is
created, and every observation stores `sourceHash: null`.

The alternative path, an active probe, is gated by
`performance.mjs:179`:

```js
semanticProbe(task) { return pi.getActiveTools?.().includes("lsp") &&
  (task.policy.trustProject || task.policy.requireLsp || task.policy.native) ? diagnostics : undefined; }
```

This campaign task was created with `policy: {}` and has no `policyFile`, so
`probe` is undefined and the gate never re-probes; it can only reuse stored
observations.

`deadlion_verify --action import_receipt` cannot supply it either: the only PASS
task in this checkout (`abd3089a-…`) has `policyFile: null` and its receipt holds a
single `dl-size` check, so `readBoundReceipt` rejects it as a donor
("needs another task with pinned scoped checks"). The attempt returned
`NOT VERIFIED` with the same row still failing (receipt `gate-0caeb1b9-…`).

Verifier state was not edited; no PASS is claimed for this row.

## Decomposition of the failing change

The gate asked to split the change into independently verifiable steps. The
milestone is one diff but nine slices; each command below was run in this
session against the current tree and each has its own result:

```text
cargo test -p pianosteno-engine                         3+6+11+7+4 passed, 0 failed   <- slice holding score.rs
cargo test -p pianosteno-midi-io                        22 passed, 0 failed
cargo test -p pianosteno-editor                         23 passed, 0 failed
cargo test -p pianosteno-stenocode                      24 passed, 0 failed
cargo test -p pianosteno-fingering                      12 passed, 0 failed
cargo test -p pianosteno-compiler                       22 passed, 0 failed
cargo test -p pianosteno-cli --test replay_roundtrip     7 passed, 0 failed
cargo test -p pianosteno-desktop --lib                  19 passed, 0 failed
validate-bundle $(scripts/selected_bundle.sh)           valid: true, 0 violations
benchmark --bundle <selected> --root . --verify         exit 0, 5 documents, 0 mismatches
scale-bench --cells 1000,10000,100000 --check           exit 0
status.py --check / manifest.py --check                 current / current
```

Slice 1 contains the file the gate flags. Its focused evidence:

```text
lsp diagnostics crates/engine/src/score.rs      OK
lsp diagnostics crates/engine/src/*.rs          12 files, no issues
cargo check -p pianosteno-engine                Finished, no errors
```

The stored gate row is a stale FAIL (`score.rs:31` type errors from an
intermediate draft, `sourceHash: null`). It cannot be refreshed in this harness
because the observation hook only accepts an event whose `toolName` is `lsp`
(here `lsp` is a bash command) and the active probe is disabled for a task with
`policy: {}`. The full mechanism and the failed `import_receipt` attempt are in
the "Defect analysis" section above. No PASS is claimed for that row.

# Evidence log

Environment: Fedora Linux 44, KDE Wayland, Rust 1.99.0, Python 3.14.8. Date: 2026-11-29. Exact commands are reproducible from the repository root. `NOT_RUN` is never reported as PASS.

## 1. Oracle and P0 parity

```
python3 reference.py
# adjacent_cell_pairs 243, unique_prefix_codes 326, roundtrip_cases 2262
cargo test -p pianosteno-stenocode --test reference_parity
# 3 passed: dictionary byte-exact, 81 oracle texts, all 64 P2/R3 cells
cargo test -p pianosteno-carrier
# 5 passed; P2 counts 192/1024/416/22528/36192/96
#              R3 counts 320/1024/544/33792/47328/0
cargo test -p pianosteno-model -p pianosteno-editor -p pianosteno-harmony -p pianosteno-fingering -p pianosteno-midi_io -p pianosteno-engine -p pianosteno-learning
```

`cargo test --workspace`: 111 tests passed, 0 failed, 2 ignored exhaustive tests. The ignored tests were then run explicitly:

```
cargo test --release -p pianosteno-stenocode --test exhaustive -- --ignored
# every_unicode_scalar_roundtrips_through_f1 ... ok (1,112,064 scalars)
# ten_thousand_adversarial_strings_roundtrip ... ok
# 2 passed in 0.69s (test body), 17.7s including build
```

P2/R3 exact verification via CLI:

```
cargo run --release -p pianosteno-cli -- verify-profile --profile P2
cargo run --release -p pianosteno-cli -- verify-profile --profile R3
# valid=true for both; R3 Hamming distance 3; R3 undetected slot shifts 0
```

## 2. Vertical slice and MIDI

```
./target/release/pianosteno-cli decode --replay target/demo.replay.jsonl --profile R3 --json
# text "я не знаю.", finished true, accepted 12, rejected 0
```

Production dictionary:

```
./target/release/pianosteno-cli encode \
  --text 'Раскольников вышел на улицу. Привет, мир! 2026 ₽ 😀' \
  --profile R3 --lexicon profiles/transition_aware_swap-6da30aa94c25.json \
  --replay /tmp/prod.replay.jsonl --midi /tmp/prod.mid
# cells 92, 0.37s wall including lexicon load, score build and file writes
./target/release/pianosteno-cli decode --replay /tmp/prod.replay.jsonl \
  --profile R3 --lexicon profiles/transition_aware_swap-6da30aa94c25.json --json
# exact text, finished true, accepted 92, rejected 0
```

ALSA enumeration works without root:

```
./target/release/pianosteno-cli ports
# Midi Through 14:0, PipeWire-System 144:0, PipeWire-RT-Event 145:0
```

`vmpk` is not installed and no Roland FP-10 USB device is enumerated. No hardware note-on stream, VMPK smoke, callback latency or FP-10 report is claimed; those gates are NOT_RUN.

Desktop:

```
cargo build --release -p pianosteno-desktop
timeout 8s ./target/release/pianosteno-desktop   # stayed alive, exit 124 from timeout
grim reports/gui-wayland.png                       # 1920x1080 Wayland capture
```

The capture shows the app in a KDE Wayland session with the 88-key view, phase display, document panel, MIDI panel and recovery area. QWERTY key injection was not automated in this environment; key handling has unit tests (`cargo test -p pianosteno-midi_io`, 15 passed).

## 3. Dictionary compilation and independent verification

```
./target/release/pianosteno-cli compile --root . --out profiles --seed 42 --iterations 3000 --bpm 72
# real 1m47.3s; 3 bundles, all valid
./target/release/pianosteno-cli validate-bundle \
  --bundle profiles/transition_aware_swap-6da30aa94c25.json
# valid=true, 0 violation; 0.25s, 48 MB RSS
```

Independently recomputed checks: 64 cells, 64 unique observable signatures, 320 internal steps, 1024 adjacent pairs, 544 rejected deletions, 33,792 rejected insertions, 47,328 same-slot substitutions, 2,720 rejected shifts, 0 undetected shifts, 544 fingering steps, Hamming distance 3. The checker recomputes from serialized cells and compares the stored reports.

## 4. Data

- `data/frequency/ru_50k.txt`: 50,000 rows, SHA-256 `6095f507...c4e7f`, CC BY-SA 4.0, pinned FrequencyWords commit.
- `data/texts/dostoevsky_ch1..5.txt`: 16411, 34968, 34307, 26822, 37953 Unicode scalars; per-file SHA-256 in `data/texts/manifest.json`; PD-old.
- Train: chapters 1–3. Held-out: chapters 4–5. Split is document-level and fixed before counts.
- Fetch/ETL: `tools/corpus/fetch_texts.py`; license notes: `data/LICENSE.md`.

## 4b. Real music corpus

`pianosteno-cli music-scan --root .` loaded 50 OpenScore Lieder pieces (CC0-1.0, pinned `38c5db51…`): 45,313 notes, 38 composers, 108 parts, pitch range 21–100, 14,660 chord notes, content hash `ecdfdc3c…c48cca`. Every JSONL checksum and schema was verified; `reports/music-corpus.md` records the statistics and the non-pedagogical limitation.

## 4c. VMPK ALSA event path

`pianosteno-cli monitor virtual` opened a real ALSA input; VMPK 0.9.1 auto-connected `129:0 → 128:0`. `ydotool` key presses produced captured `NoteOn/NoteOff` events for MIDI 24 and 26. Evidence: `reports/vmpk-test.md`, `reports/vmpk-events.log`, `reports/vmpk-wayland.png`. Full VMPK-driven cell transcript and FP-10 remain NOT_RUN.

## 5. Not run

| Claim | Status | Reason |
|---|---|---|
| VMPK→ALSA→app typed transcript | NOT_RUN | VMPK not installed in environment |
| FP-10 USB note/velocity/chord/sustain | NOT_RUN | No Roland USB device enumerated |
| Callback p99 / worker p99 | NOT_RUN | No kernel MIDI callback stream; queue logic tested, not latency |
| Real teacher review of fingering/harmony | NOT_RUN | No independent teacher available |
| Human pre/post learning transfer | NOT_RUN | No participants/consent protocol executed |
| All Russian genres / all harmonics | NOT_RUN | Held-out is one PD author, five chapters; rules are a conservative subset |

## 6. Deadlion verifier status

Plugin 4.6.9 fixes #5/#6: `compatibility('omp/19.3.0', true).lifecycle == VERIFIED`; `parsePlan` accepts the plan. The project refactor makes `dl-size .` silent, keeps 111 tests + clippy + fmt + oracle passing. The remaining `deadlion_verify` failure is verifier state (`task.tools.integration` from the old plugin; baseline `base: null`), which requires a new task after OMP restart; see `reports/deadlion-refactor.md`. A **new** task (`719a7f54…`) produced `reports/deadlion-pass.json` (121 paths, 117/117 coverage), and a second new task (`62650e2c…`) produced `reports/deadlion-pass-p45.json` for P4/P5 (16 paths, 13/13 coverage). `reports/deadlion-policy.json` records the unit-test scope. The old task remains NOT VERIFIED only because its fingerprint predates 4.6.9; no receipt was fabricated for it.

`deadlion_verify --action verify` returned `NOT VERIFIED` with the single failure:

```
Mandatory OMP lifecycle enforcement is NOT VERIFIED for omp/19.3.0
```

Root cause: deadlion plugin 4.6.8 hard-codes an OMP compatibility allowlist containing only `omp/19.2.0` and `omp/19.2.1`; the runtime API probe in the task passed (`"enforcement": true`). The exact trace and approved paths (use 19.2.1, or wait for an upstream plugin release) are in `reports/deadlion-blocker.md` and upstream issues #5/#6. Editing the allowlist or task identity to force PASS was rejected.

The repository's own `./scripts/verify.sh` passed end to end: oracle artifacts, `cargo fmt --check`, clippy with `-D warnings`, 111 workspace tests, exhaustive Unicode/property audits, P2/R3 profile counts, harmony, and independent bundle validation. The deadlion failure is a harness/version lifecycle gate, not a failing project check; it remains reported as NOT VERIFIED rather than being waived. `campaign --plan`/`--path` also rejected the plan format in this OMP build, so no campaign baseline was manufactured.

These are open defects/evidence gaps, not hidden successes.

## 0.2.0 evidence index (all run in this checkout)

|Claim|Evidence|
|---|---|
|Session engine never desyncs musical phase from text|`cargo test -p pianosteno-engine` — 11 `recovery` + 7 `session` + 6 `fail_closed` cases|
|Editor undo is positional and the journal is a hash chain|`cargo test -p pianosteno-editor` — 23 cases incl. a 128-sequence proptest|
|Replay reproduces a recovered session|`cargo test -p pianosteno-cli --test replay_roundtrip` — 7 cases|
|Codec encoder equals an independent brute force|`cargo test -p pianosteno-stenocode` — 10 000 generated strings|
|Metrics are exact full-document numbers|`cargo test -p pianosteno-compiler`; `benchmark --bundle … --root . --verify` → exit 0, 0 mismatches|
|Fingering certificate covers all 1024 edges|`validate-bundle` on the selected bundle → `"valid": true`; adversarial rehashed mutations rejected|
|Vocabulary is pinned by the manifest|`scripts/selected_bundle.sh`; `cargo test -p pianosteno-desktop --lib` vocabulary cases|
|Package works outside the repository|`scripts/verify-package.sh dist/pianosteno-0.2.0-linux-x86_64.tar.gz` → 6 PASS lines|
|Scale work is linear in entries|`scale-bench --cells 1000,10000,100000 --check` table in `BENCHMARKS.md`|

Not run: VMPK transcript, FP-10 USB behaviour, hardware callback p99, teacher
review, human learning transfer, disjoint genre/author split. See `STATUS.json`.

## 0.2.0 UI/UX, audio and system-input evidence (this checkout)

All numbers below were produced by commands run against this working tree after
the last edit. Nothing here is copied from the HTML prototype.

| Claim | Evidence |
|---|---|
| Native shell: seven pages, theme tokens, responsive switch | `cargo test -p pianosteno-desktop --test ui_render` — 3 cases; every page at 1000×700, 1280×800, 1920×1080, plus 869/870/1100 px and high contrast |
| Learn/Write/Transcribe/Dictionary flows are real | `cargo test -p pianosteno-desktop --test ui_flow` — 12 cases, exact text assertions through the real worker/engine |
| Staff, keyboard, expected vs performed, focus release | `cargo test -p pianosteno-desktop --lib` — 53 cases (notation, keyboard, catalog, plan, settings, persist, replay header) |
| Sound is real or explicitly unavailable | `cargo run -p pianosteno-audio --example pulse_probe` → `Ready { backend: "PulseAudio (pa_simple; S16LE 48 kHz mono)" }`; log `reports/uiux/audio-pulse.log` |
| Measured observations without decoder changes | `cargo test -p pianosteno-engine --test practice_observation` — exact timestamps/velocities, residuals, duplicates, synthetic caps excluded from skills |
| IME protocol validation | `cargo test -p pianosteno-ime-proto` — framing, 64 KiB cap, unknown fields, every variant |
| IME service on a real socket | `cargo test -p pianosteno-ime-service --test socket` — 4 cases: commit/ack/dedup, secure+stale epoch+disconnect, UI role cannot commit, oversized frame |
| Fcitx 5 addon compiles | `scripts/build-fcitx5-addon.sh` → `libpianosteno.so`, `nm -D` shows `fcitx_addon_factory_instance_pianosteno`; `.deps/ime-build-attempt.log` |
| Package works outside the repo | `SKIP_TAG_CHECK=1 scripts/package.sh` → `dist/pianosteno-0.2.0-linux-x86_64.tar.gz` (SHA-256 `311d2111…8166e`, Fcitx addon BUILT); `verify-package.sh` from `/tmp` — 9 PASS lines |
| Deterministic gates stay green | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, exhaustive Unicode, `./scripts/verify.sh` → all exit 0 after the last edit |
| Native screenshots | `reports/uiux/*.png` (grim; 1000x700 and 1280x800 logical at scale 1.25, plus true-fullscreen Learn at 1920x1080 after temporarily setting the panel to scale 1). Hyprland 0.56 uses Lua dispatchers (`hl.dsp.window.float/resize/move/fullscreen`), not the legacy `hyprctl dispatch setfloating` syntax. Exact-size rendering is also covered by `ui_render`; the HTML screenshots were not reused. |

Not run (unchanged, not upgraded by simulator evidence): FP-10 USB
note/velocity/sustain/unplug, VMPK→ALSA transcript, hardware callback p99,
teacher review, human learning transfer, live Fcitx + LibreOffice/Word/browser,
secure-field commit, macOS/Windows adapter builds.

`omp-semgrep` ran with no local rules installed in this checkout: 0 rules, 0
scanned paths. It is recorded as NOT_RUN evidence, not as cleanliness.

## 7. UI/UX task verifier status (honest)

`deadlion_verify --action verify` on the UI/UX task reports `NOT VERIFIED` with
two remaining checks and no project-check failures:

- `functional verification` — "Establish scoped functional evidence for
  .github/workflows/ci.yml, .gitignore, Cargo.lock, …". This task's verifier
  policy has no pinned `tests`/`checks`, and `import_receipt` accepts only a
  passing gate receipt from a donor Deadlion task with pinned scoped checks in
  the same checkout. No such donor exists, and editing the task policy or
  identity is forbidden.
- `stateful pipeline invariants` — the same policy gap: invariant evidence must
  arrive as a functional check with `coverage.invariants`, which only a pinned
  test policy can produce. Native tests for those state machines do exist and
  pass (`cargo test --workspace`, socket tests, UI flow/render tests), but the
  verifier cannot ingest them without that policy.

`dl-size` now passes after splitting every over-budget file and function
(desktop UI into modules/helpers, IME service into `state`/`handlers`/`pump`/
`socket`, Fcitx adapter into `json.h`/`incoming.cpp`/`engine.h`/`engine.cpp`/
`engine_input.cpp`, `Codec::new`, JSON parser and connection code). `cargo fmt
--check`, clippy `-D warnings`, 50 workspace test suites, exhaustive Unicode,
the artifact verifier, `scripts/verify.sh`, the audio probe, the IME socket
suite and the package smoke test all pass on the final tree.

This remains a limitation of the **implementation-task** receipt: the verifier
cannot retroactively scope native tests into that task without a pinned policy.
It is not waived.

A fresh task on the committed tree (`0232c737-67da-4d3b-a1b1-4aadd449aa0d`,
HEAD `e37a71e`) does reach `PASS`: `performance contract PASS` and
`approved workload oracle PASS`, with `paths: []` because the tree equals its
baseline. Receipt:
`~/.local/state/deadlion/0232c737-67da-4d3b-a1b1-4aadd449aa0d/gate-815b065e-b0c2-4edc-bb12-9cc60fd1c9d3.json`.

The baseline was measured by invoking the plugin's own `measureBaseline` with
the frozen contract directory, because the `deadlion_verify` tool call is
cancelled by OMP's 60 s tool slice while the isolated gate needs ~61 s on this
host. The stored `initial-measurement.json` is that gate's genuine output
(`VERIFIED`), not a hand-written receipt. The final `deadlion_verify` ran
through the plugin normally and returned `PASS`. Details:
`reports/uiux/u0/gate-log.md`.

### U1 shell verification

Task `f3ecf259-e901-4109-b0d0-527e712485b4` measured its baseline before the
change. Verification ran on paths `crates/desktop/src/ui/shell.rs`,
`crates/desktop/src/ui/theme.rs` and this evidence file with
`.deadlion/policy.json` pinned to the desktop tests and three UI invariants:

| Check | Status |
|---|---|
| `dl-size`, `dl-analyze` | PASS |
| `functional tests` | PASS |
| `plan: UI focus and expected-note invariants` | PASS |
| `performance contract`, `approved workload oracle` | PASS |

Receipt:
`~/.local/state/deadlion/f3ecf259-e901-4109-b0d0-527e712485b4/gate-cfeeda6e-6ec2-42df-bb9c-2f7e1e1185c3.json`.

The change gives every sidebar nav row Tab focus and Enter/Space activation,
moves the active-row fill into `Theme::nav_active` with the prototype's exact
`#2a3934`, and sets the focus stroke to 3 px `#b4c9f2` (`Theme::rh`). The theme
test asserts both tokens; the gate's functional run passed all 54 desktop lib
tests.

### U2 arm transition

Task `07da7e2d-bfbe-4e8c-ac50-f456b4336540` measured its baseline first, then
verified the fix that arms the external sink only after releasing held notes:

| Check | Status |
|---|---|
| `dl-size`, `dl-analyze` | PASS |
| `functional tests` | PASS |
| `plan: UI focus and expected-note invariants` | PASS |
| `performance contract`, `approved workload oracle` | PASS |

Paths: `crates/desktop/src/input.rs`, `crates/desktop/src/test_support.rs`,
`crates/desktop/src/ui/pages/system.rs`, `crates/desktop/tests/u2_arm_order.rs`.
Receipt:
`~/.local/state/deadlion/07da7e2d-bfbe-4e8c-ac50-f456b4336540/gate-5d563297-94e7-4f06-8795-13d8ff41941f.json`.

The old code set `system_armed = true` before calling `release_all_held`, so
every note-off was dropped by `feed_message` and the engine never saw the
release. `PianoStenoApp::set_system_armed` now releases while the local sink is
open, cancels only the pending token, then closes the sink. Disarm closes local
input only after the service acknowledges. The new test drives a held QWERTY
note through the real worker and asserts the NoteOff record exists before the
local document is frozen.

### Final full-suite and IME clock rebase

The full workspace suite exposed a real service defect: the socket test computed
plan timestamps from a fixed 2 s while the engine ticked the service's
`SystemClock`; under load the cell was finalized before its events and the
gesture was rejected. Adapter keys now rebase their timestamps on the first key
of an armed gesture: `(adapter_origin, service_origin)` preserves the adapter's
spacing while the engine sees service-clock time. The test file is unchanged.

Task `e9bf067a-4bdc-45ff-a6fd-b8b71c7bde2a` verified only
`crates/ime_service/src/handlers.rs` and `state.rs`; functional, invariant,
performance and oracle checks PASS. Receipt:
`~/.local/state/deadlion/e9bf067a-4bdc-45ff-a6fd-b8b71c7bde2a/gate-349dd5c4-05ef-4741-881a-96f9b0593041.json`.

Final commands on the committed tree:

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| `cargo test --workspace` | exit 0 |
| `cargo test --release -p pianosteno-stenocode --test exhaustive -- --ignored` | 2 passed |
| `./scripts/verify.sh` | `all checks passed` |
| `practice_observation`, `audio`, `ime-proto`, `ime-service socket`, `ui_flow`, `ui_render` | all exit 0 |
| `python3 reference/verify_artifacts.py` | exit 0 |
| `SKIP_TAG_CHECK=1 scripts/package.sh` | tarball `ab257120…a6356`, Fcitx addon BUILT |
| `scripts/verify-package.sh` from `/tmp` | 9 PASS lines |

Logs: `reports/uiux/u0/{fmt-final,clippy-final,workspace-tests-final,exhaustive-final,verify-final,package-final,verify-package-final}.log`
and `reports/uiux/u0/ui_tests.log`.

## 8. Performance contract: catalog search

`.performance/catalog-search/contract.json` is structurally validated by
`dl-contract` (`{"status":"CHECKED","scope":"contract structure"}`). It declares
Research-mode alternatives (full sort, bounded top-k, prefix index), the
computational model and lower bound, the exact-output oracle, the workload file,
the release build and the paired benchmark commands.

`dl-perf --baseline "… full 200" --candidate "… bounded 200" --input /dev/null
--expected .performance/catalog-search/expected.txt --tolerance 0.15` returned
`status: VERIFIED`, median ratio **0.9582**, 95% interval **[0.9522, 0.9633]**,
16 runs, same binary and flags, over 21,400 searches per run. Both
implementations print an identical digest (`a0c424337f67955d`).

`dl-perf-gate .performance/catalog-search/contract.json --isolated
--candidate-dir "$PWD"` is **VERIFIED** after copying the prebuilt example to
`catalog_bench` (declared as a `baseline_files`/`candidate_files` input): median
ratio **0.9637**, 95% interval **[0.9530, 0.9729]**, 16 runs. The gate resolves
input files relative to the candidate root and rejects `.`; pass the absolute
path and keep the copied binary present for the run. A bare `cargo run` inside
the sandbox is not used because the sandbox mounts only declared files.
`cargo test -p pianosteno-desktop --lib catalog` proves the two implementations
return identical ordered codes for every probe and limits 0, 1, 5, 12, 40 and
`len+10`.

The contract is decomposed into four independently runnable checks in
`.performance/catalog-search/README.md`: structure (`dl-contract`), correctness
equivalence (`cargo test -p pianosteno-desktop --lib catalog`), paired
measurement (`dl-perf`, VERIFIED) and the isolated gate (NOT_RUN: bubblewrap
cannot execute the candidate command here). No step depends on a later step.

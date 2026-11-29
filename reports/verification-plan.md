# PianoSteno R0 verification plan
Status: active

## Objective
Verify the implemented Rust workspace against the reference oracle, the exact-text invariants, the finite carrier graph, the engine vertical slice, and the compiled dictionary. Hardware and human gates are checked and reported separately; they are never inferred from symbolic tests.

## Scope
- P0: oracle parity, P2/R3 carrier closure, prefix codec, Unicode, END/bridge, mutations.
- P1: replay, QWERTY, ALSA enumeration, deterministic engine, desktop launch.
- P2: harmony and fingering validators, independent bundle checker.
- P3: licensed corpus, optimizer comparison, held-out evaluation.
- P4: learning engine, docs, status.
- P5: NOT_RUN until hardware/teacher/participants exist.

## Checks
1. `python3 reference.py` and `python3 reference/verify_artifacts.py`.
2. `cargo test --workspace` — all non-ignored tests.
3. `cargo test --release -p pianosteno-stenocode --test exhaustive -- --ignored` — 1,112,064 scalars and 10,000 adversarial strings.
4. `pianosteno-cli verify-profile --profile P2` and `R3` — exact oracle mutation counts.
5. `pianosteno-cli verify-harmony` — H-01..H-09 reference SATB and phase progression.
6. `pianosteno-cli validate-bundle --bundle profiles/transition_aware_swap-6da30aa94c25.json` — independent recomputation and canonical hash.
7. `pianosteno-cli decode` on a generated replay — exact text and explicit END.
8. Desktop launch under KDE Wayland; screenshot at `reports/gui-wayland.png`.
9. `pianosteno-cli ports` — ALSA enumeration; VMPK/FP-10 hardware smoke is NOT_RUN.
10. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`.

## Acceptance
- All non-ignored tests pass; exhaustive audits pass.
- P2/R3 counts match: P2 192/1024/416/22528/36192/96; R3 320/1024/544/33792/47328/2720/0.
- Bundle checker reports `valid=true`, zero violations, 64 unique cells, 0 undetected R3 shifts, 544 fingering steps.
- Replay round-trips exact Unicode and reaches explicit END.
- GUI process stays alive and renders the document, keyboard, phase and MIDI panels.
- No claim of hardware velocity, observed fingers, teacher approval, human speed or learning transfer without actual evidence.

## Known non-blocking gaps (must remain open)
- VMPK not installed; FP-10 not enumerated; callback/worker latency not measured.
- No teacher review of harmony/fingering; no human pilot.
- Held-out is one PD author, five chapters.
- System-wide IME not implemented; local editor/copy/export only.

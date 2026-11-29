# 10 — Acceptance, Verification and Validation

Every result PASS/FAIL/NOT_RUN with actual command, environment/version, seed, artifacts. Symbolic/model guarantees, real MIDI transport and human outcomes are separate gates. Unit tests cannot substitute for musical/pedagogical review.

## A. Formal and deterministic gates (must pass before GUI alpha)

| ID | Test | Pass criterion |
|---|---|---|
| A01 | Oracle P2/R3 | `python3 reference/pianosteno.py --test` and robust_profile reproduce counts; Rust codebook and decode matches golden per phase/digit |
| A02 | Full Unicode scalar escape | All 1,112,064 scalar values exact `decode(encode)` in escape branch; reject surrogate/invalid UTF-8; grapheme editor separate |
| A03 | Corpus/property exact | ≥10k random/adversarial mixed text strings, seeds saved; preserve punctuation, CR/LF, NBSP, combining, emoji/ZWJ, case, ё, tabs, digits, long words; encode→M→decode equality |
| A04 | Unique decodability | Exhaust every active observable signature/state + alias, prefix overlaps and clock/chord equivalence; zero distinct semantic collisions; unknown/reserved rejected |
| A05 | Viability | Reachability from initial, fixed-point proof, all required actions/digits at every boundary, all accepted aliases viable, bounded bridge/cancel/end, no epsilon cycles; independent verifier |
| A06 | Harmonic validator | Exhaust all internal and adjacent transitions of declared finite graph; negative tests for each H rule; accepted score has zero hard violations |
| A07 | Fingering validator | Every selected template and edge has certificate; all adversarial physical collisions rejected in model; no hidden finger semantics |
| A08 | R3 grid errors | Every single insert/delete/pitch substitution same slot/slot move in 88-key range and fixed grid rejected; verify 84,384 mutations, including duplicate attacks. P2 known undetected shifts labelled |
| A09 | Tempo jitter | Within configured window exact on 10k synthetic cells; outside rejects or explicit recovery; no false guarantee for drift or wrong valid code |
| A10 | Prefix/controls | Finish, cancel, undo token, grapheme delete, number/literal, repeated punctuation, empty doc, wrong bridge, reserved F values, trailing data; no partial commit; punctuation literal/escape consistent |
| A11 | State rehydration | Crash/restart replay operations, profile version/hash mismatches explicit, idempotent commit and exact recovery |
| A12 | Deterministic optimization | Same inputs/seeds yield stable artifact IDs and repeatable codebook; independent verifier checks validity; optimizer not trusted |

Coverage of rules not just code branches. Model-based tests enumerate finite reachable states; graph changes regenerate proof. Mutation test intentionally break cadence, reach, code ambiguity, missing edges and verify failed certification. R3 proof verifies fixed phase/grid, not arbitrary stream synchronization. Test cross-cell shifts: deletion in one + insertion in next individually invalid in fixed grid; missing whole cell triggers explicit recovery, no guessing phase. Human may intentionally play another valid code; impossible to infer intent unconditionally. Accuracy measured against ground truth when available (transcription), not guessed from language model.

## B. Device/real-time gates

| ID | Test | Pass criterion |
|---|---|---|
| B01 | VMPK→ALSA→engine | Actual output enumeration, note-on/off, chords, repeated notes; manual evidence log ≥100 events, typed transcript; no root |
| B02 | QWERTY simulator | Key-down/up, non-Latin layout physical mapping, repeat ignore, focus loss release, octave shift blocked while held; synthetic flags |
| B03 | Replay | 100 deterministic repetitions, clock virtualization, valid/error fixtures, byte-identical output/event order |
| B04 | Device events | note_on vel=0, CC64, CC120/123, missing/duplicate, simultaneous off/on, running-status via parser, unknown status, unplug/replug; no stuck key/pedal or silent commit |
| B05 | Load | 1k events/s synthetic for 10 min, no dropped events under target; intentional overflow abort explicit; callback p99 <1 ms (report hardware), worker p99 <5 ms excludes wait, post-window p95 <50 ms/p99 <100 ms |
| B06 | Real FP-10 | USB MIDI note range, velocity, chord/polyphony, repetitions, sustain, unplug, real timing; manual proof on user device or same model, NOT_RUN if absent |
| B07 | Resource limits | 10k lexicon core memory <64 MB target, bounded queue and active candidates, no uncontrolled import size/CPU, app startup target <2s |
| B08 | Wayland | local editor on KDE, no root/uinput, copy/export; system injection absent until opt-in approved platform integration |

## C. Product/UX gates (M2–M4)

- Guided transcription works with arbitrary UTF-8 document. Free-writing input with unknown text: user can pick word or literal from current hints, commits only via played gesture; no hidden auto accompaniment. Test random text composed after session begins, not preloaded.
- Search for uncommon word, type exact via literal; space, punctuation, numbers, uppercase, special, multiline; edit with undo without changing musical phase; recover from error and device disconnect. Text copy/export to UTF-8 byte-preserving except explicit formatting.
- User-visible notation synchronized with audio actually played. Show both hands, finger suggestions, target tempo, selected key/harmony, current prefix, error and recovery. Emulated velocity/hand/fingering unknown clearly marked. Accessibility: contrast, non-color indicators, keyboard/mouse controls, adjustable font and note display.
- All profiles share stable semantic IDs, no silent mapping changes across update. Data version and license visible, safe reset and delete local history. Unsupported device/mode clearly unavailable, not clickable placeholder.
- Corpus gate: ≥1,000 words/morphemes in extended profile, license/provenance, train/dev/test by documents, genre metrics. Compare against same carrier literal-only baseline: beat cost/word, coverage, code length, motor costs; desired ≥30% median beats reduction on held-out genres while satisfying hard constraints (target, not proven); no regression in error detection. Report all metrics with confidence intervals across docs, not only top frequency list. Actual rate WPM from real user sessions with pauses/errors, both raw words/min and standardized chars/5/min; don't derive from simulator theoretical rate as real speed.
- Academic MVP gate: certified and user-performed examples of scales, triads/inversions, arps, two-hand patterns, cadences distinct punctuation, min two keys with appropriate fingerings, complete integrated graph, no fake separate demo counted as active carrier. Teacher reviews samples blind to generation source, score rubric (voiceleading, phrase coherence, level appropriateness, ease), report disagreements. If repetitive profile unacceptable musically, refine corpus/grammar; do not relax hard constraints.

## D. Learning gates (not inferred from software tests)

D01: actual beginner can perform guided output at comfortable tempo and understands hints. D02: two teachers assess suggested fingering and transitions with different hands, review nonchord roles/voiceleading; no known infeasible template in activated profile. D03: pre/post active-control pilot 07, outcome on novel musical tasks, retention, errors, discomfort, dropout; empirical claims limited to study. D04: optional camera tested with occlusion/confidence, unknown if uncertain. No training claim on physical hand posture until observed; no safety claim beyond tested model and individuals.

## E. Release rule

M0–M1 require all relevant A/B automated gates; if actual hardware unavailable, mark B06 NOT_RUN and label alpha emulator-only. MVP product not release-ready until A/B/C and D01/D02 pass; D03 required for strong comparative learning claims. D04 not blocker if camera absent. Failure report includes reproduction, severity, affected invariants, fallback, owner. No suppressing tests or changing acceptance silently. Parallel independent work can continue with failed gate; do not ship unsupported capability as completed.

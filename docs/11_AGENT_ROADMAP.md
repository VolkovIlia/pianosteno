# 11 — Дорожная карта агентской разработки

Run by dependency graph, not independent agents inventing incompatible models. Lead owns ADR/contract, merges only green gates, records blockers and next recovery. No date promises. Each task has input/output/acceptance. `AGENTS.md` global prompt; agent-specific instructions below. All agents preserve exact text and real performance invariants.

## M0. Bootstrap and baseline (A0, A1)

| Task | Owner | Deliverable | Gate/deps |
|---|---|---|---|
| PS-001 | Lead | Rust workspace, CI, README, versions, source license manifest, issue IDs | reference scripts run; A01 |
| PS-002 | Math/core | Typed model + P2/R3 codebook loader/generator, equality tests with Python goldens | 001; A01/A04/A08 |
| PS-003 | Math/core | Prefix codec, exact UTF-8, F0/F1, DP encoder, punctuation bridge | 002; A02/A03/A10 |
| PS-004 | QA | independent graph/rule verifier, all mutations, fuzz malformed, differential tests | 002/003; A04–A09 |

**Prompt core agent:** Implement model and codec with zero device/UI dependencies. Read 02,05,14. Treat Python as oracle, generate all 64 cells and compare canonical onsets, then prove closure via enumerating all edges; don't just hardcode report counts. Port exact scalar tests, strict prefix, bounded DP, use immutable profiles. Implement deterministic error codes and debug CLI `verify-profile`, `encode`, `decode/replay`. Test expected report; any mismatch analyze data/rule rather than changing fixture silently. Produce independent certificates and JSON. Definition: cargo tests plus reproducible reports, no stubs.

## M1. MIDI and vertical slice (A2, A3)

| Task | Owner | Deliverable | Gate/deps |
|---|---|---|---|
| PS-010 | MIDI | `MidiSource`, normalization, key/pedal states, event queue/replay | 002; B03/B04 |
| PS-011 | MIDI | VMPK ALSA/midir enumeration, virtual port optional, README Fedora | 010; B01 (real manual) |
| PS-012 | MIDI | Laptop key simulator with focus/rollover + synthetic gesture debug | 010; B02 |
| PS-013 | Core/MIDI | clocked parser, matcher, R3, error recovery, test clock | 003/004/010; A08/A09/B03/B04 |
| PS-014 | UX | minimal native desktop editor, live MIDI monitor, note preview, lookup | 011/012/013; C vertical slice |
| PS-015 | QA | actual VMPK smoke, latency/load/replay, CI reports | 011–014; B01–B05 |

**Prompt MIDI agent:** Implement no global keyboard hooks. Fedora KDE, ALSA through midir; follow 06,09,14. Start with replay; then VMPK port actual MIDI, then laptop in-focus. Separate raw timestamps and monotonic virtual clock, key-down vs sound sustain. On overflow/reconnect do not drop and continue; abort pending, release state, explicit recovery. Show port selection and raw events. On own environment cannot test hardware → mark NOT_RUN; provide actual command log on available VMPK and clear user smoke. Never claim piano velocity/fingers from simulator. `midir` callback minimal; profile performance before optimize.

## M2. Usable steno editor (A4, A5)

| Task | Owner | Deliverable | Gate/deps |
|---|---|---|---|
| PS-020 | Linguistics | versioned seed lexicon, literal/format, prefix search, controls F2-F7 | 003; A10 |
| PS-021 | UX/editor | document store, journal, undo token/grapheme, local export | 013; A11/C |
| PS-022 | UX | notation + RH/LH finger hints, guided transcription/free-write/blind | 014/020; C |
| PS-023 | Core | strict and elastic boundary timing; explicit recovery/bridge/end | 013/020; A05/A09 |
| PS-024 | QA | mixed Russian/Unicode freewriting, corruption, accessibility, focus | 020–023; A03/C |

**Prompt UX agent:** Read 01,06,07,09. Implement free-writing and transcription as separate workflows. Always pending vs committed, show current code tree, next musical context, exact fingering suggestions and observed timing. Search for word is only a hint, not a hidden input. Support copy, export MIDI/MusicXML, native local document, exact UTF-8, operation log, undo separate from performed phase. Build visible recovery UI; no placeholders for future system-wide typing. Wayland local focus. On-screen notation can be elementary but correct pitches/durations/staves; export checked in external reader. Mark synthetic source and unknown finger/velocity feedback. Test workflows end-to-end on replay and VMPK.

## M3. Academic carrier compiler (A6, A7, A8)

Parallel offline research, but integrate through stable compiled profile contract.

| Task | Owner | Deliverable | Gate/deps |
|---|---|---|---|
| PS-030 | Music | grammar DSL, H rules with positive/negative tests, 2-voice and SATB validators | 002; A06 |
| PS-031 | Music | source manifests and 50 permitted beginner score fragments/pieces, extraction/dedup | 030; data gate |
| PS-032 | Biomech | calibrated reach/occupancy, timing, K-best fingering solver, hand profile | 002; A07 |
| PS-033 | Music+biomech | chord/arp/scale/punctuation families, candidate voicings and fingers | 030–032; A06/A07 |
| PS-034 | Math/optimizer | observational collisions, prefix/hand/grammar graph, viability compiler with certificate | 033; A04/A05 |
| PS-035 | Core | integrate macro gestures, profile negotiation, half/authentic cadence, fallback | 034/023; C academic |
| PS-036 | QA/music | independent verify, score export/listen, expert rubric and model negatives | 035; A04–A09/C |

**Prompt music agent:** Start from `academic_templates.py` and 03, not a general MIDI generator. Formalize explicit classical rules with role obligations, strong/weak beats, two/four voices; distinguish melodic scale drills from harmony; complete voicing and resolution. Ingest permitted beginner scores, record per-edition license and hashes. Build families of gesture templates with anchors and finite candidates. Use Diatony/Rohrmeier as model references, not claim their model solves our codec. Add question half-cadence, point authentic, comma continuation, explicit no-text bridges. Require actual symbolic verification and score outputs. Work with biomechanics; do not silently weaken hard constraints to fill dictionary. Produce positive and adversarial examples.

**Prompt biomechanics agent:** Read 04,07; implement conservative key geometry, per-finger pair reach, joint hand state, assignments and transition time from release; DP/K-best. Physical impossibility hard, costs for comfort. Include black/white geometry and thumb-under, repeated note, chord simultaneous, no crossing on MVP, separate sustain. Design voluntary comfortable calibration. Proposed finger path ≠ observed. Test deliberate impossible assignments and transitions, vary hand profiles and tempo. Provide cert per template, teacher review queue. If user parameters infeasible keep safe fallback or disable that profile, do not infer fingers from MIDI or force stretch. PIG academic-only not product data.

**Prompt graph/optimizer agent:** Read 02,03,05,14. Compile reachable product graph and solve required total coverage, collision-free signatures and viable endpoints. Use CP-SAT for bounded candidate assignment/voicings offline, queue fixed point independent verifier. Distinguish hard constraints from weights. Proof all actions/digits in every boundary; include explicit cancel, END, bounded cadence bridge and profile switch. Require joint decoding under time tolerance, chord grouping and projected hands. Use Hamming fixture as baseline; search robust codes across multiple template families, compare min observation distance. Emit versioned asset and proof; if impossible shrink extra lexicon/alias or fallback, don't delete symbols. No heavy solver realtime.

## M4. Corpus + pedagogy + production efficiency

| Task | Owner | Deliverable | Gate/deps |
|---|---|---|---|
| PS-040 | Linguistics/data | fetch permitted corpora, checksums, split docs/genres, words/morphs/ngrams | 020; data gate |
| PS-041 | Optimization | ≥1k entries, stable IDs, compare frequency vs joint transition costs; held-out report | 034/040; C |
| PS-042 | Learning | evidence model, scheduler, skill graph, reference drills and progression | 033/022; D01 |
| PS-043 | QA/perf | full benchmark, fuzz, memory/load, profile install/version replay | 035/041/042; A/B/C |

**Prompt corpus agent:** Start sample TSV and license note. Do not mistake top100 training result for generalization. Pin FrequencyWords and one licensed independent text corpus; split before counts. Handle surface forms/ё/е, mixed case, punctuation, morpheme and exact literal. Build benefit-ranked candidate dictionary and sparse transition frequencies, compare fixed rank / Huffman / CP assignment; evaluate held-out per genre, beats/word, actual coverage, OOV fallback. Keep CC BY-SA derivative assets separate with attribution. Don't download all PIG/MAESTRO for product. If source blocked, record proof and use other permitted source, do not invent frequencies or quietly skip held-out.

**Prompt learning agent:** Implement skill evidence and adaptive practice scheduling; separate output correctness from quality. Select taught alias variants within certified profiles, not new meanings per stroke. Use source capability and uncertainty; no dynamic score for QWERTY, no finger assessment from MIDI alone. Provide progression, independent unseen musical tasks, teacher review rubric, metrics for real validation. On discomfort lower/stop. Report policy rationale and tests for no skill overclaim.

## M5. Real instrument and release (A9)

PS-050: test FP-10 USB at actual hardware; if absent label NOT_RUN. PS-051: two teacher reviews, hand calibration, real beginner tasks, repair patterns. PS-052: pilot study protocol 07, consent and pre/post results when participants available; not invent data. PS-053: packaging Fedora, local privacy controls, reproducible build, license audit. PS-054: release decision based on 10; system IME optional post-MVP only after platform-approved integration; camera optional. User can use emulator before hardware, full technique claims only with evidence.

## QA agent prompt (cross-cutting)

Independently audit each declared feature. Use golden outputs, mutation, negative and end-to-end tests, do not rely on implementation agent's validator alone. Distinguish PASS/FAIL/NOT_RUN; reproduce failure with fixtures; check real device vs emulator capabilities. Test control/prefix/Unicode, weird valid wrong codes, time shifts, dropped cell, no stuck keys, focus, profile changes and recovery. Review license manifest. Benchmark real Rust binary, not Python oracle as production. Reject "works" if mock only, placeholder or unexecuted command. Document defects with severity/owner/evidence and continue testing independent components.

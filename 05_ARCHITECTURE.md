# Архитектура реализации
Rust stable workspace, Python только offline ETL/исследовательский oracle. Desktop UI egui/eframe (решение для MVP, проверить Linux Wayland), SQLite для истории и прогресса, JSON/serde для версионированных профилей. Не связывать core с GUI или MIDI-бэкендом. Локальная работа без сети. Дистрибутив Linux сначала.

## Crates
- core-types: Note, Tick, Gesture, Score, Profile, Token, TextOp, SessionState, errors; целочисленные MIDI pitch 0..127, score ticks rational/integer, монотонное время ns.
- midi-io: midir, Source trait, real/virtual/replay sources, bounded event queue; device hotplug and panic handling.
- recognizer: chord aggregation, tempo tracker, gesture trie, ambiguity handling; no text side effects.
- music: typed harmonic rules, phrase automaton, score exporter (MIDI/MusicXML).
- motor: fingering candidates, transition DAG, personalized safe profile.
- codec: prefix trie/transducer, incremental exact UTF-8 decoder, transactional operations, fallback.
- compiler: offline corpus ingestion artifacts, viable graph construction, optimization, independent certificate checker.
- pedagogy: skill estimates, spaced repetition, known variants, scheduling.
- editor: grapheme-aware text buffer, undo, session checkpoints, explicit commit.
- app: GUI, configuration, local storage, optional audio monitor; os-input adapter separate.
- cli: compile, validate, encode, decode, replay, benchmark, inspect-ports.

## Interfaces (conceptual signatures)
```
MidiSource::poll() -> Event { monotonic_ns, source_id, channel, kind }
Recognizer::push(event, context) -> Vec<RecognitionEvent>
Codec::advance(observed_gesture) -> Pending | Commit(TextOp) | Reject | End
Music::validate(score, profile) -> RuleReport
Motor::witness(score, hand_profile) -> Result<FingeringPath, Infeasible>
Compiler::build(corpus, profile, seed) -> DictionaryBundle + Certificate
Checker::verify(bundle, certificate) -> Result<Verified, Violations>
```
Gesture and score canonical serialization; versions and hashes included in every replay. Unknown version is explicit error. Codec atomic updates: stage new state, validate text op/UTF8, then commit; terminal states distinct. Decoder may buffer partial UTF8 until complete scalar. Keep musical time independent of text transactions; undo does not roll back musical history.

## MIDI realtime
Normalize NoteOn velocity=0 to NoteOff; preserve physical key release independently from CC64 sustain (threshold configurable, default 64). Track source/channel/note; repeated NoteOn and orphan NoteOff logged, policy explicit. Monotonic timestamps at receive boundary; backend timestamps if calibrated. Handle jitter, duplicate events, lost notes, hot unplug, channel filtering, All Notes Off and queue overflow. Callback only enqueue, no allocations in hot path where practical, no blocking DB/UI/network; bounded queues, overflow transitions to desync with no text commit. Audio output optional only for virtual input; avoid feedback MIDI loops. Note attacks must be physically supplied by user.

Recognizer: initially fixed tempo grid, chord onset window configurable default 45ms, note duration and IOI tolerances calibrated; never encode absolute ms as semantic bit. Freeze candidate at explicit stroke boundary or unique prefix completion; separate held bass and melody; buffer until unambiguous. Score matching against allowed paths using bounded edit distance/beam; exact accepted path or reject in strict mode. Ambiguous near-match not auto-commit. Handle rest via monotonic clock, not absence of OS events alone. Timeout recovery: pause, clear stuck notes, reset at safe phrase checkpoint, user confirms. For emulator/replay inject clock dependency; deterministic virtual time.

## Storage / security
SQLite tables sessions, observations(optional), commits, skill_evidence, profiles; schema migration tests. Text and MIDI logs local, content recording opt-in, clear/delete/export. Crash-safe transaction; no keylogging or background injection by default. Wayland system input via explicit IME integration (IBus/Fcitx5 evaluated), not assuming X11 xdotool works. No privileged uinput default. Feature gate OS adapter, require user activation and visible target. Clipboard fallback with explicit action. Tests use fake sink.

## CLI contracts
`pianosteno ports`, `encode --profile ... --input ... --output ...`, `decode --session ...`, `replay --fixture ... --clock virtual`, `compile --manifest ... --seed 42`, `validate --bundle ...`, `benchmark --split test`. JSON results, nonzero exit on validation errors; atomic artifact writes. Build with cargo fmt/check/clippy/test; fuzz parser and decoder; release benchmarks with recorded hardware. Avoid Python subprocess in live path.

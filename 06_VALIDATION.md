# Верификация и критерии приёмки
## Выполнено сейчас
reference.py, validation.json, demo.mid: 2262 exact roundtrips, 243 пары ячеек, 326 уникальных префиксных кодов; также обрезанные потоки отвергаются в проверенных примерах. Проверены принадлежность нот трезвучию, диапазон ≤9 semitones и границы мелодии ≤1 semitone. Это symbolic baseline; MIDI файл создан, но не прослушан и не проверен живым MIDI-парсером в этом пакете. Не проверены музыкальное восприятие, физическая траектория, корпусная эффективность.

## G0 — математическая корректность
- Перенести эталон в Rust, differential test Python/Rust. 100% exact roundtrip на всех Unicode scalar values отдельно и ≥100k детерминированных случайных строках, включая combining marks, ё, whitespace, mixed scripts.
- Исчерпывающая проверка finite reachable graph + независимый certificate checker; 0 hard violations; каждый обязательный токен достижим из каждого token-boundary состояния; префиксы не конфликтуют; bounded recovery; END terminal; no infinite neutral cycle. Проверять композицию автоматов, не только пары жестов.
- Mutation tests: коллизии, неправильный cadence, unreachable fallback, невозможная аппликатура, truncated input, malformed UTF8, oversized profile. Checker обязан отказать. Не требовать обнаружения всех замен одного валидного кода другим.

## G1 — MIDI
- Golden traces: chord, arpeggio, overlapping notes, repeated note, velocity zero, sustain, unplug, clock jitter, overflow, malformed bytes, lost note-off. Replay deterministic under virtual clock.
- Synthetic jitter sweeps ±10/20/40/80ms, onset windows, missing/extra note rates; confusion matrix, rejection/false commit reported separately. No silent insert on ambiguity; fault paths tested.
- VMPK manual smoke: enumerate, play, recognize, release, chord, device reconnect; FP-10 smoke when hardware available. QWERTY rollover limits recorded. No claim of actual fingering from emulator.
- Target p95 processing latency <10ms after final required event, excluding musical duration/chord grouping; p99 <30ms on stated hardware, no queue overflow in nominal 500 events/s stress for 10min. Measure, do not assert before running.

## G2 — music/motor
- Independent checker validates generated score (not merely generator internal flags). Negative fixtures for out-of-key accent, unresolved tendency tone, invalid meter, overlapping finger assignment, unreachable jump, incompatible adjacent fingerings. Each hard rule has positive and negative tests.
- Every accepted path has a model witness; enumerate transitions at profile resolution. Expert review of ≥50 generated phrases from held-out Russian texts by two pianists/teachers; blinded compare corpus fragments and baseline; rate 1–5 musical coherence, phrasing, ergonomics. Initial release target median ≥4 on each and zero independently confirmed unsafe prescribed gestures. Report disagreement and sample size. Not a proof of physiological safety.

## G3 — corpus optimization
- Baselines: reference codec, letter mapping, frequency-only constrained steno, full model; same split and metric. Measure exact text coverage, fallback share, notes/character, gestures/word, seconds/character at same tempo, transition cost, finger load distribution, style n-gram perplexity, motif diversity, memory burden. Report per domain and confidence intervals by document bootstrap. Initial engineering target ≥30% lower median nominal time/character vs reference, exact roundtrip unchanged; target ≥70% held-out tokens represented by learned whole-word/subword codes (define denominator and separately report characters). These are targets, not measured results.
- Freeze dictionary hash before test; no train/test leakage. On failure iterate code selection/gesture pool without relaxing hard constraints. Do not use evaluation corpus for tuning.

## G4 — user learning
- Usability pilot before claiming real effectiveness; see 07. Test users can produce arbitrary new text with fallback, not only play prompted known text. Track actual WPM, error and correction rates, interruption count, retention and musical skill transfer. Never declare musical education effective solely from typing speed.

Release levels: R0 mathematical/virtual demo after G0/G1 synthetic; R1 hardware alpha after FP-10 manual and G2 model tests; R2 corpus stenography after G3; educational claims only after G4 human evidence. Every release states missing gates.

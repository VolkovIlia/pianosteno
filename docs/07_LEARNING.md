# 07 — Педагогический движок и измерение переноса навыков

## 1. Модель обучения

Главная цель — не скорость steno, а реальная фортепианная техника. Семантическая функция жеста неизменна, педагогика выбирает допустимые aliases/режимы заранее, не меняет значение в середине исполнения. Учебный план разделяет skill evidence: `pitch_accuracy`, `rhythm`, `articulation`, `dynamic_control`, `chord_evenness`, `coordination`, `scale_fingering`, `position_shifts`, `voice_leading`, `sight_reading`, `motor_recall`. Последние четыре нельзя достоверно вывести только из MIDI; храним отдельно demonstrated score/teacher/optional camera and self-report, `unknown` не равно 0 или 100. Система оценивает действия, а не личность.

Curriculum graph prerequisites (пример):

| Stage | Musical tasks | Steno gain |
|---|---|---|
| L0 | QWERTY/VMPK, listen to pulse, 1 hand, 5 fingers, slow | onboarding, lookup, fallback |
| L1 | RH/LH simple 2-voice pulse R3, C major, repeated notes, even rhythm, release | 8 direct codes, 100–300 learned outlines |
| L2 | RH/LH 1-octave scale, tonic/dominant triads, legato/staccato | stable alternate carriers, direct words and punctuation |
| L3 | Triad inversions, arpeggios, independent bass, different keys | ≥1 000 words/morphemes, variable length gestures |
| L4 | Simple 2–3 voice leading, phrase shaping, V7 resolving, Alberti bass | phrase macros, distinct cadence semantics |
| L5 | Optional advanced polyphony, minor modes, modulation, counterpoint | rich stable profiles |

L0 one-hand fallback is production deliverable, not provided reference R3 (which uses both). If physical reach insufficient use certified smaller-span profile rather than expanding span. Do not claim curriculum equivalents to a conservatory.

## 2. Per-session assessment

For a given expected/selected gesture, onset align to tempo grid: `err_t = t_actual − t_expected` after calibrated systematic offset. Metrics median abs deviation, p95, signed bias; rhythm score over task-specific tolerance rather than absolute velocity. Pitch correctness exact set/edit rate, chord spread `max onset−min onset`; velocity dispersion within intended voicing, contrast vs prescribed `p/mf/f`; balance RH/LH relative targets. Key release gap/overlap approximates articulation (sustain off / account for pedal), not acoustic legato quality. Dynamic targets must be calibrated to device/user; never reward maximum velocity. `correct_note` is distinct from `accepted_text`; strict structural invalidity fails code, soft timing/dynamics feedback can be low with correct text. If emulator fixed velocity, omit dynamic score and do not update real mastery. All metrics tagged by source and profile. Avoid measuring independence of hands solely from note register if hand assignment unknown; call it coordination of prescribed parts.

Learning state: per skill and level store Beta(α,β) or EWA mastery and confidence/sample counts, time last practice, errors, max comfortable tempo. A simple deterministic policy: require prerequisite mastery evidence; select review due skills + 1 small new skill; use stable code aliases with high learning gain. Update with quality `q∈[0,1]` weighted by evidence reliability, e.g. α+=wq, β+=w(1−q); report credible interval, decay/review scheduled separately. Never infer fingers from MIDI as high-confidence. Practice scheduling: spaced retrieval for code memory (1d/3d/7d/14d initial review intervals adjusted by recall), deliberate interleaving after stable repetition, block new complex hand patterns until comfortable. No forced increased tempo. Cap fatigue and session duration through user controls; offer rests. `discomfort` immediately downgrade/stop, don't diagnose.

## 3. Pedagogical optimization

For selected next action and compatible realizations `g`, choose `argmin C_motor+C_style+C_time−λ·U_skill`; `U_skill = Σ unmet_k · opportunity(g,k) · success_probability` with prerequisite/tempo constraints and exposure quotas. Only offer variants already taught or explicitly introduced at boundary, not per character unpredictable adaptation. Avoid training-gain maximization that continually exposes weakest/most difficult skill; bound difficulty and repetition, balance hands and recovery. Keep an audit trail: reason for selected profile and pedagogical target. Learner chooses "use familiar variant" or "practice variant"; code semantics remain fixed.

## 4. Experimental validation (before claims)

A. Engineering usability: 5–10 volunteers with diverse hand sizes/keyboard experience for formative UI and failure modes (not statistical evidence of learning). Count time to first text, find code, recover typo, discomfort, dropouts, observed fingering. Use informed consent and anonymized logs. B. Pre/post randomized or matched active control, equal practice time (e.g. 20 min/day, 4–6 weeks as pilot design). Group A: PianoSteno writing; group B: conventional guided piano drills with matched targeted skills/time, plus baseline text composition control if feasible. Randomize assignment stratified by prior piano experience; pre/post blinded scoring of unseen C/G/D scales, triads, arpeggios, simple 2-hand excerpt at fixed tempo; retention test later. Pre-register primary outcome composite with component weights; effect estimate with uncertainty, not p-value fishing. Estimate sample size from pilot variance and educationally relevant minimum effect before larger trial, do not fabricate power. Teacher adjudication for technique and musicality, two raters/inter-rater agreement. Secondary: WPM, exact text CER, retention of code, musical style ratings, enjoyment, dropout. Report model vs observed hand/pose, note that MIDI lacks finger data. No claim "обучает правильной постановке рук" solely on symbolic or simulator tests. Release may say "тренирует движения, ритм и координацию с подсказкой аппликатуры" until human evidence.

## 5. User data

Skill history local only, no forced account/telemetry; export/delete optional. Raw typing content/notes not shared; replay export explicit. Separate test session content from personal text. Optional camera frame analysis in memory; deletion defaults, consent, no biometric identity recognition. Metrics export anonymized if user opts in; no cloud LLM needed.

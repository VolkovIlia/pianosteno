# 03 — Академический музыкальный движок

## 1. Семантика «правильной музыки»

Правильность относительна выбранному стилю; универсальной грамматики всех музыкальных традиций нет. Базовый стиль — учебная европейская тональная музыка XVIII–XIX вв., сначала 2 голоса melody+bass, затем 3–4 голоса и гомофонная фактура. Профиль содержит immutable rule set с идентификатором и версией. Правила ученической гармонии не навязывать унисонам/параллельным гаммам в отдельном drill mode; не смешивать drill и композицию. Метки chord/voice не выводить только из совпадения pitch class; они часть сертифицированного score, а decoder использует наблюдаемое состояние. Ведущий голос необязательно всегда верхняя нота при расширении; на MVP voice assignment однозначный и без перекрёста.

## 2. Правила профилей

| Rule ID | Предикат | Уровень |
|---|---|---|
| H-01 | Разрешённые scale degrees и гармонический словарь для key/mode. Ноты вне аккорда должны иметь явную роль | hard |
| H-02 | Разрешённая функция: T prolongation → PD → D → T, half cadence D, deceptive cadence D→vi только при явной схеме | hard |
| H-03 | В фактуре SATB: полнота трезвучий, допустимые удвоения/обращения, порядок голосов, интервалы между верхними голосами ≤ octave; неполные аккорды только оговорённые | hard |
| H-04 | Нет параллельных чистых квинт и октав между независимыми голосами при сходном движении; прямые интервалы outer voices проверять по профилю (консервативный R3 запрещает все сходные прибытия в P5/P8) | hard |
| H-05 | Вводный тон V→I разрешается в тонику; септима V7 — ступенью вниз; suspension prepared/held/resolved; исключения только явным правилом профиля | hard |
| H-06 | Мелодические скачки в пределах model, большие допустимые скачки получают контролируемое последующее движение; не путать pitch class и интервал в регистре | hard + soft |
| H-07 | Нельзя остановиться с неразрешённым обязательством при authentic cadence; half cadence допускает гармоническую открытость, но завершает локальные обязательства согласно своему rule set | hard |
| H-08 | Метр, сумма длительностей, тактовые границы, подготовка сильных долей, cadence placement | hard |
| H-09 | Ладовые неаккордовые звуки: weak passing/neighbor — шаг по ладу с обеих сторон, соседний возврат или одно направление. Accented passing/appoggiatura/suspension — только отдельные профили с resolution state | hard |
| H-10 | Phrase shape, мотивная повторность/вариация, фактурная связность, отсутствие монотонных повторов и скачков регистра | soft; ограничения min/max по учебной цели |

Состояние обязательств: список `(voice, resolution_degree, deadline_beats, allowed_motion, origin_role)`. Ребро не может удалить obligation без удовлетворения правила. Перед каденцией проверять список. Референс P2/R3 — подмножество с только chord tones и строгими наружными интервалами, без септаккордов и модуляций; `academic_templates.py` добавляет независимые шаблоны с H-03/H-04/H-09, ещё не единый codec.

## 3. Формальная грамматика

В production используем иерархическую грамматику с атрибутами, после bounded expansion компилируем в конечный граф. Параметры (key, meter, level, texture, end_kind, length). Базовая запись:

```
Section := Period+ CloseSection
Period := Antecedent Consequent | Phrase RepeatOrVariation Phrase
Antecedent := T_prol PD? D HalfEnd
Consequent := T_prol PD? D T_close
Phrase := T_prol (PD T_prol)? PD? D (T_close | HalfEnd | DeceptiveContinue)
T_prol := I (I6 | vi | melodic_extension)*
PD := ii6 | IV | ii | IV6
D := V | V7 | cadential_64_then_V
```

Звёздочки ограничить по beats и obligations. Это production DSL skeleton, не готовый список всех допустимых оборотов. `cadential_64` трактуется как доминантовая подготовка, не произвольная свободная тоника. Каждый символ грамматики разворачивается в конкретные SATB или 2-voice voicings, метр, роли, finger paths. Начальные/конечные voicing anchors, например T/I с кадансовой тоникой, определяют состыковку. Для длинного неизвестного текста не предсказывать точку: играть внутренние мотивы/продления; по достижению max phrase beats выполнить локальную каденцию без текстового знака, сохраняя текстовый режим. Для punctuation можно дойти до нужной границы через явный bounded bridge. Ученик играет bridge; приложение лишь показывает его.

## 4. Семантическая пунктуация

| Операция | Нотация/исполнение | Семантика |
|---|---|---|
| Space | Частое короткое продолжение / attachment | пробел, не обязательная пауза |
| Comma | Нефинальный мотив, локальный T/PD boundary, breath | `,` |
| Semicolon | Полукаденция/слабая authentic cadence | `;` |
| Colon | Подготовка контрастного мотива, остаётся возможность продолжения | `:` |
| Period | PD–D–T, предпочтительно perfect authentic cadence на сильной доле | `.` |
| Question | Half cadence на D с корректным завершением локальных obligations; continuation starts from compatible state | `?` |
| Exclamation | Отличимый кадансовый шаблон с явной структурной вариацией; динамика — feedback, не единственный бит | `!` |
| Ellipsis | Открытый оборот/фермата, допускаемое harmonic continuation | `…` |
| Dash, hyphen | Разные semantic code и музыкальные motifs; hyphen внутри слова не обязан закрывать фразу | `—` / `-` |
| Quotes / brackets | Явные open/close, bounded phrase-context stack с overflow fallback | `«»`, `"`, `()`, `[]`, `{}` |
| Newline / paragraph | Close phrase / period, reset motif context | LF / CRLF / абзац |
| Digits, symbols | Literal/mode action в законном музыкальном carrier | точный символ |

Пунктуация **никогда** не определяется только каденцией: cadence может быть обычным музыкальным bridge без текста. Разные семантические символы имеют различимые outline даже если каденция одного типа. R3/P2 используют все terminal punct `. ! ? … LF` как same tonic close для конструктивного baseline; отдельные half cadence/question, dynamic shapes и punctuation families — обязательны для M3. Не надо навязывать русскому синтаксису музыкальную симметрию: границы могут не совпасть, bridge решает это явно.

## 5. Извлечение и компиляция паттернов

Отдельно от MIDI исполнения обрабатывать score MusicXML/LilyPond (note durations, voices, tie, slur, phrasing, written fingering). Segment по метрическим границам 1–2 такта и мотивным границам (n-gram/self-similarity, cadence). Представить транспонируемый template `relative degrees + interval contour + rhythm class + harmonic roles + texture + entry/exit anchors + finger graph + skill tags`. Dedup по нормализованному pitch/time/voice, сохранять разницу black/white key geometry для аппликатуры. Библиотека содержит actual score source, provenance, hand-authored correctness certificate. Не копировать случайный пассаж из концертной пьесы в уровень новичка. Не использовать ML как единственный hard validator.

Синтез кандидатов: (1) grammar chooses functional progression; (2) voicing CSP: MIDI ints, pitch-class, voices, interval/obligation constraints; (3) rhythm/figuration expands chord tones, passing and neighbor notes; (4) fingering solver; (5) project to observable signatures; (6) graph compatibility + code assignment. Решать offline. Для аккордов reference 4 voices `[48,60,64,67]→[53,60,65,69]→[55,59,62,67]→[48,60,64,67]` проверены все 6 voice-pairs на переходе, вводный тон B3→C4, верхняя рука ≤9 semitones. Арпеджио и scalar passage с LH bass проверены в `academic_templates.py`. Все три — демонстрационные отдельные музыкальные фразы; нельзя считать их интегрированными outline только потому, что в JSON есть example literal.

## 6. Обязательные families MVP

- P2/R3 base carrier: simple two-hand pulse, broken intervals and articulation. Детерминированные phases, all 16 digits.
- Scales/scale fragments: 3–8 ступеней; стандартная аппликатура отдельно по key, сходящееся/расходящееся движение рук только в разрешённом профиле; passing roles в композиции.
- Chord strokes: одновременные триады (root, first inversion), двухручные chord+bass; проверка independent fingers, attack spread и voice leading. Chord window не должен раскодировать rolled chord как отдельный арпеджио без метрической структуры.
- Broken chords/arpeggios: finger crossing/position shifts с time bounds, cadence ending. LH patterns bass-root / broken triad / simple Alberti (на следующем этапе); RH melody can include scale.
- Cadences, bridges, rests: explicit semantic terminal and continuation, no invisible resets.

Для каждого family: finite candidates, supported key/tempo/hand-span, end anchors, skill tag, proof certificate, listening score. Интеграция новой family допускается только после joint prefix/observational test, viability proof, technique expert review. Не допускать обучающее «правильно», если только pitches подходят аккорду, но голосоведение/ритм не сертифицированы.

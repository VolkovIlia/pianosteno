# 12 — Фактически выполненный вычислительный эксперимент

Дата: 29.11.2026. Исследовательская среда Python 3.13 (stdlib), без реального MIDI-инструмента и MIDI GUI. Файлы отчётов — `artifacts/verification.json`, `robust_verification.json`, `academic_verification.json`. Скрипты воспроизводимы из корня архива. Референс написан заново, музыка оригинальная, частотные данные лицензированы отдельно.

## 1. Результаты

| Метрика | P2 | R3 |
|---|---:|---:|
| Состояния гармонической фазы | 4 | 4 |
| Различимых ячеек на фазу | 16 | 16 |
| Всего ячеек | 64 | 64 |
| Проверенные внутренние переходы нот | 192 | 320 |
| Все соседние пары ячеек | 1 024 | 1 024 |
| Бит/ячейку | 4 | 4 |
| Четвертных долей/ячейку | 2 | 3 |
| Бит/долю | 2 | 4/3 |
| Отклонённые одиночные удаления note-on | 416 | 544 |
| Отклонённые одиночные вставки note-on | 22 528 | 33 792 |
| Отклонённые одиночные замены высоты в том же slot | 36 192 | 47 328 |
| Необнаруженные одиночные переносы note-on в другой slot | 96 | 0 |
| Отклонённые одиночные переносы (полный перебор R3) | не агрегированы | 2 720 |
| Случаи текста с jitter ±30 ms | 257/257 | 257/257 |

В R3 всего проверено 84 384 одиночных мутации ячеек, все отклонены. Замены высоты ограничены 88 клавишами MIDI 21..108, time shift — перенос note-on на иной quantized slot одной ячейки; duplicate onset учтён как лишнее событие. Тест не оценивает перемещение/длительность note-off, шум педали, неверный темп, потерю целого жеста или два одновременных дефекта. Hamming distance между бинарными кодами 3; matching проверен отдельно в пространстве MIDI observations. R3 выбран предпочтительным стартом именно из-за обнаруженных в P2 96 undetected slot shifts. Увеличение длины жеста — инженерный компромисс. При фиксированной сетке смена ячейки через перенос одиночного onset также порождает одну deletion и insertion в двух ячейках, каждая невалидна; транспорт без известной фазы должен восстанавливаться отдельно.

Scalar coverage: референс декодировал каждое из **1 112 064** Unicode scalar values в резервной ветви F1 (с корректным END и padding), исключая 2048 surrogates; 9 испорченных потоков отклонены. Это не утверждение, что для каждого символа реально сгенерировано/исполнено 12 музыкальных ячеек: все их музыкальные компоненты проверены по замкнутости carrier, все символы — декодером. 257 строк, включая русский, смешанные знаки, Unicode, random fixtures, прошли end-to-end через clocked synthetic note-ons. R3 — отдельные 257 случаев с собственным random seed. Jitter uniform independent ±30 ms, window 45 ms at BPM72, известный origin. Реальный человеческий ритм не измерялся.

## 2. Словарный результат

100 первых строк FrequencyWords Russian OpenSubtitles 2018 (pinned commit в DATA_LICENSE.md), exact surface forms, raw frequency. Файл `fixtures/frequency_sample.tsv` включён; сформировано 404 записи, в т.ч. 8 direct, word codes, leading-space aliases, literal character table, punctuation. Unicode escape не перечисляется в словаре. `weighted_literal_cells_per_word` = 7.7787, `weighted_dictionary_cells_per_word` = 1.8059, −76.78%. Формула: `Σ f(w) min_cost(w) / Σ f(w)` для word forms; literal-only использует E+2 hex digits и space, full dictionary использует DP; **исключены** пробелы между словами, пунктуация, END/bridge, паузы, ошибки. Weighted sample evaluation on TRAIN data, not held-out. Полный 50k frequency file не скачался (DNS/download failed), никакие данные не выдуманы. Источник raw в web был доступен, первые 100 строк перенесены с табуляцией и атрибуцией. Цифра полезна для доказательства механизма, не для обещания скорости пользователя или сравнения со всеми реальными текстами.

Пример `я не знаю.` → hex stream `1020B780F000` (12 cells). P2 20 секунд при 72 BPM, R3 30 секунд. Это 3 слова и завершение с пунктуацией; не более чем иллюстрация медленного baseline. Теоретические 36/24 ячеек в минуту для P2/R3 при 72 BPM, без thinking pauses. Стремиться к более богатому short-stroke словарю после proof; не выдавать текущий baseline за высокоскоростной конкурент QWERTY.

## 3. Академические расширения

`academic_templates.py` создал оригинальные четыре такта I–IV–V–I для chord и arpeggio в 2/4, scalar passage в 4/4. Проверены три 4-голосных перехода (все пары голосов, включая parallel perfects, outer direct perfects, leading tone), шесть двухголосных harmonic boundaries и 11 неаккордовых passing/neighbor tones на слабой метрической позиции с stepwise resolution. При RH arpeggio/scale проверены leaps <=9 semitones, гармонические pitch classes, finger labels. В шаблоне аккордов RH simultaneous span <=9 и distinct ordered fingers. Не проверены физические движения и hand geometry; finger hints preliminary. MIDI-файлы `template_chords.mid`, `template_arpeggio.mid`, `template_scale_passage.mid`. Template literal in JSON is illustrative; **не интегрированы** в универсальный encoder/parser.

## 4. Независимая проверка экспорта

`demo.mid` прочитан отдельно через установленный `mido`: 73 note-ons, абсолютные tick timestamps преобразованы в milliseconds, восстановлен тот же stream. MusicXML — generated score P2; дополнительная структурная проверка (см. `reference/verify_artifacts.py`) проверяет сумму длительностей каждой руки, SMF обеих схем и трёх templates при наличии mido. Не выполнялся реальный playback и прослушивание/рендер MuseScore; эстетическая оценка и визуальная типографика партитуры требуют отдельного review.

## 5. Что нельзя утверждать на основании этого эксперимента

| Statement | Status |
|---|---|
| Все конечные точные строки кодируемы в reference grammar | PROVED by constructive escape + closure; fixed profile |
| Все reference grid cells satisfy encoded harmonic predicates | PASS exhaustive |
| No single grid event mutation in R3 aliases | PASS defined mutation model |
| Real-time VMPK / ALSA / Roland FP-10 works | NOT_RUN on target hardware |
| Full Russian corpus optimization / 1k word held-out | NOT_RUN, full corpus unavailable here |
| All academic styles, realistic motor safety/fingering | NOT_RUN, only constrained symbolic templates |
| Real pianist prefers these phrases / beauty | NOT_RUN |
| Skill transfer / correct hand posture | NOT_RUN, human study needed |
| Desktop application ready | NO, this is development package |

No open design questions handed back to the user: chosen initial stack/profile, fallback, data and acceptance plan. These are explicitly future engineering verification gates, not assumptions passed off as measurements.

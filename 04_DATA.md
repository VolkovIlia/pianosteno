# Данные и научная база
Проверенные публичные страницы, дата 2026-11-29. Файлы корпусов в текущем пакете не скачаны, лицензии каждой редакции и конкретного экспорта ещё должны быть зафиксированы при ingestion. Не считать доступность веб-страницы разрешением на перепубликацию.

| Источник | URL | Назначение / условия |
|---|---|---|
| OpenCorpora | https://opencorpora.org/?page=downloads | Морфология, размеченный текст, частоты из текста; сайт CC BY-SA 3.0, проверить конкретный dump и обязательства производного словаря. |
| StimulStat | https://doi.org/10.3758/s13428-017-0994-3 ; https://stimul.s-alexeeva.ru/ru_stimul/select_words/ | 52139 лемм, частоты, орфография/фонология. Не предполагать право на bulk reuse; сверить лицензию. |
| Russian Trillo | https://plover.wiki/index.php/Steno_layouts_and_supported_languages | Русская фонетическая стенография, wiki указывает 15k entries. Изучить layout/словарь, проверить код и лицензию до импорта. |
| Plover | https://github.com/openstenoproject/plover ; https://plover.wiki/index.php/Dictionary_format | Семантика outlines, форматирование, undo; reference, не обязательная зависимость. |
| Mutopia | https://www.mutopiaproject.org/index.html | MIDI и LilyPond, классический репертуар; проверить лицензию каждой редакции, отбирать PD/CC0/совместимые. |
| music21 | https://music21.org/music21docs/moduleReference/moduleCorpus.html | Парсинг, гармонический анализ, эталонный корпус; права на отдельные произведения различаются. |
| PIG | https://beam.kisarazu.ac.jp/saito/research/PianoFingeringDataset/ | Кандидат на исследовательский benchmark аппликатуры, не включать в дистрибутив до проверки лицензии. |
| MAESTRO | https://magenta.withgoogle.com/datasets/maestro | Кандидат на анализ timing/velocity; CC BY-NC-SA 4.0, не использовать в коммерческом pipeline без разрешения. |
| Diatony | https://github.com/sprockeelsd/Diatony ; https://ijcai.org/proceedings/2024/858 | Формализация тональной гармонии и голосоведения, референс CP/Gecode. Проверить LICENSE перед повторным использованием кода. |
| PianoText | https://doi.org/10.1145/2598510.2598547 ; https://resources.mpi-inf.mpg.de/pianotext/PianoText_DIS14.pdf | Оптимизация переходов музыкального/английского корпуса, 80+ WPM в исследованиях транскрипции; не переносить числовой результат на PianoSteno. |
| Rohrmeier | https://doi.org/10.1080/17459737.2011.573676 | Иерархическая грамматика тональной гармонии; основа bounded phrase grammar. |
| Parncutt et al. | https://static.uni-graz.at/fileadmin/_Persoenliche_Webseite/parncutt_richard/Pdfs/PaSlClRaDe97_FingeringModel.pdf | Эргономическая модель мелодической аппликатуры; ограниченная предсказательная точность, не медицинская гарантия. |
| Shannon | https://doi.org/10.1002/j.1538-7305.1948.tb01338.x | Теория информации, каналы с ограничениями. |

## Pipeline
Manifest JSONL: source_id, url, retrieval_date, revision, sha256, license_id, license_url, attribution, allowed_uses, partition, status. Запрещено ingestion при unknown license для production. Raw immutable, normalized versioned, derived reproducible. Не хранить персональную переписку в корпусе без явного consent. Dedup по hash и near-duplicate; split по документу/произведению/автору, не по отдельным нотам или словоформам одного документа. 80/10/10 начальный split с seed; при малом корпусе group cross-validation. Отдельный test domain: разговорные сообщения, технический текст, художественная проза, числа/URL, имена.

Language ETL: Unicode exact raw + отдельно NFC/lower для статистики; не объединять ё/е в кодеке. Токенизация с offsets, frequency unigram/bigram/trigram, морфемные кандидаты через размеченные данные или BPE/Unigram (не называть BPE лингвистической морфемой). Выделить слова с пробелами, знаки, многословные конструкции; canonical spelling и variants. Сначала top-1000 словоформ + 200 subwords + полное управление и fallback; размер увеличивать по held-out coverage, не по числу записей. Выход lexicon_candidates.jsonl: exact_text, count, context_counts, morphology, source, split. Цифры, пунктуация и редкие последовательности не выбрасывать.

Music ETL: отобрать педагогические пьесы/этюды Черни, Бургмюллера, Клементи, простые классические пьесы. Парсить MusicXML/LilyPond/MIDI; MIDI без голосов/аппликатуры маркировать incomplete. Извлечь meter, key, voice, pitch, onset rational, duration, harmony with confidence, fingering evidence, source measure. Хранить score и performance раздельно. Нормализация по ступеням; извлечь жесты и переходы с counts. Не подгонять тестовые произведения. Минимум 30 доступных легальных педагогических произведений как инженерная цель первой итерации; если меньше — отчёт coverage, не фальсифицировать. Педагог вручную размечает стратифицированную выборку жестов до выпуска учебного профиля.

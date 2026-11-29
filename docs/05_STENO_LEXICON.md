# 05 — Русский стенографический словарь и компилятор

## 1. Выбор системы

Орфографическая/морфологическая машинная стенография с фонетическими сокращениями только как явно выученные aliases. Русский обладает продуктивным словоизменением; фонетика не определяет написание (плод/плот, ё/е). Stem/affix — *exact string operations*, не автоматическое склеивание по наивной морфологии. «работ» + «ать», «ник», «а» — допустимые literal concatenation, но чередование корня/орфография требуют отдельных алломорфов или проверенного генератора. Анализатор лишь предлагает сегментации; `EmitMorph` хранит literal/attachment и не делает скрытых грамматических исправлений. Пользователь может писать имя/код/опечатку без словаря.

## 2. Конечная схема reference

Hex digits 0..F — музыкальные жесты, не физические клавиши. Разбор на root prefix:

| Prefix | Длина | Ёмкость | Использование |
|---|---:|---:|---|
| 0–7 | 1 | 8 | пробел и 7 наиболее частых словоформ |
| 8–B | 2 | 64 | явные знаки пунктуации + частые слова |
| C–D | 3 | 512 | менее частые слова, ведущий пробел+слово, морфемы |
| E | 3 | 256 | точные символы (кириллица upper/lower, ASCII, цифры, пунктуация и др.) |
| F0 | 2 | 1 | END + обязательный нулевой cadence bridge |
| F1xxxxxx | 8 | 1 112 064 valid | Unicode scalar value, 6 hex digits, reject surrogates/out-of-range |
| F2–FF | — | зарезервировано | commands/negotiation, не принимать как текст пока не реализовано |

Крафт: верхние ветви раздельны (8/16+4/16+2/16+1/16+1/16=1), F0/F1 и прочие reserved — дочерние, нет accepted prefix conflicts. Внутри cadence bridge-state ровно `(-phase)%4` digits `0`, они не являются пробелами. В reference punctuation closure следует decoded literal, включая Unicode escape того же знака. Empty string valid: END+bridge. Две строки могут иметь разные aliases, но один outline не имеет двух meanings. Reference dictionary 404 entries, sample only; большие словари требуют новых versioned branches, не переназначать занятые IDs. P2/R3 различаются музыкальным carrier, semantic hex идентичен.

Production v1: сохранить reference fallback как compatibility island, выделить F2–F7 explicit control prefix (`UndoToken`, `DeleteGrapheme`, `CancelPrefix`, `CapNext`, `ToggleLiteral`, `FinishParagraph`), F8–FD versioned extensions (`more word/morph subtrees` с fixed length or prefix tree), FE/FF resync/profile handshake только safe boundary. Точные opcode table и reservation в 14. F0 END — не одно Backspace. Введённый текст immutable log of operations, editor applies Unicode grapheme rules (UAX #29) для DeleteGrapheme, не удалять половину emoji sequence. UndoToken удаляет эффект последнего committed text operation (может быть целым словом), не лезет в MIDI state. Mode changes видимы и журналируемы; в буквенном режиме direct basic chars и universal escape; пробел auto optional с явным override.

## 3. ETL и кандидаты

Подготовить `words.tsv`, `ngrams.parquet`, `morphs.tsv`, `phrases.tsv` из разрешённых corpora; split document-level до всех подсчётов. Сохранять lower/upper exact, ё/е отдельно, punctuation/space статистику; нормализовать копию только для поиска статистики, source/output не нормализовать. Для слова/морфемы/фразы подсчитать counts, document frequency, genre robust frequency, code benefit over literal baseline. Для составного сокращения `gain(w)=freq(w)*(beats_literal(w)-beats_outline(w))-learn_cost(w)`; частый длинный literal может быть выгоднее короткого слова. При одинаковой морфеме сохранять разные attachment rules, exact text output. Частые bigram phrases (например «в том числе») не встраивать punctuation незаметно; если включают пунктуацию, требуется составная explicit semantic операция с музыкальным boundary. Homophones never implicit. Dictionary entries contain version, stable ID, display, literal, actions, outline, aliases, source/provenance, level, learning priority.

## 4. Оптимизация назначения

1. Generate mandatory literal/control paths (hard). Allocate reserved namespaces and stable compatibility. Compile candidate outline families and gesture signatures with `H/K/P` graph. Filter conflicts and unsafe edges.
2. Estimate language unigram and sparse bigram transitions (train). Music transitions cost from actual pedagogy corpus + ergonomic solver. For short strokes allocate common tokens by expected saved beats; frequency-only baseline and Huffman with unequal cost; tie-break stable.
3. Joint optimization: binary `x_{w,o}` for token→outline, at most one semantic owner per code, each required token assigned, learned entries locked, prefix constraints via trie or ancestor sets. Min linear costs plus weighted pairwise `y_{w1,w2,o1,o2}` via sparse top n-grams and local swaps. CP-SAT integer variables/cost scale, LNS/annealing deterministic seed; avoid full N² assignment matrix for 1e4 words. Keep certificate of valid solution, not proof global optimum. Gromov–Wasserstein/graph alignment optional initializer only if improves held-out.
4. Recompute reachability/decodability after assignment. If infeasible shrink extra lexicon, never mandatory fallback. Run heldout evaluation and Pareto comparison with letter-only and fixed stenography baseline. Freeze `lexicon_version`; distribute new versions as additive extensions. Do not silently retune personalized map.

Encoder offline shortest path over exact text and context (02). Lexical matching trie, deterministic tie-break by `(cost, stable_id, realization_id)`. Reference DP substring matches (can use a common word inside another if literal exact) for proof; production allows whole words/recognized morphemes/explicit chunks, because accidental segmentation harms memory. Use tokenizer boundaries and exact fallback. Word suggestion from prefix index + context frequency; never output prediction as if user played it. Store surface form literal; separate statistical lemma. If user edits a word after commit, use editor operation, no retroactive dictionary substitution. Steno mode optional formatting rules tested against literal mode.

## 5. Training and evaluation

Tier 0: mandatory 33 letters, punctuation, digits through fallback; 8 direct codes, visible lookup. Tier 1: 100–300 frequent word forms and morphemes, 10–20 new learned codes per bounded course (adapt actual load). Tier 2: ≥1 000 entries with documented coverage and real academic families, multi-key versions. Tier 3: productive morphology and personal macros. New codes must have stable semantic identity and can be introduced from known rhythmic/melodic grammar. Use spaced retrieval by known outline family; repeated use naturally reinforces it. Plover Trillo/JSON semantics useful reference, do not adopt literal hardware layout; source licenses check before importing dictionary. Plover GPL code not embedded by default. Output benchmark: exact match, words/outline and beats/word, char/word OOV, ambiguous prefix, lookup latency, entropy, skill distribution, collision and typo detection, held-out by genre. Reference training frequency sample result is not held-out and cannot establish 1k coverage.

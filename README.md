# PianoSteno — пакет агентской разработки v0.2
Дата: 2026-11-29. Рабочее название, не проверено на товарные знаки.

Цель: произвольное письмо посредством исполняемой человеком тональной фортепианной музыки; развитие переносимых навыков. Стенография, а не побуквенная клавиатура. Offline-first, Linux/Fedora KDE Wayland первым, затем Windows/macOS. Roland FP-10 и VMPK равноправные MIDI-источники.

## Порядок чтения
- AGENTS.md — обязательный контракт агента и этапы.
- 01_PRODUCT.md — пользовательские сценарии и требования.
- 02_MATHEMATICS.md — формальная спецификация и доказательства.
- 03_MUSIC_MOTOR.md — музыкальная грамматика и моторная модель.
- 04_DATA.md — источники, лицензии и воспроизводимый pipeline.
- 05_ARCHITECTURE.md — Rust, протоколы, интерфейсы, MIDI.
- 06_VALIDATION.md — испытания, метрики, выпускные ворота.
- 07_PEDAGOGY.md — учебная модель и эксперимент.
- 08_MIDI.md — настройка эмулятора и аппаратуры.
- 09_BACKLOG.md — задачи и зависимости.
- reference.py, validation.json, demo.mid — выполненный конструктивный эксперимент, не продукт.

Запуск: `python3 reference.py`. Никаких сторонних зависимостей. Скрипт повторно создаёт demo.mid и выводит отчёт. Проверены 2262 строки, 243 пары соседних музыкальных ячеек, 326 префиксных кодов. Не проверены реальное исполнение, фактическая аппликатура, корпусная оптимизация, музыкальное качество. Эталон не является финальной раскладкой.

---

## Реализация в этом репозитории (2026-11-29)

Это **R0 research prototype**, а не готовый продукт. Реализованы:

- Rust workspace из 12 crates: типизированная модель, P2/R3 carriers, prefix codec, гармония, аппликатура, MIDI, engine, editor, learning, compiler, desktop, CLI.
- Точный Unicode codec: 1 112 064 scalar values, 10 000 adversarial строк, END/bridge, controls F2–F7, extension F8–FD.
- Детерминированный vertical slice `MIDI → жест → digit → текст`; replay и QWERTY; ALSA enumeration через `dlopen` без root.
- Независимый checker: 64 ячейки, 0 коллизий наблюдаемых сигнатур, Hamming(7,4,3), 84 384 mutation-случая R3, 0 необнаруженных сдвигов.
- Корпус: FrequencyWords 50k (CC BY-SA 4.0), 5 глав Достоевского (PD-old) и 50 пьес OpenScore Lieder (CC0, 45 313 нот, 38 композиторов).
- Словарь: 25 141 словоформа, три политики; held-out 8.99 cells/word против 16.55 literal, −45.67%; теоретические 17.28 chars/min при 72 BPM.
- Desktop egui/eframe: документ, клавиатура, фаза, подсказки, ALSA/QWERTY, recovery, экспорт MIDI.

Команды:

```bash
python3 reference.py
cargo test --workspace
cargo test --release -p pianosteno-stenocode --test exhaustive -- --ignored
cargo run --release -p pianosteno-cli -- compile --root . --out profiles --seed 42 --iterations 3000 --bpm 72
cargo run --release -p pianosteno-cli -- music-scan --root .
cargo run --release -p pianosteno-cli -- validate-bundle --bundle profiles/transition_aware_swap-6da30aa94c25.json
cargo run --release -p pianosteno-desktop
```

Документы фактических решений и доказательств: `DECISIONS.md`, `EVIDENCE.md`, `BENCHMARKS.md`, `STATUS.json`, `reports/P*/acceptance.json`. VMPK, Roland FP-10, teacher review и human pilot в этой среде **NOT_RUN**; это открытые дефекты проверки, а не PASS.

# Corpus ETL

1. `fetch_texts.py` — pinned Wikisource public-domain held-out documents, retries/backoff, SHA-256 manifest.
2. `data/frequency/ru_50k.txt` — pinned FrequencyWords file (CC BY-SA 4.0), included with attribution.
3. `data/manifest.json` — source records, train/held-out document split, license and transformation.
4. Compile: `cargo run --release -p pianosteno-cli -- compile --root . --out profiles --seed 42 --iterations 3000 --bpm 72`.
5. Validate every bundle independently: `pianosteno-cli validate-bundle --bundle profiles/<id>.json`.

The dictionary builder merges the frequency list and train document counts, assigns mandatory fallback first, then optimizes word slots. Held-out documents are used only for evaluation.

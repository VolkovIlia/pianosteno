# Real music corpus: OpenScore Lieder (CC0-1.0)

Pinned revision: `38c5db510224d9facdc4b08d741fc788cfb58ea8`.
ETL: `tools/corpus/fetch_music.py` → `data/music/*.jsonl` + checksummed manifest.

| Metric | Value |
|---|---:|
| Pieces | 50 |
| Composers | 38 |
| Parts | 108 |
| Notes | 45,313 |
| Chord notes | 14,660 |
| Unique MIDI pitches | 79 |
| Pitch range | 21–100 |
| Staff 1 / staff 2 notes | 31,219 / 14,094 |
| Stepwise (±2 st) / leaps (>4 st) | 8,059 / 26,024 |
| Mean duration | 401.10 ticks @480 PPQ |
| Total span | 282,720 ticks |
| Content hash | `ecdfdc3c04539e3a2ac0302bf9d7c61237bace50b8c9fe0568b194be65c48cca` |

Validation: every piece has schema/divisions 480, CC0 license/source, nonempty notes, pitch ≤127, duration >0, known part ids, SHA-256 match against the manifest. `pianosteno-cli music-scan --root .` reproduces the stats.

Limits: this is Lieder (voice+piano), not a graded pedagogical piano method and not human performance. It does not validate R3 recognizability, fingering comfort, harmonic grammar on every style, or learning efficacy. Those remain separate gates. The MXL archives are not bundled; exact URLs and hashes are.

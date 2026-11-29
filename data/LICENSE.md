# Data licenses and attribution

## `data/frequency/ru_50k.txt`
- Source: FrequencyWords by Hermit Dave, commit `525f9b560de45753a5ea01069454e72e9aa541c6`
- URL: https://raw.githubusercontent.com/hermitdave/FrequencyWords/525f9b560de45753a5ea01069454e72e9aa541c6/content/2018/ru/ru_50k.txt
- Derived from OpenSubtitles 2018 surface frequencies.
- License: CC BY-SA 4.0 (data). Attribution required; derivative dictionary data is CC BY-SA 4.0.
- SHA-256: `6095f507cc167488ec66ada5a85ac50433503a08ad24a07c6eabdf54352c4e7f`
- The file is conversational subtitle frequency, not representative written Russian.

## `data/texts/dostoevsky_ch*.txt`
- Source: Russian Wikisource chapter pages of Ф. М. Достоевский, «Преступление и наказание» (1866).
- Author died 1881; pages marked PD-old. Public domain.
- Retrieved 2026-11-29. Exact page URLs and per-file SHA-256 are in `data/texts/manifest.json`.
- HTML was converted to plain text and navigation lines removed. Chapters 1–3 are train documents; chapters 4–5 are held-out and never used for dictionary assignment.

## Redistribution
Software code is AGPL-3.0-or-later. Frequency data and dictionaries derived from it remain CC BY-SA 4.0 and are not relicensed by the software license. Public-domain texts remain public domain. No PIG/MAESTRO or other research-only datasets are bundled.

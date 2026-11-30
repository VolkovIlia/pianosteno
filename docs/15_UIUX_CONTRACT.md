# 15 — Native UI/UX contract (U0–U7)

The executable UX reference is `PianoSteno.html`; the native implementation is
Rust/egui in `crates/desktop`. This document is the normative mapping between
them. If a token or string disagrees, the CSS `:root` block and this table win.

Absent inputs: the requested `PianoSteno_UIUX_v02` package, `AGENTS_UIUX.md` and
`design_tokens.json` are not present in the checkout or its history. The token
source is the prototype's `:root` block; the acceptance IDs `N*`/`I*`/`H*` below
are defined here and cross-referenced to `docs/10_ACCEPTANCE.md` A–E.

## Design tokens (`crates/desktop/src/ui/theme.rs`)

| Token | Value | Use |
|---|---|---|
| `bg` | `#131619` | window background |
| `side` | `#191d20` | sidebar |
| `panel` | `#1e2327` | cards/panels |
| `raised` | `#262d32` | buttons, tiles, pills |
| `line` | `#343d43` | borders, separators |
| `text` | `#e9eeed` | primary text |
| `muted` | `#9faeb2` | secondary text |
| `accent` | `#96dec1` | selection, focus, active nav |
| `accent_ink` | `#142c25` | text on accent |
| `lh` | `#a4d7b9` | left-hand notes/keys |
| `rh` | `#b4c9f2` | right-hand notes/keys |
| `warn` | `#edc68a` | expected notes, warnings |
| `err` | `#f1a5a0` | errors, wrong keys |
| body size | 14 px | egui `TextStyle::Body` |
| radius | 12 px | panels/windows; 8 px widgets/buttons |
| focus stroke | 3 px `#b4c9f2` (normal 2 px) | keyboard focus |

High contrast is the same layout with darker surfaces, white text, brighter
lines and a 3 px accent focus stroke. There is no second color convention.

## Pages and prototype mapping

| Page (`Page`) | Native module | Prototype block | Real data source |
|---|---|---|---|
| Learn | `ui/pages/learn.rs` | `targetPanel`, `player`, `aside` | `Plan`, engine snapshot, `PracticeStats` |
| Write | `ui/pages/write.rs` | `docPanel`, `wordPicker` | `Document`, `Catalog`, `Plan` |
| Transcribe | `ui/pages/transcribe.rs` | target/prepare flow | `Plan::from_text` |
| Dictionary | `ui/pages/dictionary.rs` | `dictionary()` | `Catalog` over the loaded lexicon |
| Progress | `ui/pages/progress.rs` | `progress()` | `PracticeStats`, `LearningState` |
| System | `ui/pages/system.rs` | `systemPage()` | `ImeClient` over the real socket |
| Settings | `ui/pages/settings.rs` | `settings()` | `Settings`, ALSA ports, `AudioHandle` |

Components: `ui/theme.rs` (tokens), `ui/shell.rs` (nav, top bar, status banner,
responsive switch at 870 px; sidebar 216 px, 188 px below 1100 px),
`ui/widgets.rs` (panel, eyebrow, pill, stat row, beat track, choice grid, search
line, metric tile, notice, focus window), `ui/notation.rs` (two staves, vector
clefs, key signature, noteheads, stems, beams, ledger lines, fingering, rest,
text alternative), `ui/keyboard.rs` (two-octave compact and 88-key keybeds),
`ui/labels.rs` (Russian names).

## Honest source labels

Every surface states what produced its numbers:

- QWERTY and VMPK are **simulator** sources. They never update technique skills.
- FP-10/ALSA hardware evidence is separate and only updates pitch, rhythm and
  chord evenness.
- Fingering is always a **proposal**, never observed.
- No audio is synthesized when the Pulse backend is unavailable; the controls
  are disabled with the real reason.
- The System page is a control/status surface, not a fake foreign editor field.

## Acceptance IDs

| ID | Requirement | Evidence |
|---|---|---|
| N1 | Seven pages render at 1000×700, 1280×800, 1920×1080; 870 px switch; keyboard reachable; no clipped Russian labels | `cargo test -p pianosteno-desktop --test ui_render`; native screenshots in `reports/uiux/` |
| N2 | Staff, both hands, durations/stems/beams, fingering, beat track, expected vs performed, keyboard, focus release, real sound availability | `notation`, `keyboard`, `audio` tests; `reports/uiux/audio-pulse.log`; screenshots |
| N3 | Learn/Write/Transcribe/Dictionary real flows with exact text | `--test ui_flow` |
| N4 | Focus/undo/recovery invariants: no stale phase, no phantom commit | `--test ui_flow`, engine `recovery` tests |
| N5 | Adaptive selection changes with due skills; simulator never upgrades hardware skills | `--test ui_flow`, `learning` tests |
| I1 | Protocol framing/role/epoch/security | `cargo test -p pianosteno-ime-proto` |
| I2 | Commit order, dedup, ack, unknown delivery | `cargo test -p pianosteno-ime-service --test socket` |
| I3 | Replay identity captured from the real session | desktop replay tests |
| I4 | One sink: no local text in system mode, no commit after focus loss/secure field/disconnect | `--test ui_flow`, socket tests; live secure field NOT_RUN |
| I5 | Package outside the repo | `scripts/verify-package.sh` from an arbitrary cwd |
| H1 | FP-10 USB note/velocity/chord/sustain/unplug | real device; otherwise NOT_RUN |
| H2 | VMPK→ALSA full transcript | real VMPK; otherwise NOT_RUN |
| H3 | Teacher review / human learning transfer | real humans; otherwise NOT_RUN |
| H4 | Live Fcitx + LibreOffice/Word/browser | target KDE host; otherwise NOT_RUN |

Cross-reference to `docs/10_ACCEPTANCE.md`: N1–N5 map to section **C**
(product/UX); I1–I5 map to **A/ B** (deterministic and device gates) plus the
system-integration item in **C**; H1–H2 map to **B**; H3–H4 map to **D** and
stay open until real hardware/humans are used.

## Window and environment contract

- Native title is exactly `PianoSteno`; the honest `R3 reference` marker is a
  top-bar pill, not part of the title.
- Default window 1000×700, minimum 860×580.
- `PIANOSTENO_WINDOW=WxH` (≥ minimum), `PIANOSTENO_START_PAGE=learn|write|
  transcribe|dictionary|progress|system|settings`, `PIANOSTENO_UI_SCALE=0.75..2.0`
  make screenshots reproducible. Invalid values fall back to defaults.
- Settings persist atomically to `<data dir>/settings.json`; a failed write is
  shown in the storage banner.

## Text and musical invariants

1. `engine.cell_index % 4 == current_phase()` at every boundary; mismatch is
   fail-closed `Recovery`.
2. Only `EngineEffect::Text` changes text. Musical recovery never rewinds text;
   text undo never rewinds notes.
3. Expected notes, audition, metronome and QWERTY sound are labeled and never
   enter the decoder. Only real transport events decode.
4. Exactly one sink: the local document or the external IME, never both.
5. An unavailable action is disabled with the exact reason; no fake success,
   metric, placeholder commit or silent fallback.

# PianoSteno UI/UX U0–U7 — implementation plan

Baseline: `93f7478` (0.2.0). Working tree has untracked `PianoSteno.html`, `AGENT_PROMPT.md`, `05_SYSTEM_IME.md`, and four prototype PNGs; treat them as inputs, not changes to preserve.

## Context

Replace the current native debug shell (`crates/desktop/src/ui.rs`: document text, one 88-key strip, raw MIDI log, debug recovery buttons) with the full Russian-language product UI from `PianoSteno.html`, connected to the existing deterministic engine. Add the missing instrument surface (real staff, expected/actual notes, fingering, keyboard, local sound, metronome), real writing/transcription/dictionary/adaptive practice pages, and a real Fcitx 5 system-input path. Keep the Rust/egui native app; the HTML is an executable UX reference only.

The requested package `PianoSteno_UIUX_v02`, `AGENTS_UIUX.md` and `design_tokens.json` are not present in this checkout or its git history. The normative inputs actually available are `PianoSteno.html`, `docs/01_PRODUCT.md`, `docs/07_LEARNING.md`, `docs/09_ARCHITECTURE.md`, `docs/10_ACCEPTANCE.md`, `docs/14_CONTRACTS.md`, root `05_SYSTEM_IME.md`, and the four screenshots. The CSS `:root` block in `PianoSteno.html` is the design-token source. Acceptance labels `N/I/H` are defined below and cross-referenced to `docs/10_ACCEPTANCE.md` A/B/C/D; this mapping is part of the contract because the package's own acceptance file is absent.

## Load-bearing invariants

1. `engine.cell_index % 4 == current_phase()` at every boundary; a mismatch is fail-closed `Recovery`, never a commit.
2. Only `EngineEffect::Text` changes text. Musical recovery never rewinds committed text; text undo never rewinds notes.
3. Never synthesize a performed gesture or text. Expected notes, audition, metronome and QWERTY sound are labeled and never enter the decoder; only real transport events decode.
4. Simulator/QWERTY/VMPK evidence never upgrades physical technique. FP-10/hardware evidence is separate; fingers are always a proposal, never observed.
5. Exactly one target sink: a local document or the external IME, never both. Focus/epoch changes invalidate pending external commits.
6. `cargo fmt`, clippy, tests, exhaustive Unicode and the independent checker stay green; no carrier/codec semantics change. The only codec refactor is additive and byte-compared against the old path.
7. Every unavailable button is disabled with the exact reason; no fake success, fake metric, placeholder commit, or silent fallback.

## Target architecture

```
MIDI (FP-10/VMPK/ALSA) ─┐
QWERTY (in-focus) ──────┼─> session_host ─> Engine ─> EngineEffect
IME adapter keys ───────┘        │                         │
                                └─ Score / RuntimeMetrics  ├─> local Document (UI)
                                                           └─> IME service (external commit)
```

New workspace members:

| Crate | Purpose | Depends on |
|---|---|---|
| `crates/audio` | PulseAudio simple API through `dlopen`; polyphonic additive synth; audition/metronome | `libc` |
| `crates/vocabulary` | manifest-pinned bundle loading and fixture fallback, shared by desktop and IME service | compiler, stenocode, model |
| `crates/session_host` | the existing desktop worker extracted: one thread owns `SessionRuntime`, deadlines and source drain | engine, midi_io, model |
| `crates/ime_proto` | versioned length-prefixed JSON IPC types, frame I/O, platform/adapter capability contract | serde, serde_json |
| `crates/ime_service` | user-only Unix-socket service: session host, focus epochs, arm/disarm, commit queue, unknown delivery | ime_proto, session_host, vocabulary, midi_io |

`crates/desktop` gains `pianosteno-audio`, `pianosteno-session-host`, `pianosteno-vocabulary`, `pianosteno-ime-proto`; its old `worker.rs`/`load.rs` become thin re-export or are deleted. `eframe` features become `["default_fonts","glow","wayland","x11","accesskit","clipboard"]`.

Modes:

- **Local**: one writing document/session shared by Learn, Write and Transcribe. Page switches preserve text and musical phase; they release held keys and cancel only an incomplete pending token. A lesson records `lesson_start_chars`/`lesson_start_cell` and appends to the current document; “Очистить документ” is an explicit confirmed action, never automatic.
- **System**: local input is stopped and the document receives nothing. The IME service owns the external sink. Switching back requires disarm.
- **Dictionary/Progress/Settings** never own a second decoder; Dictionary auditions through audio only.

## U0 — Baseline, contract and test seams

1. Create `.dev-docs/features/uiux/plan.md` as a byte copy of this file; run `deadlion_verify --action campaign --path .dev-docs/features/uiux/plan.md` (read `deadlion_verify --help` first). If campaign rejects the format, use `--action replan --reason "<exact output>"`; never edit verifier state.
2. Run and record baseline: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo test --release -p pianosteno-stenocode --test exhaustive -- --ignored`, `./scripts/verify.sh`. Save outputs under `reports/uiux/u0/`; a pre-existing failure is recorded, not “fixed” outside scope.
3. Add `docs/15_UIUX_CONTRACT.md`: the page inventory, prototype→native component mapping, the exact CSS token table (`#131619`, `#191d20`, `#1e2327`, `#262d32`, `#343d43`, `#e9eeed`, `#9faeb2`, `#96dec1`, `#142c25`, `#a4d7b9`, `#b4c9f2`, `#edc68a`, `#f1a5a0`, radius 12, 14 px body), the N/I/H acceptance IDs below, and the honest source labels.
4. Add `PianoStenoApp::new_for_test` / `run_ui_root` seams so tests can drive the real app without an `eframe::Frame`:
   ```rust
   pub(crate) fn new_for_test(ctx: &egui::Context, lex: Lexicon, data_dir: PathBuf) -> Self
   pub(crate) fn run_ui_root(&mut self, ui: &mut egui::Ui)
   ```
   `impl eframe::App::ui` only calls `run_ui_root`. Window defaults stay 1000×700, min 860×580; the native title is exactly `PianoSteno` (the honest `R3 reference` marker stays a top-bar pill). Parse `PIANOSTENO_WINDOW=WxH`, `PIANOSTENO_START_PAGE`, `PIANOSTENO_UI_SCALE` in `ui/config.rs` for reproducible screenshots.
5. Add initial `UiModel`/`Page`/`Settings` types and one navigation smoke test; no user-visible page is removed before its replacement exists.

Acceptance: existing suite green; baseline evidence saved; the app still opens at 1000×700.

## U1 — Native shell, theme and navigation

Replace `crates/desktop/src/ui.rs` with `crates/desktop/src/ui/mod.rs` and these modules:

- `theme.rs`: `pub struct Theme` with the exact tokens; `Theme::dark()`; `apply(&self, ctx: &egui::Context)` sets `Visuals` (dark, panel/window fills, selection, warning/error, widget rounding 8, window rounding 12), spacing (item 8, button padding 9×13), focus stroke 3 px `#b4c9f2`. No second color convention; all pages use `Theme`.
- `shell.rs`: `Page { Learn, Write, Transcribe, Dictionary, Progress, System, Settings }`; sidebar 216 px (188 below 1100 px) with brand `Ⅱ`, seven nav rows and exact Russian labels/icons from the prototype; active row `#2a3934`/accent border; top eyebrow + 28 px title; pills for `R3 reference`, timing, source; “Как играть” modal; status banner with `StatusKind::{Info,Warn,Error}`. Below 870 px the sidebar becomes a top nav row and the aside stacks below.
- `widgets.rs`: `panel(ui, title, |ui|)`, `eyebrow`, `pill`, `stat_row`, `beat_track`, `choice_grid`, `search_line`, `metric_tile`, `notice`, `focus_window`; all spacing/colors from `Theme`.
- `pages/{learn,write,transcribe,dictionary,progress,system,settings}.rs`: each renders real live data from the existing app in this stage (document text, snapshot, score, MIDI status, learning state). No page is an empty placeholder; U3 replaces the writing-specific panels with the plan/search UI.
- Move the MIDI port list/connect/disconnect and event monitor out of the right debug panel into Settings → “Источник MIDI” (collapsible “Последние события”); show port strings and explicit errors. System source state remains visible in the top bar.
- Persist `Settings` to `<data_dir>/settings.json` atomically (`write temp + rename`), load on start, and surface write failure in the storage banner. Fields: `bpm`, `timing`, `count_in_beats`, `sound`, `volume`, `hint_level`, `compact_keyboard`, `ui_scale`, `high_contrast`, `onboarding_seen`, `start_page`. Defaults: 72, elastic, 0, true, 0.35, full, true, 1.0, false, false, learn.
- Apply `ui_scale` with `ctx.set_zoom_factor`; high contrast adjusts `Theme` fills/text/focus; both are user-visible and testable. Keep `accesskit` enabled; do not claim a screen-reader pass without an actual AT-SPI reader.

Acceptance N1: all seven pages render at 1000×700, 1280×800 and 1920×1080 without panic; the 870 px layout switch works; every nav item is keyboard-reachable; no `…` truncation of Russian labels at the target sizes. Screenshot files are listed in U7.

## U2 — Instrument surface: staff, keyboard, sound, focus

### 2.1 Real staff renderer

New `crates/desktop/src/ui/notation.rs`:

```rust
pub struct StaffContext<'a> {
    pub score: Option<&'a pianosteno_model::Score>,
    pub expected: Option<&'a pianosteno_carrier::Cell>,
    pub cell_index: u64,
    pub active_slot: Option<u32>,
    pub show_fingers: bool,
}
pub fn draw_staff(ui: &mut egui::Ui, ctx: &StaffContext<'_>) -> egui::Response
```

Draw, in one `egui::Painter` per cell: two five-line staves, treble and bass clef paths (vector, not a missing musical glyph), key signature from `Score.key.fifths()` and `Score.meter.label()`, bar line at the cell end, noteheads (rotated ellipses), stems, beams for eighth-note groups, ledger lines outside the staff, and the finger number above/below the notehead when `show_fingers`. Map pitch with `[0,0,1,1,2,3,3,4,4,5,5,6][p%12] + octave*7`; the reference is C major so no accidentals are emitted for R3/P2, but the key-signature code must be data-driven for future profiles. Expected-but-not-performed notes use hollow/dashed noteheads and the `warn` color; performed notes use `rh`/`lh`; active slot gets a translucent vertical band. Empty cell draws a whole-measure rest. Add a text alternative under the staff: `"Ноты: LH До3 (5), RH До4 (1) …"` for accessibility and tests.

`draw_staff` must be allocation-bounded per cell (no per-frame score rebuild); it reads only the cell notes. Tests: pitch 21..108 never panics; ledger count for C3/C6; both hands placed on their staves; beam groups; finger labels present/absent by setting; zero notes draws a rest.

### 2.2 Keyboard and expected guidance

Replace `keyboard.rs` with `ui/keyboard.rs`:

```rust
pub struct KeyboardState {
    pub low: u8, pub high: u8, pub octave: i8, pub compact: bool,
    pub expected: Vec<(u8, pianosteno_model::Hand, Option<pianosteno_model::Finger>)>,
    pub held: Vec<u8>, pub wrong: Option<u8>, pub labels: bool,
}
```

Render the prototype's two-octave white/black key geometry (`48..71` plus octave, compact toggle), with the physical key label under white keys (`Z S X D C V G B H N J M`, `Q 2 W 3 E R 5 T 6 Y 7 U`), finger numbers on expected keys, LH green/RH blue, held amber, wrong red. Mouse press/release plays one note; chords are QWERTY or multi-touch only and are not claimed for mouse. The 88-key view is not a second convention; the compact keybed is the default and the octave shift is visible (`Октава: +0 · [ ]`).

`current_cell_pitches` in `keyboard.rs` is deleted. The expected set comes from the plan/cell, not from already accepted score notes; this fixes the #12 defect where the next cell was highlighted from the previous accepted cell. `score` remains the performed record only.

### 2.3 Focus router and physical layout

Replace `keys.rs` with `src/input.rs`:

```rust
pub enum FocusZone { Piano, TextField, Dialog, SystemInactive }
pub fn piano_input_allowed(ctx: &egui::Context, ui: &UiModel) -> bool
pub fn map_physical_key(key: egui::Key) -> Option<QwertyKey>
```

- Use `egui::Event::Key.physical_key.unwrap_or(key)`; map `egui::Key::{Z,S,X,D,C,V,G,B,H,N,J,M,Q,Num2,W,Num3,E,R,Num5,T,Num6,Y,Num7,U,OpenBracket,CloseBracket,Space}`. Do not use `key.name()` as the only mapping; that fails on non-Latin layouts.
- Gate all piano events on `piano_input_allowed`: no focused `TextEdit`/search/textarea, no modal, page in Learn/Write/Transcribe, local system sink not armed, not paused, no Ctrl/Alt/Meta. Space is pedal only then; otherwise it types in the search field.
- Handle Escape: close modal, else pause/resume. On viewport focus loss use `ctx.input(|i| i.focused)` and call `QwertySource::focus_lost`; send note-offs for every released pitch, stop all synth voices, set `StatusKind::Warn` “Окно потеряло фокус. Незавершённый жест не записан.”; do not clear committed text. This must be tested with a held chord.
- On page switch/arm/disarm/pause, release every held key, stop audio, send `SessionCommand::CancelPending` when a token is partial, and set a visible status. Only explicit cancel clears pending; ordinary focus loss never commits.
- QWERTY octave shifts are blocked while keys are held (existing behavior) and the status names the held count.

### 2.4 Local synth and metronome

New `crates/audio`:

```rust
pub enum AudioCommand { NoteOn{pitch:u8,velocity:u8}, NoteOff{pitch:u8}, AllOff,
    SetVolume(f32), PlaySequence{slots:Vec<Vec<u8>>,slot_us:u64}, Click{accent:bool}, Shutdown }
pub enum AudioStatus { Ready{backend:String}, Unavailable{reason:String}, Stopped }
pub struct AudioHandle { /* bounded SyncSender, status */ }
impl AudioHandle { pub fn start() -> Self; pub fn send(&self, c: AudioCommand) -> bool;
    pub fn status(&self) -> AudioStatus; }
```

- `pulse.rs` loads `libpulse-simple.so.0` with `dlopen(RTLD_NOW|RTLD_LOCAL)` and `libpulse.so.0` if needed; calls `pa_simple_new`, `pa_simple_write`, `pa_simple_drain`, `pa_simple_free` with S16LE, 48 kHz, mono. No build-time ALSA/Pulse headers, no root, no new system package. A dedicated render thread owns the handle; the GUI sends bounded commands (`try_send`; a full queue drops sound only, never input).
- Synth: 32-voice additive (partials 1/2/3 at 0.72/0.19/0.09), 12 ms attack, decay to 0.25 by 450 ms, 220 ms release; velocity scales gain; oldest voice stolen; render into a fixed `[f32; 256]` buffer and convert to i16. No allocation per sample. `PlaySequence` schedules the expected cell at `slot_us` spacing with note-offs; `Click` is a short accent/non-accent tick. `AllOff` on focus loss/pause/page switch/app close.
- Audition and metronome never call `feed_message`/the engine. Only key-down/up from the emulator do. Hardware ALSA input is never echoed locally by default (the instrument makes the sound); a Settings “локальный монитор” is out of scope for this plan.
- If the Pulse server/lib is unavailable, `AudioStatus::Unavailable{reason}` is displayed; the sound toggle is disabled, “Прослушать” is disabled, and no silent fallback. Tests cover the pure renderer, voice stealing, envelope and note-off; the actual device test is `reports/uiux/audio-pulse.log` and is PASS only if it opens.

### 2.5 Real measured observations

Extend the engine additively (no decoder change):

```rust
pub struct ObservedAttack { pub slot:u32, pub pitch:u8, pub t_us:u64, pub velocity:u8 }
pub struct CellObservation { pub cell:u64, pub phase:u8, pub digit:u8,
    pub expected: GestureSignature, pub observed: Vec<ObservedAttack>,
    pub origin_us:u64, pub slot_us:u64, pub caps: SourceCaps }
EngineEffect::CellObservation(CellObservation)
```

- `CollectingCell` gains `raw: Vec<ObservedAttack>`; `add_onset` takes `(slot,pitch,t_us,velocity)`; `on_attack` receives velocity from `LifecycleOutcome::Attack` (already carries it). Store every attack, including duplicates.
- In `commit_accepted`, emit `CellObservation` before `CellAccepted`, using `carrier.cell(phase,digit)?.onsets()` as `expected`. Update every exhaustive `EngineEffect` match in desktop, CLI and tests. `events_to_text` ignores it.
- Tests inject exact slot times/velocities and assert residuals, chord spread, duplicate counts and caps; QWERTY caps keep velocity but `synthetic=true`; no test calls a simulated velocity “physical”.

`crates/desktop/src/practice_metrics.rs` consumes observations:

- Simulator stats: attempts/accepted/rejected, per-slot timing residuals, chord spread, velocity distribution if hardware. Label “симулятор/QWERTY; не техника”.
- Hardware stats only when `!caps.synthetic`: `EvidenceSource::MidiObserved` updates `LearningState` for `PitchAccuracy` (1.0 accepted/0.0 rejected), `Rhythm` (`1 - median_abs_dev/max(15_000, slot_us/4)` clamped) and `ChordEvenness` for chords (`1 - median_spread/tolerance`). Never update `DynamicControl` without a prescribed target, never `Articulation` without release measurement, never `ScaleFingering`/`PositionShifts`/`VoiceLeading` without teacher/camera evidence.
- `PracticeRecorder::on_effect` is pure enough to test; `save_learning` runs on page leave/session end/exit, not every frame.
- QWERTY/VMPK simulator evidence **never** updates `LearningState`; this fixes the current `practice.rs` defect that records `MidiObserved` for synthetic input.

Acceptance N2: expected notes, both hands, real durations/stems/beams, fingerings, beat track and keyboard are visible and testable; mouse/QWERTY release leaves no stuck note; sound plays only when available; focus loss releases all.

## U3 — Content: Learn, Write, Transcribe, Dictionary, Progress, Settings

### 3.1 Exact plan and catalog

Add `crates/stenocode/src/codec.rs` additive API; keep `encode_body` byte-identical:

```rust
pub struct EncodedSegment { pub code: String, pub literal: String, pub bridge_cells: u8, pub phase_after: u8 }
pub fn encode_segments(&self, text: &str, start_phase: u8) -> Result<Vec<EncodedSegment>>
```

Refactor the existing DP walk into a private `plan_steps`; `encode_body` concatenates `encode_segments` and returns the same `(String,u8)`. Test: for the whole corpus, the reference fixture, adversarial Unicode and all start phases 0..3, `encode_body` equals the old output and `segments.map(code).join("")` equals it; every segment literal concatenates to the input; bridge cells are all `0`.

`crates/desktop/src/catalog.rs`:

```rust
pub struct CatalogEntry { pub code:String, pub literal:String, pub kind:TokenKind, pub level:u8 }
pub struct Catalog { /* by_code, lowercase literals, entries */ }
impl Catalog { pub fn from_lexicon(&Lexicon) -> Self;
    pub fn search(&self, query:&str, limit:usize) -> Vec<&CatalogEntry>;
    pub fn by_code(&self, code:&str) -> Option<&CatalogEntry>; }
```

Search ranking: exact code (hex, upper-insensitive), exact literal (case-insensitive), literal prefix, literal substring, code prefix; limit 12 in the writing aside and 40 in Dictionary. Cache only the current query result on query change; no scan per frame. Empty query returns the first entries by `(level,code)`, including `Пробел`, `я`, `не`, `.`, `,`, `!`, `?`, `B7 знаю` when present. Do not alter case/ё normalization of the committed text; search normalizes only the needle.

`crates/desktop/src/plan.rs`:

```rust
pub struct PlanSegment { pub code:String, pub literal:String, pub bridge_cells:u8 }
pub struct Plan { pub text:String, pub digits:String, pub start_phase:u8, pub segments:Vec<PlanSegment> }
impl Plan {
  pub fn from_text(codec:&Codec, text:&str, start_phase:u8) -> Result<Self>;
  pub fn from_entry(entry:&LexiconEntry, start_phase:u8) -> Result<Self>; // exact code + cadence zero bridge
  pub fn expected_digit(&self, accepted_inside:usize) -> Option<char>;
  pub fn expected_cell(&self, accepted_inside:usize, carrier:&Carrier) -> Option<Cell>;
}
```

`from_entry` uses `entry.code` and `close_padding` only for `is_cadence_literal`; it never re-encodes a word through a different cheaper code. `from_text` uses `encode_segments`; arbitrary/OOV text uses the universal `F1` literals automatically. A plan never commits text; the engine alone does.

Plan cursor rules:
- `accepted_inside = accepted_cells - plan.start_cell`; on `CellAccepted` append the digit; on `RolledBack{to_cell}` truncate to the absolute cell and clear `off_plan` if the prefix matches again.
- If an accepted digit differs from the plan, set `off_plan`, show “сыграно другое; текст не исправляется автоматически”, and keep the actual engine result. Do not rewrite the document.
- Undo/Backspace in a lesson/transcription invalidates the plan and shows “Продолжить с текущего места”; the next prepare starts at `snapshot.phase`.
- Session reset/rebuild clears plan and accepted digits but preserves text.

### 3.2 Learn page

`pages/learn.rs` + `lessons.rs`:

```rust
pub struct Lesson { pub id:&'static str, pub title:&'static str, pub eyebrow:&'static str,
    pub target:&'static str, pub stage:Stage }
pub const LESSONS: &[Lesson] = &[
  Lesson{id:"l0-first-word", title:"Первое слово", eyebrow:"Урок 01 / основы", target:"я", stage:Stage::L0},
  Lesson{id:"l0-space", title:"Пробел и фраза", eyebrow:"Урок 02 / пробел", target:"я не", stage:Stage::L0},
  Lesson{id:"l1-sentence", title:"Ячейки и простая каденция", eyebrow:"Упражнение 1 · обе руки", target:"я не знаю.", stage:Stage::L1},
  Lesson{id:"l1-punct", title:"Пунктуация", eyebrow:"Упражнение 2 · каденция", target:"Привет, мир!", stage:Stage::L1},
];
```

Render: lesson list (recommended/current; no hard lock, because later profiles are not certified), target text with done/active/next emphasis and progress, current gesture panel (target token or “Готов к вводу”, phase pill “До мажор · 3/4 · I · Тоника”), six beat boxes, staff, “Сейчас нажмите” note tags (`ЛР До3 · палец 5 Z`, `ПР До4 · палец 1 Q`), keyboard, “Пауза · Esc”, “Прослушать ячейку” (audio only), “Отменить жест”, “Начать упражнение заново”, stats aside, beginner “Как играть” steps, honest disclaimer that stepwise attacks are not rhythm/dynamics/fingering technique. Buttons with no current cell/target are disabled with reason.

Hint levels: `Full` (notes+fingers+keys), `NotesOnly` (no finger/keys), `Off` (only target); a Settings control changes it. This is progressive reduction, not a fake adaptive claim.

Metronome: Settings “Метроном” enabled only with sound; beat indicator uses `slot_us`/bpm; strict mode sets `count_in_beats=4` and shows `1 2 3 4` before the first cell. No timing score is claimed in elastic mode. Tempo changes require a boundary; use `SessionCommand::Rebuild`/`SetTempo` and show the new config; text preserved.

Recovery: show the exact `RejectReason`, the attempted/expected cell, and buttons “Повторить с текущего места”, “Отменить незавершённый токен”, “Начать заново”; no auto-correction and no guessed text. `Finished` is terminal until reset; the UI says so.

### 3.3 Write page

Document panel with exact text, caret, revision/undo depth, “Отменить слово”, “Копировать”, “Сохранить текст”, “Экспорт replay”, exact/formatted/literal mode indicators. The document is read-only to the mouse except explicit UI actions; stenographic text is inserted only by the engine. Search aside “Слово, морфема или знак”: query, result grid with literal/kind/cells/code, “Подготовить текст” for arbitrary query, “Подготовить жест” for a result. Selecting only plans; playing commits. Space/punctuation are explicit entries; show “Пробел вводится отдельным жестом”. Current gesture panel shows the planned token and expected cell; no cell selected -> “Выберите слово, символ или фразу”.

Export MIDI uses performed score; export replay uses records with actual source/timing (see U5). Save/export failures set `StatusKind::Error`.

### 3.4 Transcribe page

Text input (multiline) + “Подготовить партитуру” (disabled while a token is pending), target display with done/active/next and progress, current gesture/staff/keyboard, reset/restart, and a note that the plan is built from the selected lexicon + Unicode reserve. `Prepare` calls `Plan::from_text(codec, target, snapshot.phase)`; if the target is empty, disabled. If the user edits the target after starting, the old plan stays until re-prepare; show “цель изменена”. No auto-generated performance is claimed; the user plays every cell.

### 3.5 Dictionary page

Search by word/symbol/code; 40 results; detail card: literal/display name (space/newline/tab/NBSP), kind, level, code, cell count, expected staff, note list, finger proposals, “Прослушать” (audio only), “Использовать в письме” (switch to Write and set a plan; does not commit). Count label uses the real selected lexicon size (`lexicon.entries`), not the prototype's “404”. Control entries show their action and are not auditioned as notes unless a cell sequence exists.

### 3.6 Progress and adaptive practice

`pages/progress.rs` shows only measured data:

- Simulator tile group: “Верные атаки” accepted/attempts, “Завершено ячеек”, “Текстовые токены”, “Время в сессии”; explicitly “симулятор/QWERTY; не техника”.
- Hardware tile group: only if `!caps.synthetic` observations exist; show pitch, timing median/p95, chord spread, velocity range, sample count, credible interval, last practice.
- Skill list from `LearningState`: mastery, 95% interval, samples, due date, evidence source/reliability; skills requiring teacher/camera show “нет подтверждённых наблюдений”.
- Adaptive recommendation: `LearningState::select_practice(now, limit)` for due hardware skills; if none, use simulator lesson error rate to recommend repeat/next lesson. Display the reason; “Начать” switches to Learn with the chosen lesson and timing (strict + metronome for rhythm). This changes practice without changing token meanings. No claim of human skill transfer.
- Reset learning is a confirmed destructive action; it clears only local learning state, not text.

### 3.7 Settings page

Controls exactly as prototype plus real functionality: source (QWERTY / ALSA ports with list/connect/disconnect, real), listening tempo 30..200, timing (elastic/strict + count-in), sound on/off + volume + test tone, finger hints, compact keyboard, UI scale, high contrast, reduced motion, metronome, data directory (open/copy path), export, reset document/learning with confirmations. Everything unavailable is disabled with the reason. No fake “system input enabled” toggle here; that lives on System.

Acceptance N3/N4/N5: simulated end-to-end lesson reaches `"я не знаю."`; free writing commits an OOV word through literals; search never commits; transcription progress matches the target prefix; focus loss/undo/recovery leave phase/text invariants intact; adaptive selection changes with due skills and simulator evidence never updates hardware skills.

## U4 — Real system input (Linux Fcitx 5)

### 4.1 Protocol

`crates/ime_proto`:

```rust
pub const MAGIC: u32 = 0x50534D45; // "PSME"
pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_FRAME: usize = 65_536;
pub fn write_frame(w:&mut impl Write, msg:&Message) -> io::Result<()>; // u32 BE length + JSON
pub fn read_frame(r:&mut impl Read) -> io::Result<Message>;           // rejects 0, >MAX_FRAME, EOF
```

Messages (serde tag `type`, `deny_unknown_fields`):

```rust
pub enum Message {
  Hello{version:u16, role:Role, adapter_nonce:u64, pid:u32, platform:Platform},
  HelloAck{version:u16, service_nonce:u64, state:ServiceState},
  Context{nonce:u64, context_id:u64, focus_epoch:u64, active:bool, editable:bool,
          secure:bool, program:String, caps:AdapterCaps},
  ContextAck{accepted:bool, reason:Option<String>},
  Arm{nonce:u64, focus_epoch:u64},
  Disarm{nonce:u64, focus_epoch:u64},
  SetSource{nonce:u64, source:String},
  Key{nonce:u64, focus_epoch:u64, key:String, pressed:bool, repeat:bool, t_us:u64},
  Commit{nonce:u64, focus_epoch:u64, commit_id:u64, text:String, token_kind:String},
  Ack{nonce:u64, focus_epoch:u64, commit_id:u64, status:AckStatus},
  Preedit{text:String},
  Status{armed:bool, focus_epoch:u64, pending:String, phase:u8, source:String,
         delivery:Delivery, message:String},
  Reject{commit_id:Option<u64>, reason:String},
  Ping, Pong,
}
pub enum Role { Adapter, Ui }
pub enum Platform { LinuxFcitx5, WindowsTsf, MacOsImk }
pub enum AckStatus { SubmittedToClient, RejectedBeforeSubmit, UnknownDelivery }
pub struct AdapterCaps { pub preedit:bool, pub surrounding_text:bool,
    pub commit_with_cursor:bool, pub secure:bool }
```

`nonce` is the connection's adapter/Ui nonce; every message must match. `focus_epoch` must equal the service's current epoch for Arm/Key/Ack/Disarm. Frames over 64 KiB, wrong magic/version, unknown fields, stale epoch, wrong nonce and wrong role are rejected without a commit.

### 4.2 Session host extraction

Move `crates/desktop/src/worker.rs` to `crates/session_host/src/lib.rs`:

```rust
pub struct HostHandle { /* same channels */ }
pub struct HostUpdate { pub effects:Vec<EngineEffect>, pub snapshot:EngineSnapshot,
    pub metrics:RuntimeMetrics, pub score_delta:Vec<ScoreNote>,
    pub score_reset:bool, pub rolled_back_to:Option<u64> }
pub fn spawn(runtime:SessionRuntime, source:Option<EventReceiver>, max_pending:usize)
    -> Result<HostHandle,String>
```

Keep the existing `COMMAND_QUEUE=1024`, `TICK_INTERVAL=2ms`, `DRAIN_BATCH=512`, fault-before-drain and backpressure fault behavior. Desktop `worker.rs` becomes `pub(crate) use pianosteno_session_host::{HostHandle as WorkerHandle, HostUpdate as WorkerUpdate};` or is deleted after callers migrate. Tests move with the code; no duplicate worker.

`crates/vocabulary`: move `load.rs` logic, expose

```rust
pub fn load_vocabulary(get: impl Fn(&str)->Option<OsString>) -> Result<Vocabulary,String>
pub fn reference_lexicon(fixtures_dir:&Path) -> Lexicon
```

with the same manifest pin, SHA-256, profile and carrier checks. `reference_lexicon` resolves `PIANOSTENO_FIXTURES_DIR`, `<exe>/fixtures`, then cwd; package includes `fixtures/frequency_sample.tsv`. Desktop uses the crate; no silent fallback.

### 4.3 Service

`crates/ime_service`:

- `pianosteno-ime-service --profiles <dir> [--socket <path>] [--source qwerty|alsa:virtual|alsa:C:P]`.
- Socket default `$XDG_RUNTIME_DIR/pianosteno/ime.sock`; create dir 0700, lock file `ime.lock` with `flock`, remove a stale socket only when `lstat` says socket and owner uid is ours; bind socket 0600; accept one adapter + one UI; `SO_PEERCRED` must equal our uid.
- Load the pinned vocabulary through `vocabulary`; invalid bundle exits nonzero with the exact error and creates no socket that can commit text.
- Own one `SessionRuntime`/`HostHandle`; source `qwerty` consumes adapter `Key` messages and constructs `TransportEvent` with `SOURCE_QWERTY` and `SourceCaps::qwerty`; source `alsa` opens `midi_io::alsa::open_input` and ignores adapter keys (status says why). `SetSource` is allowed only disarmed; it stops the old source, starts a new session and reports the result.
- Arm only when a `Context` is active, focused, editable, not secure and not `Disable`, and source is available. On `Arm`, call `Start{now,caps}`; `pending` text is never committed until a complete `Text` effect.
- On `EngineEffect::Text` with `InsertLiteral` and armed epoch: enqueue one `Commit` with `commit_id = service_nonce + monotonic`; send in order. `FinishParagraph` commits exactly one `\n` with token kind `Control`. `UndoToken`, `DeleteGrapheme` and `CancelPrefix` are not sent as external text; reply `Reject{reason:"external editor owns undo/delete"}` and show status. This is the safe, documented limitation, not a fake undo.
- On `Ack SubmittedToClient`: mark delivered (API call only; UI wording “передано в приложение”, not “сохранено”). On `RejectedBeforeSubmit`: visible rejection. On `UnknownDelivery` or 500 ms without ack: disarm, clear pending/queue, never retry; status “Проверьте документ. Автоповтор отключён.”
- Focus/secure/read-only/deactivate/destroy/context change/new epoch: disarm immediately, clear queued commits and pending token, no commit. A commit already called before the epoch change is still `UnknownDelivery` unless the adapter acknowledges submission.
- Dedup: bounded `BTreeMap<commit_id, Instant>` (1024, 10 min); duplicate ack is idempotent; evicted IDs are not accepted. Adapter also dedups commit IDs for its process lifetime.
- No raw text in logs or storage; only IDs, epochs, statuses, counts. No network listener.

### 4.4 Fcitx 5 adapter

`packaging/fcitx5/` (C++17, official SDK, no Rust engine inside the IME process):

- `pianosteno.cpp`: `InputMethodEngineV2`; `keyEvent` maps `rawKey().sym()` and, when the locally cached service status says the context is armed and the key is a piano key, sends the press/release and calls `event.filterAndAccept()` without waiting for a synchronous reply. The service still validates nonce/epoch and drops stale keys; a key is never converted into text by the adapter. If the local status is unarmed, unmapped keys are not filtered, so the client keeps normal typing. `activate` sends `Context`/`Arm`; `deactivate`/`reset` sends `Disarm`; `destroy` disconnects. `filterKey` handles Escape only when armed.
- `ipc.cpp/h`: nonblocking Unix socket, framed protocol, dedicated reader thread; responses are pushed to a mutex queue and a pipe `addIOEvent` wakes the Fcitx event loop. All `InputContext` calls (`commitString`, `updatePreedit`, `deleteSurroundingText`) happen on the Fcitx event-loop thread, never in the reader thread.
- Before `commitString`: check pointer identity to the context, adapter nonce, service nonce, focus epoch, `hasFocus()`, `capabilityFlags()` for `PasswordOrSensitive`/`Disable`, and that the context was not destroyed. On mismatch or exception, ack `RejectedBeforeSubmit`; never call the API. After a successful call, ack `SubmittedToClient`; unknown exceptions ack `UnknownDelivery`.
- Preedit only when `CapabilityFlag::Preedit`: display the pending outline digits/“…”, not invented text; clear on focus loss. External undo/delete is not implemented; ack rejection and leave the editor's own undo.
- Config: `pianosteno-addon.conf.in` with `Library=libpianosteno`, `Type=SharedLibrary`, `OnDemand=True`, dependency `core`; `pianosteno.conf.in` with `Name=PianoSteno`, `LangCode=ru`, `Addon=pianosteno`, `Icon=fcitx-pianosteno`; install an SVG icon. `CMakeLists.txt` uses `find_package(Fcitx5Core REQUIRED)`, links `Fcitx5::Core`, `Fcitx5::Utils`, `Threads`.
- Build/install without root: `scripts/build-fcitx5-addon.sh` uses `FCITX5_SDK_DIR` or pkg-config; if absent, `dnf download --destdir .deps/rpms fcitx5-devel fcitx5`, extracts with `rpm2cpio | cpio -idm` into `.deps/fcitx5`, then CMake with `-DCMAKE_PREFIX_PATH=$PWD/.deps/fcitx5/usr -DFCITX_INSTALL_ADDONDIR=$HOME/.local/lib/fcitx5 -DFCITX_INSTALL_PKGDATADIR=$HOME/.local/share/fcitx5`. No system files. `scripts/install-ime-user.sh --prefix ~/.local [--write-env]` installs the service, addon, confs and prints the required `FCITX_ADDON_DIRS=$HOME/.local/lib/fcitx5`; `--write-env` writes `~/.config/environment.d/90-pianosteno.conf`, otherwise only prints. `packaging/systemd/pianosteno-ime.service` is a user unit; enabling/starting is the user's explicit action.
- Live evidence requires Fedora KDE Wayland + Fcitx chosen in KWin + LibreOffice/Kate/Firefox/Chromium. This environment is Hyprland and Fcitx is not installed; the addon build may be PASS with extracted SDK but live LibreOffice/Word/browser and secure-field checks are `NOT_RUN`, not PASS.

### 4.5 System page

`pages/system.rs` uses a read-only `ImeClient` (role `Ui`) over the same socket; it never commits. It shows service connection, service nonce, adapter platform, focused program (opaque ID/program only), epoch, armed/disarmed, source, pending outline, last delivery status, and the exact install/start commands. Buttons: connect/reconnect, set source (disarmed only), arm current context (service revalidates active/editable/not secure), disarm, refresh. If no adapter/context, arm is disabled with the reason. Do not reproduce the prototype's simulated LibreOffice field: it would be a fake sink. Unknown delivery shows the exact warning and no retry. All local input is stopped while armed; the local document does not receive external text.

Acceptance I1/I2/I4: protocol unit tests and a real Unix-socket fake adapter test pass; focus epoch/secure/duplicate-ack/disconnect/unknown-delivery tests pass; addon builds if the SDK is obtainable; live Fcitx/LibreOffice is `NOT_RUN` unless actually run.

## U5 — Focus, MIDI, recovery and one-sink integration

1. **One sink**: `UiModel.system_armed` gates all local `feed_message`, search plans and document writes. Arming releases held notes, stops audio, cancels a partial token and freezes local input. Disarming restores local input. Test both transitions with a held chord and a pending token.
2. **Focus**: `handle_focus_lost` releases every held pitch, sends note-offs through the active worker, stops audio, clears pending preedit, and never commits. For IME, adapter focus changes increment epoch and disarm; a commit queued for the old epoch is rejected before submit.
3. **MIDI faults**: retain the existing fail-closed ALSA overflow/fault/stale behavior; add UI surfaces for `SourceFault`, `QueueOverflow`, `StaleSequence`, `PhaseMismatch`, `CannotResync`, `SessionLimit`, `AlreadyFinished`. Recovery actions are only retry/cancel/restart; no silent continuation. Source switch stops the old ALSA session, starts a fresh worker/session, preserves text, clears records/score, and updates the replay identity.
4. **Replay identity**: replace the hardcoded `ReplayHeader { source, source_kind, timing, synthetic, caps }` with a `SessionMeta` captured at session start/source switch:
   ```rust
   struct SessionMeta { source: SourceIdRef, source_kind: SourceKind, caps: SourceCaps,
       timing: TimingMode, bpm: u16, decode_mode: DecodeMode, session_start: Micros, generation: u32 }
   ```
   Export uses `meta`; tests round-trip elastic/strict, QWERTY/ALSA, recovery, UI edits and incomplete sessions, and reject mismatched lexicon/codebook hashes. No “synthetic QWERTY” header for an ALSA session.
5. **Persistence**: `WriteQueue` keeps the existing doc id `desktop`; add `settings.json` atomic write and verify journal on reopen. Storage errors stay visible; input blocks when the queue is full. Test close/reopen after each action, injected DB error, read-only dir and cwd independence.
6. **IME service safety**: the service must not block the engine; commit queue bounded; if the adapter disappears, disarm and stop; if the service restarts, new nonce and no old ack accepted. Test with a second connection, oversized frame, stale nonce and disconnect after submit.

Acceptance I4: no duplicate commit, no commit after focus loss/secure field, no local text in system mode, and no commit guessed after unknown delivery.

## U6 — Platform architecture and packaging

1. Add `docs/16_PLATFORM_ADAPTERS.md` defining the same protocol/lifecycle for:
   - **Windows TSF**: COM text service, `ITfThreadMgr`/`ITfDocumentMgr`/`ITfContext`, `ITfEditSession`, `ITfInsertAtSelection::InsertTextAtSelection`; UTF-16 with surrogate-pair preservation; focus/secure/read-only capability mapping; no `SendInput`.
   - **macOS InputMethodKit**: `IMKServer`, `IMKInputController`, `insertText:replacementRange:`, `activateServer/deactivateServer`; client secure-field observation; no Accessibility keystroke injection.
   Include the exact `Context`/`Arm`/`Commit`/`Ack`/`UnknownDelivery` mapping and the capability flags each adapter must report. `ime_proto::Platform` already carries the identity. No empty platform source directories, no fake adapters, no “supported” claim without a host build.
2. Packaging: `scripts/package.sh` builds `pianosteno-ime-service`, installs `fixtures/frequency_sample.tsv`, `docs/15_UIUX_CONTRACT.md`, `docs/16_PLATFORM_ADAPTERS.md`, `05_SYSTEM_IME.md`, `scripts/install-ime-user.sh`, `packaging/systemd/pianosteno-ime.service`, and the built Fcitx addon only when `scripts/build-fcitx5-addon.sh` succeeded. If not built, the package manifest records `fcitx_addon: NOT_BUILT` with the reason; it never ships a placeholder `.so`.
3. Update `scripts/verify-package.sh` to check the new binaries, profile bundle, fixture, docs and manifest entries, and run from an arbitrary cwd. Update CI to run the new crate tests; Fcitx compile stays a separate local gate. After all new files are tracked, run `python3 scripts/manifest.py`, then `python3 scripts/status.py`; both `--check` forms must pass in U7. Do not hand-edit `MANIFEST.sha256` or status.
4. Add `DECISIONS.md` entries: D-017 native egui reproduction of the HTML UX; D-018 Pulse simple API via dlopen for sound; D-019 one local writing session, external IME as the only alternative sink; D-020 versioned IME protocol with focus epochs and unknown delivery; D-021 external undo/delete unsupported rather than guessed.

Acceptance I5: package clean-extraction smoke test from another cwd; new binaries start; no missing required file; addon status honest.

## U7 — Verification and evidence

Run after the last edit, in this order, recording actual output:

```bash
lsp diagnostics crates/desktop/src crates/audio/src crates/session_host/src \
  crates/vocabulary/src crates/ime_proto/src crates/ime_service/src \
  crates/engine/src crates/stenocode/src
omp-semgrep crates/desktop crates/audio crates/session_host crates/vocabulary \
  crates/ime_proto crates/ime_service crates/engine crates/stenocode
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --release -p pianosteno-stenocode --test exhaustive -- --ignored
./scripts/verify.sh
cargo test -p pianosteno-engine --test practice_observation
cargo test -p pianosteno-audio
cargo test -p pianosteno-ime-proto
cargo test -p pianosteno-ime-service --test socket
cargo test -p pianosteno-desktop --test ui_flow --test ui_render
python3 reference/verify_artifacts.py
python3 scripts/manifest.py --check
python3 scripts/status.py --check
```

Semgrep findings are evidence, not refactor orders; confirm relevance and do not mass-apply autofixes. The independent bundle checker, Hamming/profile counts and Unicode exhaustive tests must remain unchanged.

UI evidence:

- `cargo build --release -p pianosteno-desktop`.
- Launch with `PIANOSTENO_WINDOW=1000x700 PIANOSTENO_START_PAGE=learn` etc. Capture the actual window with:
  ```bash
  geom="$(hyprctl clients -j | jq -r '.[]|select(.title|startswith("PianoSteno"))|"\(.at[0]),\(.at[1]) \(.size[0])x\(.size[1])"')"
  grim -g "$geom" reports/uiux/learn-1000x700.png
  ```
  If Hyprland tools are unavailable, use the compositor's active-window capture and record the limitation; do not copy the HTML screenshots as native evidence.
- Required: Learn 1000×700, 1280×800, 1920×1080; Write 1280×800; Dictionary 1280×800; System 1280×800 (disconnected state is honest); high-contrast/Learn 1280×800. Inspect each image for clipped Russian labels, focus rings, staff/keyboard alignment and disabled reasons.
- `cargo test -p pianosteno-desktop --test ui_flow` must prove: lesson target exact text; OOV free-writing word exact; search does not commit; focus loss releases/no commit; undo preserves phase; recovery retry; dictionary audition does not feed the engine; transcription progress; adaptive recommendation changes; simulator evidence never updates hardware skill.
- `cargo test -p pianosteno-desktop --test ui_render` must render every page at 1000×700, 1280×800 and 1920×1080 from a headless `egui::Context`, assert shape output and no panic; this is native E2E, not a screenshot substitute.

System input evidence:

```bash
scripts/build-fcitx5-addon.sh 2>&1 | tee reports/uiux/ime-build.log
readelf -d .deps/build-fcitx5/libpianosteno.so | head
nm -D .deps/build-fcitx5/libpianosteno.so | grep fcitx_addon_factory
cargo test -p pianosteno-ime-service --test socket -- --nocapture
```

Build PASS only if the `.so` exists and the factory symbol is present. Live Fcitx/LibreOffice/Kate/Firefox/Chromium, secure-field and Word desktop are `NOT_RUN` unless actually executed on the target compositor; record exact commands and reasons. FP-10 USB, VMPK full transcript, callback p99, teacher review and human learning transfer remain `NOT_RUN` unless the hardware/humans exist. Do not mark a simulator transcript as hardware.

Reports: `reports/uiux/acceptance.json` with one entry per check:
`{"id":"N1_pages","status":"PASS|FAIL|PARTIAL|NOT_RUN","command":"...","evidence":["..."],"notes":"..."}`. Update `EVIDENCE.md`, `STATUS.json`, `DECISIONS.md` only after the checks; no hand-written PASS. Run `deadlion_verify --action verify`; resolve every listed failure. If the known OMP lifecycle gate fails, record `NOT VERIFIED` with the exact root cause and approved paths; never edit the allowlist or task identity.

## Critical files & anchors

| File | Anchor | Why |
|---|---|---|
| `crates/desktop/src/ui.rs` | entire debug frame | Replaced by `ui/mod.rs`; old panel/top/text/midi functions must disappear, not remain as a second layout. |
| `crates/desktop/src/app.rs` | `PianoStenoApp::new`, `feed_message`, `apply`, `refresh_hints` | Session/effect ownership moves to `UiModel` + `session_host`; hints become plan-aware. |
| `crates/engine/src/cell.rs`, `decode.rs` | `CollectingCell`, `commit_accepted`, `on_attack` | Only place to add measured observations; no decoder/carrier semantic change. |
| `crates/stenocode/src/codec.rs` | `encode_body` / new `encode_segments` | Additive plan API; byte-compare against the old encoder. |
| `packaging/fcitx5/pianosteno.cpp` | new | The real system adapter; all Fcitx API calls stay on its event loop. |

## Verification checklist

| ID | Check | PASS evidence |
|---|---|---|
| N1 | Seven pages, three sizes, responsive, keyboard reachable | `ui_render` test + 6 native screenshots |
| N2 | Staff/keyboard/sound/fingers/expected vs actual | notation tests, audio renderer tests, screenshot |
| N3 | Learn/Write/Transcribe/Dictionary real flows | `ui_flow` tests with exact text assertions |
| N4 | Focus/undo/recovery invariants | engine + app tests; no stale phase/phantom commits |
| N5 | Adaptive selection and honest metrics | learning tests; simulator never updates hardware skills |
| I1 | IME protocol framing/role/epoch/security | `ime-proto` + socket tests |
| I2 | Commit order, dedup, ack, unknown delivery | socket fake-adapter tests |
| I3 | Replay identity with real sources | replay round-trip tests |
| I4 | One sink, focus loss, secure field, disconnect | app + service tests; live secure field NOT_RUN |
| I5 | Package lives outside repo | `verify-package.sh` from arbitrary cwd |
| H1 | FP-10 USB note/velocity/chord/sustain/unplug | `lsusb` real device; otherwise NOT_RUN |
| H2 | VMPK→ALSA full transcript | real VMPK install; otherwise NOT_RUN |
| H3 | Teacher review / human learning transfer | real humans; otherwise NOT_RUN |
| H4 | Live Fcitx + LibreOffice/Word/browser | target KDE host; otherwise NOT_RUN |

## Assumptions & contingencies

- **Missing UIUX package**: the HTML, CSS tokens, four PNGs and `05_SYSTEM_IME.md` are the available spec. If the user later supplies `AGENTS_UIUX.md`/`design_tokens.json`, replace token values and page copy before U1; the architecture and test seams stay.
- **Audio backend**: PulseAudio simple API is available here (`libpulse-simple.so.0`, server on PipeWire). If a target lacks it, show `Unavailable{reason}` and disable sound; never fake sound. Do not add ALSA headers/system packages.
- **Fcitx SDK**: `fcitx5`/`fcitx5-devel` are not installed. The build script may extract Fedora RPMs into `.deps` without root. If download/build fails, the addon build and live IME are `NOT_RUN`; the service protocol still passes. Never ship a placeholder `.so`.
- **Compositor**: this environment is Hyprland, not KDE. Native screenshots use the actual Hyprland window; KDE-specific Fcitx/KWin/LibreOffice evidence is `NOT_RUN` unless run on the target host.
- **`accesskit`**: enabling the feature requires downloading crates; if the build cannot fetch it, keep visual/high-contrast/focus checks and mark screen-reader evidence `NOT_RUN`; do not claim a screen-reader pass.
- **Engine observation refactor**: if extending `CollectingCell` breaks a replay or phase test, keep the existing decoder path untouched and emit observations from a side buffer only after `finalize_cell`; do not alter commit/recovery semantics to make metrics pass.
- **Plan API**: if `encode_segments` cannot be made byte-identical, leave `encode_body` as the only encoder and implement `Plan` by decoding the encoded stream with the public decoder; do not ship a second lossy encoder.
- **External undo**: Fcitx/TSF/IMK adapters do not guess surrounding text. If the editor cannot be verified, external undo is rejected with the editor-owned-undo message; this is a designed limitation, not a failed test.

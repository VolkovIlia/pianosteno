# 09 — Техническая архитектура и инженерные решения

## 1. Стек и deployment

Rust stable, native desktop, Fedora KDE Wayland first. UI: egui/eframe (native Wayland/X11 fallback, no web runtime), choose compatible stable versions in Cargo.lock; score renderer own small typed notation model (MusicXML export), avoid writing full engraver; advanced renderer adapter optional later. Build `cargo build --release`; native CLI independent of GUI. MIDI via `midir` ALSA sequencer; optional JACK backend not required. MIDI messages parser small typed component or `midly` for SMF; no heavy dependency for live event. Local persistence: SQLite via `rusqlite` bundled SQLite if target packaging needs reproducibility, migrations, WAL, transactions, foreign keys. Serde for versioned JSON/TOML, property testing `proptest`, fuzz `cargo-fuzz`, benchmarks Criterion or explicit timing harness. Unicode segmentation `unicode-segmentation`. Data/solver offline Python (music21, OR-Tools CP-SAT if license vetted, Pandas/Polars optional), deterministic JSON/compact binary compiled profiles; no Python required for runtime. Rust core imports compiled artifacts, verifies checksum/schema/proof constraints; no solver service in real-time. Use `mido` for external fixture validation, not necessary in runtime. Avoid dependence on remote LLM or MIDI cloud.

## 2. Workspace decomposition

```
pianosteno/
  Cargo.toml, Cargo.lock, rust-toolchain.toml
  crates/
    model/          # IDs, normalized events, profile, score, action
    carrier/        # codebook, observation matcher, graph, certificates
    stenocode/      # trie/FST, lexical codec, prefix, control state
    harmony/        # explicit validators/grammar (offline/compile)
    fingering/      # DP, constraints, calibration (offline/compile)
    midi_io/        # midir adapter, normalization, replay, qwerty
    engine/         # realtime worker orchestration, clock, commit/recovery
    editor/         # document/undo/formatting operations, persistence boundary
    learning/       # skill evidence and scheduling
    desktop/        # GUI, MIDI monitor, score, lookup, editor, accessibility
    cli/            # inspect, replay, encode, verify, compile import/export
  tools/corpus/     # reproducible offline ingestion and optimizer
  profiles/         # versioned certified assets, references, manifests
  tests/fixtures/   # Python artifacts, goldens, mutations, replay JSONL
  reports/          # actual evidence, benchmarks, experiment plans
  docs/             # this package
```

Dependencies acyclic: model <- carrier/stenocode/harmony/fingering/midi_io; engine depends on carrier, stenocode, MIDI trait, editor, learning; CLI/Desktop depend engine. Offline compiler consumes harmony/fingering model and emits carrier; no cycle. No unbounded global state; session owns decoder, document handle and snapshot version. Core deterministic `step(event)->Vec<EngineEffect>` with injected clock; effects external to core. Runtime error enum distinguishes structural invalidity, clock drift, transport loss, unknown profile, corrupt asset, forbidden operation, ambiguity; no catch-all success. UI renders immutable state, doesn't mutate decoder directly.

## 3. Runtime thread and scheduling

Callback copies at most supported MIDI bytes and timestamp into bounded nonblocking queue (capacity initial 4096). No UI, disk, solve, allocation-heavy logging, mutex wait, file IO, network. Callback overflow sets atomic fault and wakes worker; reject pending and require reset, not drop silently. Worker event-driven (clock/timer via monotonic time), bounded candidates: precomputed signature hash/trie; priority queue for pending slots; `deadline` event closes known window. `Engine::step` normalizes lifecycle, matches observed signature, advances prefix; text commit transaction + snapshot. Disk writing separate bounded persistence worker with WAL and explicit ack/failure; user sees pending durable state; don't report persisted if write failed. Metronome/audio optional separate worker, no output note substitution. UI snapshots ≤60 Hz, no per raw event redraw; renderer virtualizes long document, paged score.

Runtime no allocation in callback on warmed path; per gesture bounded O(n log n) for sorting ≤max_events, O(1) average lookup/hash, prefix trie O(outline len), no scan across entire dictionary. For suggestions prefix index + bounded top-K; expensive search off realtime worker. Precompile `CompiledProfile` row tables from graph: `next[state][code]`, normalized signature hash -> `{code, next, feedback_spec}`, `required actions`, bridge path. Ensure open addressing/hash worst case bounded by max candidate cap or static perfect map. State limit max 100k initial; assets load-time budget and explicit caps. Use packed bitset/MIDI notes as indices; don't optimize blindly before profiling.

## 4. API contracts (see 14 for detail)

```rust
trait MidiSource: Send {
  fn capabilities(&self) -> SourceCaps;
  fn start(&mut self, sink: EventSink) -> Result<SourceSession, MidiError>;
  fn stop(&mut self) -> Result<(), MidiError>;
}
trait Clock { fn now_us(&self) -> u64; }
struct Engine { /* deterministic state, no global device */ }
impl Engine { fn step(&mut self, event: EngineEvent) -> Effects; }
trait ProfileValidator { fn validate(&self, profile: &CompiledProfile) -> ValidationReport; }
```

Exact API names may change by ADR only if invariants preserved. For physical note IDs use `u8`, checked 0..127; times `u64` µs, sequence `u64`, overflow handled. Stable IDs newtypes. Musical score time use rational or integer ticks (e.g. PPQ 480/960, denominator checked), integer semitone/key pitch + enharmonic spelling metadata; don't use f32 time accumulation for grid. Musical degrees include key spelling (F# vs Gb). Capabilities `hardware_velocity`, `pedal`, `is_synthetic`, `finger_observation`; optional values not fabricated. State version, profile and lexicon hashed.

## 5. Local data model

SQLite tables: profiles(id, version, hash, json_path, source_manifest); lexicons(version, hash, asset); documents(id,title,created_at,updated_at, current_revision); operations(document_id, revision, action_json, text_before_hash, text_after_hash, profile_hash, committed_at); sessions(id,doc,profile_hash,lexicon_hash,source,tempo,key,start,finish,status); gestures(session_id,index,phase,code,observation_ref,status, timing_summary, skill_evidence); skill_state(user_local,skill,profile,alpha,beta,samples,last_at); calibration(version,device,geometry,comfort_params); settings. Raw MIDI capture optional and local, only summaries by default; if replay requested save session file atomically and link hash. Transaction per commit or small batched with visible durable ack, operation IDs idempotent. Recovery replay log verifies state hashes; if profile asset missing render text from stored operations but cannot replay music, explicit error. No cross-device sync/account in MVP.

Editor uses exact UTF-8; `InsertLiteral`, `DeleteGrapheme`, `UndoToken`, `ReplaceSelection` explicit operations. Render steno with optional auto-space/cap rules stored in operation log. Selection bounds grapheme aware; Unicode control characters accepted as text data but UI escape visualization, avoid executing content or treating untrusted text as commands. External copy/paste opt-in and plain text only. No automatic system-wide key injection by default.

## 6. System-wide input

MVP scoped to application, Copy/Save/Export with keyboard focus. KDE Wayland intentionally restricts global fake input; don't bypass via uinput/root or disable security. Later explicit IME/desktop portal/compositor-supported API, evaluate KDE-specific integration, user-granted permissions, focus indication, stop switch; Wayland IME capability not assumed. If API unsupported show local editor+clipboard fallback. Windows/macOS integrations separate adapters with permissions. Clipboard history may be managed by OS; inform user. Never send text to unrelated target due to focus change. OS output is separate optional sink with tests; not allowed to alter musical decoder.

## 7. Performance/security/operability

Targets (test on target machine, not existing measures): callback p99 <1 ms, processing p99 <5 ms excluding intended rhythm window, post-window commit p95 <50 ms and p99 <100 ms, no dropped event under 1k events/s synthetic 10 min; memory core <64 MB with 10k lexical items, app RSS <250 MB target (report renderer overhead), startup <2 s local release; profile compile offline with deterministic checkpoint/certification. Limits for import: file size max 100 MB default, JSON max depth, MIDI length/cell cap, reject decompression bombs, invalid UTF-8, NaN/overflow, paths escaping allowed root. Validate all artifacts before install (schema/hash/license/semantic proof), do not execute dictionary text; no arbitrary user command macros. No network by default; no hidden telemetry. Log structured errors with redacted text, local opt-in diagnostic trace, latency histograms, dropped notes, parser ambiguity, device reconnect, profile build proof. Benchmarks and regressions per CI. Signed release/update later; provenance of external deps, SPDX inventory and reproducible build. Check licenses separately for score/data/code.

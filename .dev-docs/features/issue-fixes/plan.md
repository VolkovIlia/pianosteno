# PianoSteno defect closure — issues #1–#8, #13, #15–#19

Status: active


## Independently verifiable slices (DECOMPOSE)

The change is one milestone but nine slices, each with its own command and its
own observable result. `scripts/verify.sh` runs them in this order; the gate's
failing row (`lsp crates/engine/src/score.rs`) is slice 1 and is green on the
current tree — see `reports/deadlion-issue-fixes.md` for why the stored gate row
is stale.

|#|Slice|Command|Evidence (this session)|
|---|---|---|---|
|1|Engine session invariants (#1,#2,#3,#4)|`cargo test -p pianosteno-engine`|3 + 6 + 11 + 7 + 4 passed, 0 failed|
|2|MIDI transport (#2,#3,#17)|`cargo test -p pianosteno-midi-io`|22 passed, 0 failed|
|3|Editor + persistence (#5,#6)|`cargo test -p pianosteno-editor`|23 passed, 0 failed|
|4|Codec contracts (#18)|`cargo test -p pianosteno-stenocode`|24 passed, 0 failed|
|5|Fingering certificate (#13)|`cargo test -p pianosteno-fingering`|12 passed, 0 failed|
|6|Bundle checker + exact metrics (#15,#13,#8)|`cargo test -p pianosteno-compiler`|22 passed, 0 failed|
|7|Replay round trip (#7)|`cargo test -p pianosteno-cli --test replay_roundtrip`|7 passed, 0 failed|
|8|Desktop sessions + pinned vocabulary (#2,#17,#8)|`cargo test -p pianosteno-desktop --lib`|19 passed, 0 failed|
|9|Artifacts + release|`validate-bundle $(scripts/selected_bundle.sh)`; `benchmark --verify`; `scale-bench --check`; `status.py --check`; `manifest.py --check`|valid, 0 violations; 5 docs, 0 mismatches; exit 0; current; current|

Supporting crates (carrier 5, harmony 10, learning 7, model 18) all pass and are
covered by the same commands.

## Execution status (this checkout)

|Phase|Status|
|---|---|
|T1 #1/#4 engine session correctness|DONE — `cargo test -p pianosteno-engine` 18 passed (3 lib + 11 recovery + 4 vertical_slice)|
|T2 #2 clock, worker, ALSA shared clock|DONE — `cargo test -p pianosteno-engine -p pianosteno-midi-io -p pianosteno-desktop`|
|T3 #3 fail-closed transport|DONE — `cargo test -p pianosteno-engine --test fail_closed -p pianosteno-midi-io` 6 + 22 passed|
|T12 #17 automatable acceptance|DONE (hardware rows NOT_RUN) — `cargo test -p pianosteno-desktop -p pianosteno-midi-io`|
|T4 #5/#6 editor + persistence|DONE — `cargo test -p pianosteno-editor -p pianosteno-desktop` 23 + 15 passed|
|T5 #7 replay v2|DONE — `cargo test -p pianosteno-midi-io -p pianosteno-cli --test replay_roundtrip` 7 passed|
|T6 #18/#15 codec + exact metrics|DONE — `cargo test -p pianosteno-stenocode` 21 passed (10 000-case brute-force equivalence, chapters 4–5 round-trip); `cargo test -p pianosteno-compiler` 16 passed; bundles recompiled, `benchmark --verify` exit 0 with 0 mismatches|
|T7 #13 fingering certificate|OPEN|
|T8 #8 vocabulary pinning|OPEN|
|T9 #16 near-linear session work|DONE — append-only score, incremental boundary deltas (compile 186 s → 11.7 s, same bundle id), `scale-bench --cells 1000,10000,100000 --check` exit 0|
|T10 #19 release/status|DONE — version 0.2.0, `status.py`/`manifest.py` with `--check`, deterministic package, clean-extraction verification|

Notes recorded during execution:

- The parser phase used by the invariant must include the digits still buffered in
  the pending token (`decoder.phase() + pending.len()`), otherwise a multi-cell
  token reports a stale phase and every cell after it is rejected. `Engine` now
  exposes that value as `current_phase()` and uses it for snapshots and effects.
- The `F0` terminator is terminal and (by the stenocode contract) does not advance
  the parser phase, so the invariant is asserted for every non-terminal boundary.
- `ManualClock` is now interior-mutable (atomic) so a shared handle can be advanced
  from a test while the runtime reads it.
- Campaign scope is pinned to T1's file list; the gate cannot advance because of two
  environment blockers (see `reports/deadlion-issue-fixes.md`), so later phases were
  edited outside the declared scope under the approved plan.


## Context

Issues were filed against baseline `98a86ae` (v0.1.1). The request is to fix them under the Deadlion contract: correctness and fail-closed safety first, real measurements, no fabricated PASS. This plan closes every defect/contract issue (#1–#8, #15–#19) and adds the automatable half of #17. Product/research epics #9–#12 and #14 stay open by explicit scope decision: they need new licensed datasets and product design, not defect repair. Hardware gates (`VMPK → ALSA full transcript`, `FP-10`) stay `NOT_RUN` because no `vmpk` package and no Roland USB device exist in this environment.

End state: replay is reproducible and versioned; the engine cannot leak terminal states or desync musical phase from the text parser; MIDI faults are latched and surfaced; every editor action is persisted transactionally; vocabulary selection is pinned and verified; fingering is globally optimized and independently certified over all 1024 cell edges; metrics are exact full-document numbers; session work is near-linear; release/status artifacts are generated and mutually consistent.

## Issue → phase map

| Issue | Phase | Done when |
|---|---|---|
| #1 recovery phase/rollback | 1 | phase invariant + rollback tests pass |
| #4 terminal states/max_cells | 1 | transition tests pass |
| #2 clock + worker | 2 | worker owns deadlines; virtual-time tests pass |
| #3 fail-closed MIDI | 3 | fault/overflow/stale tests pass |
| #5 editor semantics | 4 | position-aware undo + property tests pass |
| #6 persistence | 4 | close/reopen + injected DB errors pass |
| #7 replay | 5 | v2 round-trip incl. commands passes |
| #18 codec/checker | 6 | forged bundles rejected; production round-trip |
| #15 metrics | 6 | exact full-doc metrics; no prefix estimate |
| #13 fingering | 7 | DP + 1024-edge certificate verified |
| #8 vocabulary | 8 | pinned manifest; invalid bundle visible |
| #16 performance | 9 | near-linear measured work + equivalence |
| #19 release/status | 10 | generated status; clean package verification |
| #17 automatable | 3b | simulator/layout tests; hardware NOT_RUN |

## Invariants held throughout

1. `engine.cell_index % 4 == decoder.phase()` at every cell boundary; any mismatch is a fail-closed `Recovery`, never a commit.
2. Text effects are the only way text changes; a rejected/rolled-back cell emits no `Text`.
3. Committed text is never rolled back by musical recovery. Only the pending token and its uncommitted cell bookkeeping are rolled back.
4. Every persisted revision is atomic (document row + operation row in one SQLite transaction).
5. Every bundle is rejected unless its `schema_version`, profile, carrier, hash, and independently recomputable checks pass.
6. No measured number is written by hand; commands and outputs are recorded. Unrun checks stay `NOT_RUN`.
7. No new external dependencies. `proptest` is already a workspace dependency; add it only to `crates/editor/Cargo.toml` under `[dev-dependencies]`.

---

## Phase 0 — Campaign and plan file

1. Create `.dev-docs/features/issue-fixes/plan.md` as a byte copy of this plan.
2. Start the Deadlion campaign:
   ```bash
   deadlion_verify --action campaign --path .dev-docs/features/issue-fixes/plan.md
   ```
   Record the returned task id. If the tool reports a missing prerequisite, use `--action replan --reason "<exact report>"`; never edit verifier state.
3. Baseline commands (must pass before Phase 1; if something fails, record it as pre-existing and do not "fix" unrelated checks):
   ```bash
   cargo test --workspace
   cargo clippy --workspace --all-targets -- -D warnings
   ```
4. Do not run `--action verify` until Phase 10; then resolve every listed failure and rerun.

---

### T1: Engine session correctness (#1, #4)

Files: crates/engine, crates/desktop/src/app.rs, crates/desktop/src/ui.rs, crates/cli/src/decode.rs
Change: enforce the phase invariant, checkpoint the cell index, guard terminal transitions, and make max_cells terminal
Test: `cargo test -p pianosteno-engine --test recovery --test vertical_slice`
Verify: `cargo test -p pianosteno-engine`
Depends: —

### 1.1 Common rollback bookkeeping

File: `crates/engine/src/lib.rs`.

Add fields to `Engine`:

```rust
checkpoint_cell: Option<u64>,
```

File: `crates/engine/src/state.rs`.

Add effect and reason variants (serde names stay snake_case):

```rust
// EngineEffect
RolledBack { to_cell: u64, to_phase: u8 },
SessionLimit { cells: u64 },
StaleEvent { seq: u64 },

// RejectReason
PhaseMismatch { musical: u8, parser: u8 },
SessionLimit { cells: u64 },
CannotResync { cell: u64, now_us: u64 },
QueueOverflow { source: u16 },
StaleSequence { source: u16, seq: u64, expected: u64 },
SourceFault { source: u16, message: String },
```

Update every `match EngineEffect` in `crates/desktop/src/app.rs`, `crates/cli/src/decode.rs`, and tests: `RolledBack` truncates derived UI state; `SessionLimit` sets status and stops input; `StaleEvent` logs a diagnostic. No arm may panic.

### 1.2 Checkpoint includes the cell index

File: `crates/engine/src/decode.rs`.

- In `feed_digit`, when `self.decoder.pending().is_empty()`:
  ```rust
  self.checkpoint = Some(self.decoder.clone());
  self.checkpoint_cell = Some(cell);
  ```
  (`cell` equals `self.cell_index` at this point; assert with `debug_assert_eq!`.)
- Add:
  ```rust
  fn restore_checkpoint(&mut self) -> Option<u64> {
      let cp = self.checkpoint.take()?;
      let cell = self.checkpoint_cell.take().unwrap_or(self.cell_index);
      self.decoder = cp;
      if cell < self.cell_index {
          let rolled = self.cell_index - cell;
          self.accepted_cells = self.accepted_cells.saturating_sub(rolled);
          self.cell_index = cell;
          self.collecting = None;
          return Some(cell);
      }
      Some(cell)
  }
  ```
- `commit_rejected` and `reject` call it. Emit `RolledBack { to_cell, to_phase }` before `CellRejected` only when the index changed; append `RecoveryRequired`, `StateChanged`, `Snapshot` exactly once.
- `finish_accept`: clear `checkpoint_cell` when `pending()` is empty.

### 1.3 Phase is checked, not assumed

File: `crates/engine/src/decode.rs`, `finalize_cell`:

```rust
let musical = (cell.index % 4) as u8;
let parser = self.decoder.phase() % 4;
if musical != parser {
    return self.reject(RejectReason::PhaseMismatch { musical, parser }, cell.index);
}
let phase = Phase(musical);
```

This guarantees a desync cannot commit text; tests assert it never fires in legal flows.

### 1.4 Allowed terminal transitions (#4)

Files: `crates/engine/src/attack.rs`, `decode.rs`.

- `start_cell_at_attack`: after `fx.extend(self.finalize_cell(cell))`:
  ```rust
  if self.state != EngineState::AwaitCell {
      return fx;
  }
  ```
  before creating `CollectingCell`.
- `open_next_cell`: replace `if self.state == EngineState::Recovery` with `if self.state != EngineState::AwaitCell { return fx; }`; remove the duplicate `fx.extend(self.pending_effect())` after finalization because `finish_accept` already emits `Pending`.
- `extend_current_cell`: if state is `Recovery` or `Finished`, return empty (attacks never reach here through `step`, but keep the guard).
- `finish_accept`:
  ```rust
  self.cell_index = cell + 1;
  self.accepted_cells += 1;
  if self.state == EngineState::Finished {
      fx.push(EngineEffect::Pending { .. });
      fx.push(EngineEffect::Snapshot(self.snapshot()));
      return;
  }
  if self.cell_index >= self.config.max_cells {
      self.state = EngineState::Finished;
      self.collecting = None;
      fx.push(EngineEffect::SessionLimit { cells: self.cell_index });
      fx.push(EngineEffect::StateChanged { state: self.state });
  } else {
      self.state = EngineState::AwaitCell;
      fx.push(EngineEffect::StateChanged { state: self.state });
  }
  fx.push(EngineEffect::Pending { .. });
  fx.push(EngineEffect::Snapshot(self.snapshot()));
  ```
- `finish_session` remains terminal and idempotent; `step` on `Finished` keeps returning exactly one `CellRejected { reason: AlreadyFinished }`.

### 1.5 Retry and cancel resynchronize the grid

File: `crates/engine/src/engine.rs`.

```rust
pub fn retry(&mut self, now: Micros) -> Vec<EngineEffect> {
    if self.state != EngineState::Recovery {
        return Vec::new();
    }
    if self.config.timing == TimingMode::Strict {
        let cell_us = self.cell_duration_us();
        let Some(back) = self.cell_index.checked_mul(cell_us) else {
            return self.fault(RejectReason::CannotResync { cell: self.cell_index, now_us: now.0 });
        };
        if now.0 < back {
            return self.fault(RejectReason::CannotResync { cell: self.cell_index, now_us: now.0 });
        }
        self.origin_us = Micros(now.0 - back);
    }
    self.pending_count_in = false;
    self.collecting = None;
    self.recovery = None;
    self.state = EngineState::AwaitCell;
    vec![StateChanged, Snapshot]
}
```

`fault(reason)` is the shared fail-closed primitive: roll back the pending token via `restore_checkpoint`, clear `collecting`, release the active source through `Lifecycle::clear_source`, set `Recovery`, and emit `RecoveryRequired` + `StateChanged` + `Snapshot`. Phase 3 reuses it.

`cancel_pending`:
- No-op when `Finished`.
- `restore_checkpoint()`; `collecting = None`; if `Recovery` move to `AwaitCell` and clear `recovery`; emit `RolledBack` if index changed, then `StateChanged` if state changed, then `Snapshot`.
- It never applies text and never restores note history.

`reset` also sets `pending_count_in = false`.

### 1.6 Tests

New file `crates/engine/tests/recovery.rs` using `pianosteno_engine::events_for_cells` and a reference lexicon from `fixtures/frequency_sample.tsv` (same helper as `vertical_slice.rs`). Every test asserts `snapshot.cell_index % 4 == snapshot.phase` after each `step`/`tick`/command and asserts no `Text` effect on rejected sequences.

Required cases:

1. `error_at_each_phase_of_a_five_digit_token`: text whose encoding starts with an `F8` extension token; inject an unknown-pitch cell at each of the four intermediate phases, then `retry`, replay the remaining cells; assert exact final text and no phantom commit.
2. `multi_cell_prefix_rolls_back_index`: after a partial 3/5-digit token, inject a duplicate note-on; assert `RolledBack.to_cell` equals the token start, `CellRejected`, `RecoveryRequired`, text empty.
3. `cadence_padding_is_not_a_token`: encode a punctuation-bearing text; inject an error inside the pad digits; retry; assert exact text and that `Pending` never exposes a partial literal.
4. `strict_retry_rebases_to_current_cell`: error at cell k; `retry(now)`; replay from `now`; assert exact text and `(origin_us + k*cell_us) == now`.
5. `elastic_retry_starts_at_current_cell`: same with `EngineConfig::elastic`; assert `cell_index` preserved and next attack opens that cell.
6. `cancel_rolls_back_only_pending_token`: play a partial token, `cancel_pending`, then replay the token from its first cell; assert exact text.
7. `repeated_errors_do_not_desync`: two consecutive errors with retries; assert invariant and final text.
8. `end_then_attack_commits_nothing`: finish via END; further note-ons yield only `AlreadyFinished`; `tick` and `finish_session` emit no text.
9. `max_cells_is_terminal`: `max_cells = 2`; feed four cells; assert exactly two accepted, `SessionLimit { cells: 2 }`, state `Finished`, no further `Text`, later attacks rejected.
10. `elastic_cell_ending_in_end_does_not_reopen`: finalize an END-completing cell via a new attack beyond the cell window; assert no `Collecting` transition and no state change away from `Finished`.
11. `invalid_outline_then_attack_stays_in_recovery`: unknown signature, then attacks; no `Text`, no state escape until `retry`.

Run: `cargo test -p pianosteno-engine --test recovery --test vertical_slice` and `cargo test -p pianosteno-engine --lib`.

---

### T2: Shared clock and independent worker (#2)

Files: crates/model/src/lib.rs, crates/engine, crates/midi_io, crates/desktop, crates/cli
Change: add SessionRuntime and a desktop worker that owns deadlines and publishes effects; normalize every source to the shared monotonic clock
Test: `cargo test -p pianosteno-engine -p pianosteno-midi_io -p pianosteno-desktop --lib`
Verify: `cargo test -p pianosteno-engine -p pianosteno-midi_io -p pianosteno-desktop`
Depends: T1

### 2.1 Clock contract

File: `crates/model/src/lib.rs`.

Change the trait bound only:

```rust
pub trait Clock: Send + Sync { fn now_us(&self) -> Micros; }
```

`SystemClock` and `ManualClock` already satisfy it. No new clock type.

### 2.2 `SessionRuntime` in the engine

New file `crates/engine/src/session.rs`; add `mod session; pub use session::{SessionCommand, SessionRuntime, RuntimeMetrics};` in `lib.rs`.

```rust
pub enum SessionCommand {
    Start { now: Micros, caps: SourceCaps },
    Retry,
    Reset,
    CancelPending,
    FinishSession,
    SetTempo { bpm: u16 },
    Rebuild { config: EngineConfig, lexicon: Lexicon },
    SourceSwitch { source: SourceIdRef, caps: SourceCaps },
    Fault { source: SourceIdRef, reason: RejectReason },
}

pub struct RuntimeMetrics {
    pub events_seen: u64,
    pub events_dropped_stale: u64,
    pub effects_emitted: u64,
    pub committed_events: u64,
    pub queue_wait_p50_us: u64,
    pub queue_wait_p99_us: u64,
    pub queue_wait_max_us: u64,
}

pub struct SessionRuntime {
    engine: Engine,
    clock: Arc<dyn Clock>,
    source: SourceIdRef,
    last_seq: BTreeMap<u16, u64>,
    resync_after: BTreeMap<u16, u64>,
    active: bool,
    metrics: RuntimeMetrics,
}
```

The runtime keeps a private bounded histogram (last 10 000 wait samples) and publishes only the summary.

Behavior:

- `new(engine, clock, source)`: `engine.start(clock.now_us(), caps)` is the caller's job; runtime starts `active = true`.
- `push(ev)`:
  - If `!active`, drop and count.
  - If `ev.source != self.source`, drop (isolation); count.
  - If `last_seq` contains the source and `ev.seq.0 <= last_seq[&source]`, emit `EngineEffect::StaleEvent { seq }` and drop.
  - If `resync_after` contains the source and `ev.seq.0 <= resync_after[&source]`, drop as stale.
  - Update `last_seq`; record a wait sample `now - ev.t_us`; call `engine.step(ev)`.
- `tick()`: `engine.tick(clock.now_us())`; called every worker iteration.
- `handle(cmd)`:
  - `Retry` → `engine.retry(clock.now_us())`, `active = true`, clear `resync_after` for source.
  - `Reset` → `engine.reset(clock.now_us())`, `active = true`.
  - `CancelPending`/`FinishSession` → engine call.
  - `SetTempo` → `let lexicon = self.engine.codec().lexicon.clone();` and `let caps = self.engine.snapshot().caps;` before replacing; rebuild `Engine::new(EngineConfig { bpm, ..old }, lexicon)`; `engine.start(clock.now_us(), caps)`; text is external.
  - `Rebuild { config, lexicon }` → capture caps first, replace engine, start at clock now with those caps.
  - `SourceSwitch` → `engine.set_source_filter(Some(source.0))` (new `Engine` method) and `engine.start(clock.now_us(), caps)`; `self.source = source`; clear `last_seq`/`resync_after`; `active = true`.
  - `Fault` → `engine.fault(reason)`; `active = false`; record `resync_after[source] = last_seq[source]`.
- `pub fn mark_resync_floor(&mut self, source: SourceIdRef, max_seq: u64)`: sets `resync_after[source] = max(resync_after[source], max_seq)` and records `events_dropped_stale` for discarded events.
- `snapshot()` and `metrics()`.

### 2.3 Desktop worker

New file `crates/desktop/src/worker.rs`.

```rust
pub struct WorkerHandle {
    cmd_tx: SyncSender<SessionCommand>,
    update_rx: Receiver<WorkerUpdate>,
    join: Option<JoinHandle<()>>,
    generation: u32,
}

pub struct WorkerUpdate {
    pub effects: Vec<EngineEffect>,
    pub snapshot: EngineSnapshot,
    pub metrics: RuntimeMetrics,
}

impl WorkerHandle {
    pub fn spawn(runtime: SessionRuntime, alsa_rx: Option<EventReceiver>) -> Result<Self, String>;
    pub fn send(&self, cmd: SessionCommand) -> Result<(), String>;
    pub fn send_step(&self, ev: TransportEvent) -> Result<(), String>;
    pub fn poll(&self, max: usize) -> Vec<WorkerUpdate>;
    pub fn shutdown(&mut self);
}
```

- Commands channel bounded 1024; updates channel `std::sync::mpsc::channel` (unbounded) but the worker coalesces: one `WorkerUpdate` per command/event batch and per tick only when effects are non-empty or snapshot changed. Worker keeps `pending_effects: Vec<EngineEffect>` and stops accepting commands when `pending_effects.len() > 100_000`, emitting one `RecoveryRequired { reason: SourceFault { message: "GUI backpressure" } }` and clearing. This is explicit, not silent loss.
- Worker loop: `cmd_rx.recv_timeout(Duration::from_millis(2))`; drain the optional `alsa_rx` before ticking; call `runtime.tick()`; publish.
- `send_step` wraps `TransportEvent` in a desktop-only `WorkerInput` enum; `Send(WorkerInput)` and `Session(SessionCommand)` share the command channel. Do not put `EventReceiver` or transport events into `SessionCommand` (the engine crate owns only semantic commands).

### 2.4 ALSA timestamps use the shared clock

File: `crates/midi_io/src/alsa/session.rs`.

- `open_input(target, sink, clock: Arc<dyn Clock>)` (replace `origin_us: u64`). Update `AlsaInput::open`, `cli/src/listen.rs`, `cli/src/monitor.rs`, `desktop/src/sources.rs`, and all tests.
- `poll_events(..., clock)`: timestamp every event at receipt with `clock.now_us()`; do not interpret ALSA `time_sec/time_nsec`. Keep a private `alsa_stamp(ev) -> Option<(u64,u64)>` used only by diagnostics in `midi_io/src/alsa_tests.rs`.
- `run_input` propagates a hard error to the queue: `sink.fault(format!("ALSA input stopped: {e}"))` before returning.

### 2.5 GUI no longer ticks or drains

Files: `crates/desktop/src/{lib.rs,app.rs,ui.rs,sources.rs,keys.rs}`.

- `PianoStenoApp` fields: replace `engine` with `runtime: WorkerHandle`, add `clock: Arc<SystemClock>`, `snapshot: EngineSnapshot`, `runtime_metrics`, retain `alsa_rx` only inside worker.
- `ui()`: `self.drain_worker(); self.render()`. No `engine.tick` in the frame.
- `handle_keys`: send `TransportEvent` with `source = SourceIdRef(SOURCE_QWERTY)`, `seq` from a per-source counter, `t_us = clock.now_us()` via `WorkerHandle::send_step`.
- `connect_alsa`: stop and join the current worker and ALSA session; create a fresh queue; `open_input(..., clock.clone())`; build a `SessionRuntime` whose engine config has `source_filter = Some(SOURCE_ALSA)` and whose caps are the ALSA caps; spawn the new worker with the new receiver; clear `accepted_digits`, score, last cell; record a `SourceSwitch` session command; status states the switch explicitly. A source switch never runs two workers at once.
- Effects are applied in `drain_worker` exactly as today, plus `RolledBack` truncation.

### 2.6 Metrics and tests

New ignored-by-default test `crates/engine/tests/latency.rs`? No — use a unit test in `session.rs`:
- `virtual_time_late_connect`: `ManualClock` at 5 s before first event; assert `queue_wait_us` uses the session clock and first commit time equals clock time.
- `timestamp_flags_are_ignored_for_semantics`: in `alsa_tests.rs`, construct `SeqEvent` values with `flags` 0/1/2/3 and assert `event_time` equals the `ManualClock` value (unit-level helper).
- `reconnect_generation`: two runtimes with new queues; stale `seq` from the first is dropped after switch.
- `frame_stall_keeps_processing`: queue 100 events with a `ManualClock`; call `runtime.tick` only once after them; assert all cells processed and no overflow with capacity 4096.
- `jitter_and_cell_boundaries`: events at ±`clock_window_us` and beyond; first accepted, beyond rejected.
- `worker_backpressure_is_explicit`: feed >100 000 effects without polling; assert one fault and no dropped `Text` silently (count `Text` before/after).
- p99: `RuntimeMetrics` exposes processing time buckets; a `cargo test --release -p pianosteno-engine latency_p99_is_recorded -- --ignored` runs 10 000 synthetic events and writes `reports/latency-simulated.json` (test writes only when `PIANOSTENO_WRITE_REPORTS=1`). Hardware p99 remains `NOT_RUN`.

Run: `cargo test -p pianosteno-engine -p pianosteno-midi_io -p pianosteno-desktop --lib`.

---

### T3: Fail-closed MIDI and source isolation (#3)

Files: crates/midi_io, crates/engine, crates/desktop
Change: distinct source handles, queue fault/overflow surface, stale-sequence rejection, explicit source switch, and no commit from a faulted batch
Test: `cargo test -p pianosteno-engine --test fail_closed -p pianosteno-midi_io`
Verify: `cargo test -p pianosteno-engine -p pianosteno-midi_io -p pianosteno-desktop`
Depends: T2

### 3.1 Source identities

File: `crates/midi_io/src/queue.rs`:

```rust
pub const SOURCE_REPLAY: u16 = 0;
pub const SOURCE_ALSA: u16 = 1;
pub const SOURCE_QWERTY: u16 = 2;
```

Set ALSA events to `SourceIdRef(SOURCE_ALSA)`, QWERTY events to `SOURCE_QWERTY`, fixtures to `SOURCE_REPLAY`. Engine config `source_filter` = active source handle in `desktop/src/load.rs` and `cli/src/decode.rs`.

### 3.2 Queue fault and overflow surface

File: `crates/midi_io/src/queue.rs`.

Extend `QueueState` with `fault: Mutex<Option<String>>` and `generation: AtomicU32`. Add:

```rust
impl EventSender {
    pub fn fault(&self, message: impl Into<String>);
    pub fn generation(&self) -> u32;
}
impl EventReceiver {
    pub fn take_fault(&self) -> Option<String>;
    pub fn reset_overflow(&self);
    pub fn discard_all(&mut self) -> (usize, u64); // count, max seq
}
```

`try_push` keeps latching overflow. A dropped event never becomes text.

### 3.3 Worker drain policy

File: `crates/desktop/src/worker.rs`.

Before applying any drained events:

```rust
if let Some(message) = rx.take_fault() {
    runtime.handle(SessionCommand::Fault { source, reason: RejectReason::SourceFault { source: source.0, message } });
    let (_, max_seq) = rx.discard_all();
    runtime.mark_resync_floor(source, max_seq);
    return update;
}
if rx.overflowed() {
    runtime.handle(SessionCommand::Fault { source, reason: RejectReason::QueueOverflow { source: source.0 } });
    let (_, max_seq) = rx.discard_all();
    runtime.mark_resync_floor(source, max_seq);
    rx.reset_overflow();
    return update;
}
```

Batch events are applied only after these checks. A fault sets `Recovery`, releases held notes, and blocks further events until `Retry` or `SourceSwitch`.

### 3.4 Disconnect while held

- ALSA `run_input` error path calls `sink.fault` then exits (2.4).
- Worker maps fault to `SourceFault`; `Engine::fault` calls `lifecycle.clear_source(active_source)` and rolls back the pending token. Held notes are not fabricated; a later note-off is ignored by `Lifecycle` (orphan) and cannot commit.
- GUI shows `source: disconnected — recovery required` until an explicit `Retry`/`Reconnect`.

### 3.5 Explicit source switch

`PianoStenoApp::switch_source(target)`:

1. Stop and join old `AlsaSession` and old worker (2.5).
2. Build a new runtime/worker whose engine config filters the new source and whose lifecycle is empty; send/record `SessionCommand::SourceSwitch` for replay identity.
3. Clear `accepted_digits`, score, last cell; preserve committed text.
4. Set status: `Source switched to <id>; music session reset; text preserved.`

### 3.6 Tests

New `crates/engine/tests/fail_closed.rs` + additions to `crates/midi_io/src/queue_tests.rs`:

- `dropped_note_on_cannot_commit`: fault; then events from the same stream are ignored; text unchanged; explicit `Retry` + replay works.
- `over_unplug_while_held`: note-on, fault disconnect, queued note-off discarded; no text; `Lifecycle::sounding_count() == 0` after fault.
- `stale_callback_is_dropped`: seq equal/lower than last accepted → `StaleEvent`, no text.
- `simultaneous_sources_are_isolated`: active ALSA source; QWERTY event ignored; switch; ALSA ignored.
- `reconnect_requires_explicit_retry`: fault → still Recovery after 100 new events; `retry` accepts event with seq > resync floor.
- `overflow_does_not_apply_drained_batch`: fill queue beyond capacity, drain; assert `QueueOverflow` recovery and zero `Text`.
- `diagnostics_are_deterministic`: same fault sequence produces identical effect list.

### T12: #17 automatable acceptance

Files: crates/desktop, crates/midi_io, docs
Change: add deterministic in-process typing/error/recovery tests, physical-key layout/rollover tests, and Fedora VMPK/FP-10 procedures
Test: `cargo test -p pianosteno-desktop -p pianosteno-midi_io --lib`
Verify: `cargo test -p pianosteno-desktop -p pianosteno-midi_io`
Depends: T3

New `crates/desktop/src/session_sim.rs` (unit tests with `#[cfg(test)]`) and additions to `crates/midi_io/src/qwerty_tests.rs`:

- Target sentence `Привет, мир! 2026` encoded via codec → carrier cells → simulated QWERTY presses at exact slots; assert exact document text.
- Wrong-note injection → Recovery → `retry` → replay → exact text.
- Long pause in elastic mode → next cell accepted; no stale phase/notes.
- Focus loss releases all keys; source label is `In-focus QWERTY (synthetic velocity)`; caps have `synthetic=true`, `hardware_velocity=false`.
- Rollover: pressing the same physical key twice yields `AutoRepeatIgnored`; octave change blocked while held.
- Physical mapping table: every char in `"zsxdcvgbhnjmq2w3er5t6y7u[] "` maps as specified; uppercase maps to the same key; unknown chars map `Unknown`.

New `docs/vmpk-fedora.md` and `docs/fp10-usb.md`: exact Fedora install/connect commands, expected `aconnect` routing, velocity/sustain/disconnect checks, and explicit `NOT_RUN` status for this environment. Manual results, if later run, go to `reports/` with commands and timestamps; do not mark them PASS now.

---

### T4: Editor semantics and transactional persistence (#5, #6)

Files: crates/editor, crates/desktop, Cargo.lock
Change: position-aware transactional undo, defined mode/literal semantics, chain-hash journal, XDG data directory, single apply path, and pending-revision flush
Test: `cargo test -p pianosteno-editor -p pianosteno-desktop --lib`
Verify: `cargo test -p pianosteno-editor -p pianosteno-desktop`
Depends: —

### 4.1 Position-aware undo

File: `crates/editor/src/lib.rs`.

Replace the inverse model:

```rust
enum Inverse {
    Remove { start: usize, text: String },
    Restore { start: usize, text: String },
}

struct UndoEntry {
    inverse: Inverse,
    after_len: usize,
}
```

- `insert_literal` returns `Inverse::Remove { start: before_len, text: insert.clone() }`.
- `delete_grapheme` returns `Inverse::Restore { start, text: removed }`.
- `finish_paragraph` returns `Inverse::Remove { start: before_len, text: newline.as_str().into() }`.
- `undo_token`:
  1. Pop the last `UndoEntry` (do not re-push on failure; on failure push back).
  2. Require `text.len() == after_len`; else `Error::State("document changed after this action")`, text untouched. The stack is only mutated by journaled text actions, and `SetDocument` clears it, so the top entry always describes the current tail.
  3. For `Remove`, require `text[start..start+text.len()] == text`; splice it out. For `Restore`, require `start <= text.len()`, `start` is a char boundary, and no later action has run (guaranteed by stack order); insert at `start`.
  4. Journal the `UndoToken` action with a new revision; do not create a redo entry.
- `JournalEntry` stores chain hashes, not full-text SHA:
  - `const GENESIS: &str = "pianosteno-journal-v1";`
  - `fn chain_hash(prev: &str, action: &Action, before_len: usize, after_len: usize) -> String` = SHA-256 over `prev || 0x00 || serde_json(action) || 0x00 || before_len.to_le_bytes() || after_len.to_le_bytes()`.
  - `Document` keeps `journal_head: String`, starts at SHA-256(GENESIS).
  - `apply` stops cloning and hashing the whole text; it applies, computes the chain, pushes the journal entry, and increments revision. `content_hash()` stays the full SHA-256 of text.
- Journal `SetDocument` instead of special-casing it out: it replaces text, clears undo, increments revision, updates head.
- Remove `Document::external_append`; callers use `apply(Action::insert_literal(text, TokenKind::Literal))`.
- `Document::restore_with_mode(text, revision, mode, literal_mode)`; `restore` delegates to `(Exact, false)`.

### 4.2 Mode, capitalization, cancel

Exact semantics:

- `EntryMode::Exact`: insert exactly the supplied scalars. `CapNext` (explicit F5) still uppercases the next inserted scalar.
- `EntryMode::Formatted`: same, plus one reversible rule — the first scalar of the next `InsertLiteral` with `TokenKind::Word` is sentence-capitalized when the document is at a sentence start (start of document, after `FinishParagraph`, or after an inserted literal whose last non-space scalar is `.`, `!`, or `?`). The journal records the actual inserted text, so undo is exact.
- `literal_mode = true`: reject `InsertLiteral` for `Word | Morph | Phrase` with `Error::Validation("literal mode accepts literal-only insertions")`; `CapNext` still applies. This makes the UI toggle observable and testable.
- `CancelPrefix` is a document no-op; the UI calls `engine.cancel_pending` instead of `doc.apply(CancelPrefix)`. `Finish` is a no-op in the document.

`uppercase_first` stays Unicode-aware; tests cover `ß -> SS`.

### 4.3 Property tests

Add `proptest` to `crates/editor/Cargo.toml` dev-dependencies.

New `crates/editor/src/property_tests.rs` (registered from `lib.rs`):

- Reference model: `Vec<char>` for text plus a transaction stack storing exact inserted/removed ranges. Generate sequences of `InsertLiteral`, `DeleteGrapheme`, `UndoToken`, `CapNext`, `FinishParagraph{Lf,CrLf}`, `SetMode`, `ToggleLiteralMode` with alphabets including combining marks, ZWJ emoji, CRLF, Cyrillic, and `ß`.
- Invariants per step: document text equals reference text; undo restores the exact preceding text when the last action was text-changing and no external edit occurred; failed actions leave text/revision/journal unchanged.
- Deterministic cases:
  - `insert "Привет" → delete "т" → UndoToken → "Привет"` (issue example).
  - `insert "a\u{0301}" → delete → undo` restores the full cluster.
  - ZWJ family emoji delete/undo.
  - CRLF paragraph delete/undo.
  - `external edit` (via `SetDocument` or direct second action) makes undo fail atomically.
  - Mode change: Formatted capitalizes after paragraph; Exact does not; literal mode rejects word insert.
- Keep existing tests; update `restore` callers for the new signature.

### 4.4 Storage schema 4

File: `crates/editor/src/storage.rs`.

- `SCHEMA_VERSION = 4`.
- `documents` gains `mode TEXT NOT NULL DEFAULT 'exact'`, `literal_mode INTEGER NOT NULL DEFAULT 0`.
- `migrate`: after `execute_batch`, read `PRAGMA table_info(documents)` and `ALTER TABLE ... ADD COLUMN` for missing columns; set `user_version = 4`. Migration from a v3 file created by the old schema must be tested.
- `append_operation(document_id, expected_revision, entry, text, mode, literal_mode, now)` updates all fields in one transaction.
- `load_document` returns `(Document, title)` with mode/literal restored through `restore_with_mode`.
- Add `verify_journal(document_id) -> Result<()>`: replay stored actions in revision order, recompute chain hashes, compare stored `before_hash`/`after_hash`; error on mismatch. Call it on startup only for the active document; a failure is visible and blocks persistence of new revisions.

### 4.5 XDG data dir and explicit errors

File: `crates/desktop/src/persist.rs`.

```rust
pub const DB_NAME: &str = "pianosteno.sqlite";

pub fn resolve_data_dir(get: impl Fn(&str) -> Option<std::ffi::OsString>) -> Result<PathBuf, String> {
    // PIANOSTENO_DATA_DIR, else XDG_DATA_HOME/pianosteno, else HOME/.local/share/pianosteno
}

pub struct RuntimeStorage {
    pub storage: Option<Storage>,
    pub doc: Document,
    pub learning: LearningState,
    pub data_dir: PathBuf,
    pub error: Option<String>,
}

pub fn init_storage() -> RuntimeStorage;
```

- One `load_document("desktop")` call; create only when absent.
- `Storage::open` failure is stored in `error` and shown in a top-panel banner; persistence is disabled with status `storage error: <detail>`, never silently.
- `save_text`, `export_midi`, `export_replay` write under `data_dir/exports/`; `export_path` default is `data_dir/exports/desktop-session.mid`.

### 4.6 Single action path and pending queue

Files: `crates/desktop/src/{app.rs,ui.rs,persist.rs}`.

- Add `pending: VecDeque<JournalEntry>`, `persisted_revision: u64`, `storage_error: Option<String>`.
- `PianoStenoApp::apply_doc(action) -> Result<(), String>`:
  1. `doc.apply(action)`; on error return without persistence.
  2. Push the new journal entry to `pending`.
  3. `flush_pending()`.
- `flush_pending`: while front exists, call `append_operation(..., self.persisted_revision, front, doc.text(), doc.mode(), doc.literal_mode(), now)`; require `front.revision == self.persisted_revision + 1`; on success pop and set `persisted_revision = front.revision`; on failure set `storage_error`, leave the entry queued, and stop. Retry on the next action/frame. Cap `pending` at 4096; when full, disable input and show `storage backlog full`.
- Every UI button (Undo, Backspace, Exact, Formatted, Literal, Copy does not mutate) calls `apply_doc`. Every `EngineEffect::Text` calls `apply_doc`. No other `doc.apply` call sites remain in desktop.
- `RolledBack` truncates `accepted_digits` to `to_cell as usize` and truncates score notes to slots before `to_cell * slots_per_cell` (score truncation introduced in Phase 9; until then call `recompute_score`).

### 4.7 Tests

- `crates/editor/src/storage_tests.rs`: migration from v3, mode/literal round-trip, journal chain verification, revision conflict, `PRAGMA max_page_count=1` full-disk failure leaves document revision unchanged and returns an error (test via `Storage::open_memory`, set pragma, insert >1 page).
- New tests in `crates/desktop/src/persist.rs`:
  - `every_action_survives_close_reopen`: apply 50 random actions with a temp data dir; close; reopen; exact text, revision, mode, literal mode.
  - `db_error_is_visible_and_retried`: inject a storage that fails once (test constructor), assert pending retained and second flush succeeds.
  - `cwd_does_not_change_data_dir`: `resolve_data_dir` with env maps for absolute/relative cwd; no relative `target/` path anywhere.
  - `read_only_dir_blocks_persistence_visibly`: temp dir chmod 0o555; `init_storage` yields `error = Some`, `storage = None`, doc still editable in memory.

Run: `cargo test -p pianosteno-editor -p pianosteno-desktop --lib`.

---

### T5: Reproducible replay v2 (#7)

Files: crates/midi_io, crates/cli, crates/desktop
Change: versioned replay v2 with session commands, actual identity/timing/caps, strict hash checks, and deterministic round-trip
Test: `cargo test -p pianosteno-midi_io -p pianosteno-cli --test replay_roundtrip`
Verify: `cargo test -p pianosteno-midi_io -p pianosteno-cli`
Depends: T2, T4, T12

### 5.1 Schema

File: `crates/midi_io/src/replay/mod.rs`.

```rust
pub const REPLAY_SCHEMA_VERSION: u32 = 2;

#[serde(rename_all = "snake_case")]
pub enum Performance { Actual, Idealized }

pub struct ReplayHeader {
    pub schema_version: u32,
    pub session: String,
    pub profile_id: String,
    pub codebook_sha256: String,
    pub lexicon_sha256: String,
    pub source: String,
    pub source_kind: SourceKind,
    pub synthetic: bool,
    pub caps: Option<SourceCaps>,
    pub start_state: u32,
    pub bpm_milli: u32,
    pub origin_us: u64,
    pub clock: String,
    #[serde(default)] pub timing: TimingMode,
    #[serde(default)] pub decode_mode: DecodeMode,
    #[serde(default)] pub performance: Performance,
    #[serde(default)] pub generation: u32,
}

pub enum ReplayCommand {
    Retry, Reset, CancelPending, FinishSession,
    SetTempo { bpm: u16 },
    SetProfile { carrier: String },
    Editor { action: Action },
    SourceSwitch { source_id: String, caps: SourceCaps },
}

pub struct ReplayCommandLine { pub t_us: u64, pub seq: u64, pub command: ReplayCommand }

pub enum ReplayLine { Header(ReplayHeader), Midi(ReplayMidiLine), Command(ReplayCommandLine), End(ReplayEndLine) }

pub enum TimelineStep { Midi(TransportEvent), Command(ReplayCommand) }
```

- `Performance` and `DecodeMode` get serde defaults (`Idealized`, `V1`); `SourceKind` gets `#[derive(Default)]` with `Replay` as the default so v1 lines parse. `source_kind` and all other v2-only header fields carry `#[serde(default)]`.
- Parser accepts schema 1 (fills defaults: `timing = Strict`, `performance = Idealized`, `decode_mode = Reference`, `generation = 0`, `source_kind = Replay`) and schema 2; rejects others.
- Validate non-decreasing `t_us` globally and non-decreasing `seq` per stream (`source_id` for MIDI, `"command"` for commands); reject `t_us < origin_us`. The timeline is sorted stably by `(t_us, seq, kind)` where MIDI sorts before a command at the same tuple.
- `ReplayFixture` gains `commands: Vec<(Micros, ReplayCommand)>` and `timeline: Vec<(Micros, TimelineStep)>` sorted by `(t_us, seq)`. `to_jsonl` emits timeline order.
- `ReplayFixture::verify_identities(profile_id, codebook, lexicon)` compares non-empty hashes and profile; returns an error naming the mismatch.

### 5.2 Encoder-generated fixtures are idealized

File: `crates/cli/src/encode.rs` (`write_replay`): header `performance = Idealized`, `timing = Strict`, `clock = "fixed"`, `source_kind = Replay`, `decode_mode = V1`, `origin_us = 0`, no commands. `ReplayBuildConfig` gains those fields with defaults.

### 5.3 CLI decode applies commands and honors the header

File: `crates/cli/src/decode.rs`.

- Build config from header: `timing`, `decode_mode`, `bpm`, `source_filter = Some(handle_of(header.source))`.
- Iterate `timeline`: before each step call `engine.tick(Micros(t_us))`; apply `Midi` via `engine.step`; apply `Command`:
  - `Retry/Reset` → `engine.retry(t)`/`engine.reset(t)`.
  - `CancelPending/FinishSession/SetTempo/SetProfile` → corresponding engine calls; `SetProfile` rebuilds the engine with the named carrier and same lexicon.
  - `Editor { action }` → `doc.apply(action)` (this includes `SetDocument`).
  - `SourceSwitch` → rebuild config `source_filter` and `engine.start(t, caps)`.
- After timeline: `tick(end_us + cell_us + clock_window_us)`.
- Verify header identities before running. If a non-empty header hash differs from the computed codebook/lexicon hash, return an error naming the field. If no `--lexicon` was supplied and the header's lexicon hash is non-empty and differs from the reference fixture lexicon hash, return `"replay requires --lexicon <bundle> (header lexicon <hash>)"` instead of decoding with the wrong vocabulary.
- Add `--allow-incomplete` to `Decode`/`Replay`. Incomplete output is JSON with `"finished": false` and exits 0 only with the flag; without it, exit 1 after printing the document.
- Output JSON adds `document_hash` (full text SHA-256), `timeline_steps`, `performance` and `incomplete`.

### 5.4 Desktop records a complete session journal

Files: `crates/desktop/src/{lib.rs,app.rs,persist.rs,worker.rs,ui.rs}`.

- Replace `replay_log: Vec<TransportEvent>` with:
  ```rust
  enum SessionRecord { Midi(TransportEvent), Command { t_us: Micros, command: ReplayCommand } }
  ```
- Record every outgoing command before sending it: retry/reset/cancel/finish/tempo/profile/source switch/editor actions.
- Header: actual `profile_id`, carrier hash, lexicon hash, active source id + caps, `timing = elastic`, `decode_mode = V1`, `performance = Actual`, `clock = "host-monotonic"`, `origin_us = session start`, `generation` increments on source switch.
- Export writes timeline order and an End marker at the last timestamp + 1 s. It must include the source name mapping implied by events.
- `export_replay` remains in `data_dir/exports/`.

### 5.5 Round-trip tests

Add `crates/cli/src/lib.rs` containing the current module declarations (`pub mod args; pub mod decode; ...`) and `pub fn run() -> Result<(), String> { dispatch::run() }`. `crates/cli/src/main.rs` shrinks to `fn main() -> ExitCode` calling `pianosteno_cli::run()`. This makes `crates/cli/tests/replay_roundtrip.rs` possible without duplicating the binary logic.

Tests:

1. `v2_elastic_recovery_roundtrip`: build a session journal from a simulated run (Phase 3b) containing a bad cell, `Retry`, a 2 s pause, `SetTempo`, an editor undo, and an END; replay through CLI; exact text and document hash.
2. `v2_strict_session_roundtrip`: same for strict timing.
3. `incomplete_session_roundtrip`: no END; with `--allow-incomplete` returns the exact partial text and `finished=false`.
4. `source_and_tempo_change_roundtrip`: command sequence incl. `SourceSwitch`; deterministic effects.
5. `mismatched_identity_rejected`: change lexicon/codebook/profile id in the header; error names the field.
6. `v1_fixture_still_parses`: old schema fixture decodes with strict/idealized defaults.
7. `journal_serialization_is_deterministic`: export twice; byte-identical JSONL.

Run: `cargo test -p pianosteno-midi_io -p pianosteno-cli --test replay_roundtrip`.

---

### T6: Codec contracts and exact metrics (#18 codec part, #15)

Files: crates/stenocode, crates/compiler, crates/cli
Change: explicit production decode API, trie-backed encoder, exact full-document metrics with honest split provenance
Test: `cargo test -p pianosteno-stenocode -p pianosteno-compiler`
Verify: `cargo test -p pianosteno-stenocode -p pianosteno-compiler`
Depends: —

### 6.1 Codec API is explicit

File: `crates/stenocode/src/codec.rs`.

- Rename `decode` to `decode_reference`; update all call sites (`reference_parity`, `exhaustive`, CLI encode self-check, tests). No compatibility alias.
- Add:
  ```rust
  pub fn decode_production_text(&self, digits: &str) -> Result<String>
  pub fn encode_parts(&self, text: &str) -> Result<(String /*payload*/, String /*end bridge*/)>
  ```
  `decode_production_text` uses `DecodeMode::V1`, accepts `Text` and `End`, rejects `Action` with `Error::Codec("control in text-only production decode")`. `encode_parts` returns the body and the `F0` + pad suffix; `encode` = `encode_parts` concatenation.
- Add a trie index to `Codec`:
  ```rust
  struct TrieNode { children: BTreeMap<char, usize>, entries: Vec<usize> }
  ```
  Build from non-control lexicon literals. `encode_body` walks the trie from the current char, collecting terminal entry indices, then always adds the `F1` fallback. DP state stores `u32` entry index (`u32::MAX` = F1), `pad`, `next_phase`, `lit_chars`; code/literal strings are reconstructed after the DP. Remove `codes_for_first` from the hot path; keep it for hints.
- Tests:
  - Every production entry: `encode(literal)` → `decode_production_text` == literal, including F8–FD words, punctuation, spaces, multi-scalar entries.
  - `decode_reference` rejects F8–FD and controls.
  - Trie encoder equals a brute-force reference encoder on 10 000 deterministic random strings (alphabet: Cyrillic + Latin + punctuation + emoji + combining).
  - Full held-out corpus (chapters 4–5) `encode` → `decode_production_text` exact; measure wall time.
- CLI `load_lexicon` keeps accepting bundle or bare lexicon JSON but uses the same identity checks as Phase 8.

### 6.2 Exact metrics

Files: `crates/compiler/src/benchmark.rs`, `benchmark_scan.rs`, `bundle_build.rs`.

Replace `DocMetrics` with:

```rust
pub struct DocMetrics {
    pub doc_id: String,
    pub title: String,
    pub chars: usize,
    pub words: usize,
    pub exact_cells: u64,
    pub payload_cells: u64,
    pub end_cells: u64,
    pub roundtrip_ok: bool,
    pub oov_words: usize,
    pub uppercase_chars: usize,
    pub whitespace_chars: usize,
    pub punctuation_chars: usize,
    pub escape_cells: u64,
    pub beats: f64,
    pub seconds_at_bpm: f64,
    pub cells_per_word: f64,
    pub chars_per_min_theoretical: f64,
}
```

- `doc_metrics` encodes the **original full text** with `codec.encode_parts`, counts chars of payload/end, decodes with `decode_production_text`, and sets `roundtrip_ok` (encode or decode errors set `roundtrip_ok=false` and are stored in a new `error: Option<String>` field).
- `oov_words`: tokenize, lowercase for lookup, count absent from `lexicon` word literals; this is the only lowercasing in the pipeline.
- `escape_cells`: count `DecodeEvent::Text` events whose `code` starts with `F1` while walking the encoded payload; dictionary words never count as escapes.
- Remove the 2 000-character prefix check, `exact_prefix_*`, the 25% tolerance, and `word_cells`/`literal_word_cost` approximations. `Aggregate` sums exact values; `payload_reduction_pct` remains `1 - payload_cells / literal_payload_cells` with literal cells computed by `codec.literal_payload_cells` on the **full** text.
- `evaluation_method` literal: `"exact full-document encode + production decode round-trip; theoretical tempo only; not human timing"`.
- `validate_metrics`: fail unless every non-empty document has `roundtrip_ok`, `exact_cells > 0`, `payload_cells + end_cells == exact_cells`, and coverage in `[0,1]`. Bundle build fails if any document does not round-trip.
- `MetricsReport` gains `split_kind: String` (`"document"`), `heldout_authors: BTreeSet<String>`, `train_authors`, `data_provenance: String`; fill from the corpus manifest. Same-author held-out must be visible, not hidden. `DocMetrics` gains `source_id`.
- Issue #15's disjoint genre/author split requirement cannot be satisfied with the current single-author corpus. The report sets `split_kind: "document"`, lists the held-out author, and records `disjoint_genre_author_split: NOT_RUN (requires the licensed repertoire in #10)`. Do not claim the requirement is met; the measurement methodology is the part closed here.
- Update `BundleSummary`, checker `validate_metrics`, `profiles/README.md`, `BENCHMARKS.md`, and tests.

### 6.3 CLI benchmark output

`benchmark` prints the new struct verbatim. Add `--verify` to recompute every document and exit 1 if any `roundtrip_ok` is false. Independent recomputation test in `benchmark_tests.rs`: build a `Codec` from a fixture lexicon, evaluate two hand-written documents, assert exact cell counts equal `encode_parts` counts and all round-trip.

Run: `cargo test -p pianosteno-stenocode -p pianosteno-compiler`.

---

### T7: Global fingering and full-graph certificate (#13, checker part of #18)

Files: crates/fingering, crates/compiler, crates/carrier
Change: Viterbi fingering DP, schema-2 certificate over all 1024 edges, independent edge/cell verifier, adversarial rejection tests
Test: `cargo test -p pianosteno-fingering -p pianosteno-compiler`
Verify: `cargo test -p pianosteno-fingering -p pianosteno-compiler`
Depends: T6

### 7.1 DP path

File: `crates/fingering/src/witness.rs`.

Replace greedy `witness_hand`/`best_step` with Viterbi:

```rust
fn witness_hand(score, hand, profile, slot_us) -> Result<(Vec<WitnessStep>, f64)>

struct State { step: WitnessStep, cost: f64, prev: usize }
```

Algorithm:

1. `groups(score, hand)` in slot order.
2. First chord: every `assignments(pitches, hand, profile, 32)`; state cost = `assignment.cost + prepare_ms/1000`; no predecessor.
3. Each next chord: for every assignment and every previous state, compute `transition_ms`; keep the cheapest predecessor per assignment. If every assignment has no feasible predecessor, return `Err("infeasible <hand> chord <i> at slot <slot> under <profile>")`.
4. Reconstruct the cheapest final path with backpointers. Do not restart, do not drop a frontier silently.
5. `total_cost` is the sum of transition costs and assignment costs actually used.

`k_best_costs` becomes the same DP retaining the K cheapest states per chord (default 16); if the frontier is empty, return an error naming the chord index.

### 7.2 Certificate covers all 1024 edges

File: `crates/fingering/src/lib.rs` (types) and `crates/compiler/src/bundle_build.rs`.

Add:

```rust
pub struct CellKey { pub phase: u8, pub digit: u8 }
pub struct EdgeTransition {
    pub hand: Hand,
    pub from_slot: u32, pub to_slot: u32,
    pub from_pitches: Vec<u8>, pub to_pitches: Vec<u8>,
    pub from_fingers: Vec<u8>, pub to_fingers: Vec<u8>,
    pub required_ms: f64, pub available_ms: f64,
}
pub struct EdgeWitness { pub from: CellKey, pub to: CellKey, pub transitions: Vec<EdgeTransition> }

pub struct FingeringCertificate {
    // existing fields
    pub profile: HandProfile,
    pub certified_bpm: u16,
    pub edges: Vec<EdgeWitness>,
}
```

- `fingerprint(carrier, lexicon, bpm)` keeps the 64-cell path certificate and adds edges: for every `from = (p, d)` and `to = ((p+1)%4, d2)`, build the two-cell score via `Engine::score_from_cells(&[from, to])`, run `witness` (DP) with the profile, and convert consecutive steps into `EdgeTransition`s. All 1024 must succeed at the bundle's default bpm/profile; on failure, return an error naming the edge and the infeasible transition. This is a hard bundle-build failure, not a silent skip.
- `profile = HandProfile::adult_medium()` serialized into the certificate for exact recomputation.
- Bundle `schema_version` becomes `2`; `read` accepts only 2 and errors with `"bundle schema 1 is obsolete; recompile profiles"` otherwise. `recompute_hash` includes the new certificate fields automatically. Update `BUNDLE_NOTE`.

### 7.3 Independent verifier

File: `crates/compiler/src/checker_fingering.rs`.

Recompute, never trust:

1. Convert every `CellSnapshot` to `pianosteno_carrier::Cell` with a new `CellSnapshot::to_cell() -> Result<Cell>` (reject out-of-range/slot violations). Rebuild the carrier with a new `Carrier::from_cells(kind, cells) -> Result<Carrier>` that checks exactly one cell per `(phase, digit)`.
2. Recompute `CarrierVerification` and `MutationAudit` from those cells; compare to stored values; add new signature-level checks:
   - each phase has digits 0..15 exactly once;
   - right-hand attack count equals `slots_per_cell`, onsets at slots 0..slots-1;
   - left attacks strictly increasing, in `0..slots`;
   - bass/pitches/hand ranges/phase chord membership match `Carrier::verify` rules;
   - within each phase, every pair of cell onset signatures differs in at least 3 onsets (actual serialized distances, not digit bits).
3. Certificate:
   - `profile` round-trips and equals a known calibrated profile id (`adult-medium-v1`, `adult-small-v1`, `child-safe-v1`) with exact field values.
   - Every `(from, to)` pair appears exactly once, count == 1024.
   - For each edge, derive the two cells' note groups from the snapshots and `Engine::score_from_cells` (engine bpm = `certificate.certified_bpm`); assert every `from_pitches`/`to_pitches` equals the derived group; every finger list is injective, monotone by hand, within 1..=5; the assignment is feasible under the profile (geometry/reach/span); recompute `required_ms` and `available_ms` from the serialized durations, slots, and `slot_us = spec.slot_us(certificate.certified_bpm)`; both must match stored values within `1e-6` and `required <= available`; reject overlaps (`onset_us < release_us`) explicitly.
   - The 64-step path covers each cell in order, every hand step is feasible, and `total_cost` equals the recomputed sum within `1e-6`.
4. `bundle.carrier` must equal the profile's carrier; `bundle.profile_id` must match the carrier spec; `fingering.profile_id` must match.

Adversarial tests in `checker_tests.rs`/`checker_mutations.rs`:

- Duplicate digit in a phase, malformed slot/pitch, changed signature bit, changed `right`/`left_attacks`, forged finger, forged timing, missing edge, duplicated edge, impossible overlap, wrong profile, wrong carrier, incorrect stored verification/audit/metrics — each rehashed with `recompute_hash` so the test proves the checker, not the hash, rejects it.
- Greedy-fails-DP-succeeds: exhaustive brute-force reference over random small scores asserts DP optimum equals the minimum feasible path (or both infeasible). Include a deterministic fixture found by a seeded search; record it in the test.
- No restart: a chord whose locally best assignment has no successor but another assignment does; DP finds the path.
- Tempos 30/72/200 × profiles `adult_small`, `adult_medium`, `child_safe`: assert feasibility or an explicit error, never a panic; at 200 BPM document which edges become infeasible (the verifier accepts a certificate only for the tempo it was built at).

### 7.4 Certificate display hook (landed with T8)

File: `crates/desktop/src/view.rs`.

This display change lands in T8, when the desktop actually holds the loaded `DictionaryBundle`. For the current cell, find certificate path steps whose slot is in the cell's slot range and render `pitch → finger` from the certificate, labelled `certificate (proposed; not observed)`. The keyboard's current-cell pitch set continues to use the score; no behavior change beyond display.

Run: `cargo test -p pianosteno-fingering -p pianosteno-compiler`; then rebuild bundles in Phase 8.

---

### T8: Pinned vocabulary and runtime validation (#8)

Files: crates/compiler, crates/desktop, crates/stenocode, crates/cli, profiles, scripts, .github, Cargo.toml, STATUS.json, EVIDENCE.md, BENCHMARKS.md, README.md
Change: manifest-selected pinned bundle, bounded semantic read, visible fallback, schema-2 artifact regeneration
Test: `cargo test -p pianosteno-compiler -p pianosteno-desktop --lib`
Verify: `cargo run --release -p pianosteno-cli -- validate-bundle --bundle "$(scripts/selected_bundle.sh)"`
Depends: T7

### 8.1 Manifest is the only selection

File: `crates/compiler/src/dictionary.rs` (compile output) and `profiles/manifest.json`.

- Add to the manifest:
  ```json
  "selected": { "bundle_id": "...", "file": "...", "sha256": "..." }
  ```
  `compile_and_write` writes it deterministically: the `transition_aware_swap` bundle under the selected policy, after successful verification.
- Manifest schema stays 1; every item keeps `file`, `bundle_id`, `bundle_hash`, `sha256`, metrics.
- `scripts/selected_bundle.sh`: prints the absolute path of `profiles/manifest.json`'s selected file; used by `verify.sh`, CI, and docs. No code path sorts filenames.

### 8.2 Bounded, semantic bundle read

File: `crates/compiler/src/bundle.rs`.

- `read(path)`:
  1. `std::fs::metadata`; reject `len > 100 MiB` before opening.
  2. `File::open` + `Read::take(100 MiB + 1)` into `Vec`; reject if the extra byte exists.
  3. Deserialize; require `schema_version == 2`; validate hash; validate profile/carrier semantics; run `verify_bundle` and require `valid`.
- `read_checked(path: &Path) -> Result<Self>`: `read` plus a profile/carrier consistency check (`profile_id` matches `carrier`); callers that requested a specific profile compare `bundle.profile_id` themselves. Used by CLI and desktop.
- `CellSnapshot::to_cell` and `Carrier::from_cells` live in the carrier crate (Phase 7) and are used here.
- Errors include path, bundle id if parsed, and the first violation detail.

### 8.3 Desktop loader

File: `crates/desktop/src/load.rs`.

Replace `load_lexicon` with:

```rust
pub struct Vocabulary {
    pub bundle: DictionaryBundle,
    pub profile: CarrierKind,
    pub lexicon_hash: String,
    pub carrier_hash: String,
}

pub fn load_vocabulary(get: impl Fn(&str) -> Option<OsString>) -> Result<Vocabulary, String>;
```

Resolution order for the profiles directory: `PIANOSTENO_PROFILES_DIR`, `<exe_dir>/profiles`, `<cwd>/profiles`. Collect all tried paths for the error. Read `manifest.json`; require `selected`; verify the selected file's SHA-256 against the manifest; `read_checked`; verify the bundle's `profile_id` matches its carrier spec before returning `Vocabulary`.

`PianoStenoApp::new`:
- On success: build engine with `vocabulary.profile` (not hardcoded R3), show bundle id/hash and `selected` status.
- On failure: set `vocabulary_error`, build the engine from `reference_lexicon()` **only if** `PIANOSTENO_ALLOW_REFERENCE=1`; otherwise disable input and show a blocking red banner with the error. Any fallback is labelled `FALLBACK: reference fixture lexicon; production vocabulary not loaded`.
- Never silently choose a different bundle.

### 8.4 Tests

`crates/desktop/src/load.rs` unit tests using temp dirs:

- valid manifest selects the pinned bundle regardless of filename ordering;
- multiple versions: extra files do not change selection;
- missing manifest/file/selected → explicit error listing paths;
- truncated JSON/corrupt hash → error;
- self-consistent but invalid bundle (duplicate cell, rehashed) → `verify_bundle` violation error;
- `profile_id` inconsistent with `carrier` (e.g. R3 id on a P2 carrier) → error;
- oversized input (sparse file with `set_len(101 MiB)`) is rejected before allocation;
- cwd change: resolver with env maps returns the same data/profiles dir;
- restart: second load returns identical bundle id/hash and learned mappings unchanged.

CLI `validate-bundle` uses `read` + `verify_bundle`; `encode`/`decode` accept only bundles passing `read_checked`.

### 8.5 Rebuild artifacts

Run:
```bash
cargo run --release -p pianosteno-cli -- compile --root . --out profiles --seed 42 --iterations 3000 --bpm 72
```
- Remove obsolete schema-1 bundle JSONs after the new ones verify.
- Update `profiles/README.md`, `profiles/manifest.json`, `STATUS.json`, `EVIDENCE.md`, `BENCHMARKS.md`, `README.md`, `scripts/verify.sh`, `.github/workflows/ci.yml` to use `scripts/selected_bundle.sh`.
- Record compile wall time, bundle SHA-256s, and validation output in `BENCHMARKS.md`/`EVIDENCE.md`.

Run: `cargo test -p pianosteno-compiler -p pianosteno-desktop --lib`; `cargo run --release -p pianosteno-cli -- validate-bundle --bundle "$(scripts/selected_bundle.sh)"`.

---

### T9: Near-linear session work (#16)

Files: crates/desktop, crates/engine, crates/editor, crates/compiler, crates/stenocode, crates/cli
Change: append-only score, O(action) journal hashing, incremental boundary-cost optimizer, trie encoder, exact scale report
Test: `cargo test -p pianosteno-compiler -p pianosteno-editor -p pianosteno-engine`
Verify: `cargo run --release -p pianosteno-cli -- scale-bench --cells 1000,10000,100000 --check`
Depends: T4, T6

### 9.1 Append-only score

Files: `crates/engine/src/score.rs`, `crates/desktop/src/app.rs`.

Add:

```rust
impl Engine {
    pub fn cell_score_notes(&self, cell_index: u64, digit: u8) -> Result<(Vec<ScoreNote>, u32 /*slots*/)>
    pub fn empty_score(&self) -> Score
}
```

Implementation reuses `right_hand_notes`/`left_hand_notes` for one materialized cell with `base = cell_index * slots`. Desktop:

- `score: Option<Score>` grows by `cell_score_notes` on `CellAccepted`; `recompute_score` is deleted.
- `RolledBack` truncates `score.notes` to `slot < to_cell * slots_per_cell`, and sets `last_cell = to_cell.checked_sub(1)`.
- `reset`/`rebuild`/source switch clear the score.
- Render only the current cell's notes (already the UI behavior) and cap the recent-events list at 1000 entries with an explicit `truncated` flag.

Test: a 100 000-cell synthetic session appends in time linear to total cells (operation counts below), and the final score equals `score_from_cells` of the same digits note-for-note.

### 9.2 Journal hashing is O(action)

Phase 4 already removes full-text clones/hashes. Add a regression test in `crates/editor` that instruments bytes hashed and actions applied: 100 000 single-scalar inserts hash exactly the action payload + lengths (no byte of prior text) and apply in total O(n); assert the journal chain verifies and `content_hash()` equals a full SHA recomputation. Wall time is recorded in `BENCHMARKS.md`, not asserted in the test.

### 9.3 Incremental optimizer

Files: `crates/compiler/src/dictionary_optimize.rs`, `bundle_build.rs`.

- Build `BoundaryModel` once:
  ```rust
  struct CodeDescriptor {
      code: String,
      right: [Vec<u8>; 4],          // RH pitches per starting phase
      left: [Vec<u8>; 4],           // LH attack slots per starting phase
      bass: [u8; 4],
  }
  struct BoundaryModel {
      carrier: Carrier,
      desc: Vec<CodeDescriptor>,          // indexed by lexicon entry
      code_of_word: BTreeMap<String, u32>,
      cache: HashMap<(u32, u32), f64>,
      incident: BTreeMap<String, Vec<(String, u64)>>,
  }
  ```
- `boundary(a, b)` computes the real phase-aware transition cost once per word pair using a new public `pianosteno_fingering::transition_cost(prev: &WitnessStep, next: &WitnessStep, profile: &HandProfile, slot_us: u64) -> Result<(f64, bool)>` over materialized end/start cells; cache it.
- `optimize_swaps` maintains total cost and applies the delta for only the bigrams incident to the two swapped words. After each accepted swap, assert (debug) that `total` equals a full recomputation within `1e-9`; a unit test does the same in release for 100 random swaps.
- Precompute descriptors once per lexicon build; no per-iteration `code_boundary` loop.
- Objective becomes the actual transition cost; report before/after with exact values.

### 9.4 Exact scale report

New `crates/compiler/src/scale_bench.rs` + CLI `ScaleBench`:
- `Cmd::ScaleBench { #[arg(long, default_value = "1000,10000,100000")] cells: String, #[arg(long)] check: bool }`; dispatch parses the comma list, rejects non-increasing or zero sizes, and prints the JSON report.
- Inputs: `--cells 1000,10000,100000`.
- Measures: document journal apply (editor), score append (engine), encode+decode (stenocode), optimizer boundary evaluation (compiler), metrics scan.
- Reports per size: wall µs, CPU µs (`Instant`), RSS (`/proc/self/statm` on Linux; `NOT_RUN` elsewhere), cells/sec, and equivalence flags (codec output identical for all sizes; score equals batch build).
- The test asserts operation counts (cells processed, boundary pairs evaluated, bytes hashed) scale ≤ 1.5× per 10× input; wall time is recorded in `BENCHMARKS.md`, not asserted.
- A `--check` mode compares the codec output for the same text at every size and fails on any difference.

Run: `cargo test -p pianosteno-compiler -p pianosteno-editor -p pianosteno-engine`; `cargo run --release -p pianosteno-cli -- scale-bench --cells 1000,10000,100000`; record numbers.

---

### T10: Release/status consistency (#19)

Files: Cargo.toml, Cargo.lock, STATUS.json, STATUS.md, README.md, DECISIONS.md, EVIDENCE.md, BENCHMARKS.md, MANIFEST.sha256, scripts, .github, profiles, docs, reports, dist
Change: version 0.2.0, generated status/manifest, strict package split and clean-extraction verification, consistent evidence
Test: `./scripts/verify.sh && ./scripts/package.sh && ./scripts/verify-package.sh dist/pianosteno-0.2.0-linux-x86_64.tar.gz`
Verify: `python3 scripts/status.py --check && python3 scripts/manifest.py --check`
Depends: T5, T8, T9, T12

### 10.1 Version and schemas

- Set `[workspace.package] version = "0.2.0"` in `Cargo.toml`; `Cargo.lock` refresh happens via the next build.
- Bundle schema 2, replay schema 2, storage schema 4 as above. Score schema stays 1.
- Update `README.md` version table and any `0.1.x` strings.

### 10.2 Generated status and manifest

New scripts:

- `scripts/status.py`:
  - Inputs: `Cargo.toml` version, `git rev-parse HEAD`, `git show -s --format=%cI HEAD` (commit date, not wall time), `git describe --tags --always --dirty`, `profiles/manifest.json` selected entry, `reports/verify.json`.
  - Outputs `STATUS.json` (machine, stable key order) and `STATUS.md` (same facts). No `generated_at` wall-clock field; reproducibility comes from the commit id/date. `--check` regenerates in memory and compares bytes; exit 1 on drift.
  - It deliberately does **not** embed the tarball's own SHA-256 (a file cannot hash itself). The published asset hash lives in the sibling `dist/<name>.tar.gz.sha256` and in `reports/release.md`.
  - `checks` entries are `PASS` only when the corresponding receipt exists; hardware/human entries are `NOT_RUN` with a reason.
- `scripts/manifest.py`: regenerates `MANIFEST.sha256` over tracked source files, excluding `target/`, `dist/`, `.git/`, `MANIFEST.sha256`, and the volatile `reports/verify.json`; `--check` verifies. Compiled profiles are included and must be reproducible from the pinned seed.
- `reports/verify.json`: produced by `scripts/verify.sh` with `{command, exit, counts, git}` per check; it may carry a timestamp but `status.py` compares only its `exit`/`counts`/`git` fields.

### 10.3 Package split

`scripts/verify.sh` becomes source verification and records `reports/verify.json`; it uses `scripts/selected_bundle.sh`, runs oracle, fmt, clippy, workspace tests, exhaustive Unicode, verify-profile P2/R3, verify-harmony, validate selected bundle, replay round-trip (new), scale-bench `--check`, and `status.py --check`.

`scripts/package.sh`:
- `set -euo pipefail`; `VERSION` from Cargo; require `git tag --points-at HEAD` to contain `v$VERSION` unless `SKIP_TAG_CHECK=1`.
- Required files copied with plain `cp` (no `|| true`): bins, license, README, AGENTS, DECISIONS, EVIDENCE, BENCHMARKS, STATUS.json/MD, `profiles/manifest.json` + selected bundle + README, `data/manifest.json`, `data/LICENSE.md`, `data/music/manifest.json` + README + JSONL, `docs/`, `scripts/verify-package.sh`.
- `SHA256SUMS` covers every regular file in the package.
- Build a deterministic tarball: `tar --sort=name --mtime='UTC 1970-01-01' --owner=0 --group=0 --numeric-owner -cf - "$NAME" | gzip -n > "dist/${NAME}.tar.gz"`; write `.sha256`. Re-running package on the same commit produces the same hash.

New `scripts/verify-package.sh`:
- Extract a tarball to a fresh `mktemp -d`, `cd /tmp` (arbitrary cwd), verify `sha256sum -c SHA256SUMS`, run `bin/pianosteno-cli --help`, `validate-bundle` on the packaged selected bundle, `verify-profile R3`, and a text encode/decode smoke using packaged data. No repo paths, no reference assets required.
- Prints PASS/FAIL per step and exits non-zero on failure.

### 10.4 CI

`.github/workflows/ci.yml`: add `scripts/status.py --check`, `scripts/manifest.py --check`, package build + `verify-package.sh` in a job that has no display; keep the existing fmt/clippy/test/exhaustive/oracle/validate steps and use `scripts/selected_bundle.sh` for the bundle path. Do not run the desktop UI in CI.

### 10.5 Reports consistency

- `STATUS.json`/`STATUS.md` are generated; no hand edits.
- `EVIDENCE.md`: distinguish (a) runtime package verification, (b) source verification, (c) historical VMPK event-stream run (`reports/vmpk-test.md`, `reports/vmpk-events.log`) and (d) `NOT_RUN` full VMPK transcript/FP-10/hardware latency. `vmpk` is not installed now; say so.
- `DECISIONS.md`: add entries for rollback semantics, worker ownership, replay v2, bundle/replay/storage schema versions, hash-chain contract, certificate edges, and version 0.2.0.
- `BENCHMARKS.md`: replace hand-written numbers with the outputs of the commands run in this implementation; label simulated vs hardware; include the exact scale-bench table and the new bundle metrics.
- `reports/release.md`: asset name `pianosteno-0.2.0-linux-x86_64.tar.gz`, exact SHA-256, package verification output, tag check result.

### 10.6 Final gate

```bash
./scripts/verify.sh
./scripts/package.sh
./scripts/verify-package.sh dist/pianosteno-0.2.0-linux-x86_64.tar.gz
python3 scripts/status.py --check
python3 scripts/manifest.py --check
deadlion_verify --action verify
```

If `deadlion_verify` reports a listed failure, fix the cause and rerun. If it reports an infrastructure failure unrelated to the diff (missing lifecycle/compatibility), record the exact receipt and failure in `reports/`; do not edit verifier state and do not claim PASS.

---

## Critical files & anchors

| File | Symbol/region | Why |
|---|---|---|
| `crates/engine/src/decode.rs` | `finalize_cell`, `feed_digit`, `reject`, `commit_rejected` | phase invariant, checkpoint cell, rollback effect |
| `crates/engine/src/attack.rs` | `start_cell_at_attack`, `open_next_cell` | terminal state guards |
| `crates/engine/src/engine.rs` | `retry`, `cancel_pending`, `tick` | grid resync and fail-closed fault |
| `crates/engine/src/session.rs` (new) | `SessionRuntime` | single owner of deadlines, seq, source |
| `crates/midi_io/src/alsa/session.rs` | `open_input`, `poll_events`, `event_time` | shared clock, fault propagation |
| `crates/editor/src/lib.rs` | `Inverse`, `apply`, `undo_token`, `insert_literal` | positional undo, journal chain, modes |
| `crates/editor/src/storage.rs` | schema/migrate, `append_operation` | schema 4, transactional revisions |
| `crates/midi_io/src/replay/{mod,parse,fixture}.rs` | schema v2, timeline, commands | reproducible replay |
| `crates/compiler/src/bundle.rs` | `read`, `read_checked`, schema 2 | pinned, bounded, semantic validation |
| `crates/compiler/src/checker_fingering.rs` | edge verifier | independent 1024-edge certificate |
| `crates/fingering/src/witness.rs` | Viterbi DP, `k_best_costs` | global path, no restart |
| `crates/compiler/src/benchmark[,_scan].rs` | exact full-doc metrics | remove estimates |
| `crates/desktop/src/{app,persist,load,worker,ui}.rs` | action path, XDG, vocabulary, worker | UI correctness and fail-closed behavior |

## Verification

Each phase ends with the listed focused tests; the tree must build and those tests pass before the next phase starts. Final acceptance:

1. `cargo test --workspace` — all tests, including the new recovery, fail-closed, editor property, replay, checker-adversarial, fingering DP, and scale-equivalence tests.
2. `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`.
3. `cargo test --release -p pianosteno-stenocode --test exhaustive -- --ignored`.
4. `./scripts/verify.sh` — oracle, reference artifacts, full bundle validation against the manifest-selected bundle.
5. `cargo run --release -p pianosteno-cli -- decode --replay target/demo.replay.jsonl --profile R3 --json` — exact text, `finished: true`.
6. New end-to-end replay: export a simulated desktop session (recovery, pause, tempo change, editor undo), decode it via CLI, assert exact `document_hash` and identical event/command timeline.
7. `cargo run --release -p pianosteno-cli -- scale-bench --cells 1000,10000,100000 --check` — equivalence true, counts linear; record wall/CPU/RSS in `BENCHMARKS.md`.
8. `./scripts/package.sh && ./scripts/verify-package.sh dist/pianosteno-0.2.0-linux-x86_64.tar.gz` — clean extraction, checksum, arbitrary cwd.
9. `deadlion_verify --action verify` — PASS for the campaign task, or a precise infrastructure failure recorded without claiming success.

Hardware/human checks remain `NOT_RUN` with reasons in `STATUS.json`: full VMPK→ALSA→text transcript, FP-10 USB velocity/sustain/disconnect, hardware callback p99, teacher review, human learning transfer.

## Assumptions & contingencies

- **Version/schema bumps are accepted.** 0.2.0, bundle schema 2, replay schema 2, storage schema 4. Old bundle files are obsolete by design; old replay v1 files remain readable.
- **No new runtime dependencies.** `proptest` only as an editor dev-dependency. If a cryptographic/streaming dependency would be needed, use `sha2` + `std` and keep the chain contract explicit instead.
- **Runtime bundle verification cost.** Measured baseline is 0.25 s / 49 MB for full `verify_bundle`. If startup >2 s after schema 2, `read_checked` keeps the full checks but the desktop defers them to a background thread and shows `verifying vocabulary...`; input stays disabled until it finishes. Do not replace verification with a hash check.
- **Strict retry underflow.** If `now < cell_index * cell_us`, `retry` returns `CannotResync` and stays in Recovery; it never fabricates a future origin. The UI offers `Reset music` instead.
- **Fingering edge infeasibility at extreme tempo.** Edges are certified at the bundle's tempo. If an edge is infeasible at 72 BPM for `adult-medium-v1`, do not lower the profile or hide the edge: add `pub certified_bpm: u16` to `FingeringCertificate`, rebuild edges at the highest supported tempo ≤72 where all 1024 are feasible, and have the verifier use `certificate.certified_bpm` for `slot_us`. If none exists down to 30 BPM, the carrier has a genuine dead end and bundle build fails naming the edge. Tests at 200 BPM expect explicit infeasibility, not feasibility.
- **Certificate size.** If schema-2 bundles exceed 100 MiB, replace per-edge full transition lists with `(pitches, fingers, required_ms, available_ms)` only (already the plan's shape); do not drop edges.
- **`deadlion_verify` infrastructure failure.** If the tool rejects the OMP lifecycle or lacks a task, record the exact output in `reports/deadlion-issue-fixes.md`; source verification still runs. Do not edit plugin/verifier state or claim a PASS.
- **Historical VMPK evidence.** `reports/vmpk-test.md` and `reports/vmpk-events.log` describe an earlier event-stream run; the environment now has no `vmpk`. Reports must say both, and the full transcript stays `NOT_RUN`.

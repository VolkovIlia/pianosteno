//! Session runtime: the single owner of clock-derived deadlines, source
//! identity and sequence freshness.
//!
//! The GUI never calls `tick` or `step` directly. It feeds transport events and
//! semantic commands here; this type decides what the engine sees, stamps every
//! deadline from one shared monotonic clock, and publishes only summaries.

use crate::{Engine, EngineConfig, EngineEffect, EngineSnapshot, EngineState, RejectReason};
use pianosteno_midi_io::TransportEvent;
use pianosteno_model::{Clock, Micros, Score, ScoreNote, SourceCaps, SourceIdRef};
use pianosteno_stenocode::Lexicon;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

/// Samples kept for queue-wait percentiles. The published numbers are summaries:
/// no unbounded history and no per-event allocation.
const WAIT_WINDOW: usize = 1024;
/// Recompute percentiles after this many new samples instead of every event.
const PERCENTILE_STRIDE: u32 = 64;

/// Semantic commands the UI or replay driver may issue. Transport events are
/// deliberately not part of this type: the engine crate owns no source handles.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionCommand {
    Start {
        now: Micros,
        caps: SourceCaps,
    },
    Retry,
    Reset,
    CancelPending,
    FinishSession,
    SetTempo {
        bpm: u16,
    },
    Rebuild {
        config: Box<EngineConfig>,
        lexicon: Box<Lexicon>,
    },
    SourceSwitch {
        source: SourceIdRef,
        caps: SourceCaps,
    },
    Fault {
        source: SourceIdRef,
        reason: RejectReason,
    },
}

/// Published runtime numbers. Never a partial or hand-written value: every field
/// is derived from events this runtime processed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeMetrics {
    pub events_seen: u64,
    pub events_dropped_stale: u64,
    pub effects_emitted: u64,
    pub committed_events: u64,
    pub queue_wait_p50_us: u64,
    pub queue_wait_p99_us: u64,
    pub queue_wait_max_us: u64,
    pub score_notes: u64,
}

pub struct SessionRuntime {
    engine: Engine,
    clock: Arc<dyn Clock>,
    source: SourceIdRef,
    last_seq: BTreeMap<u16, u64>,
    resync_after: BTreeMap<u16, u64>,
    active: bool,
    metrics: RuntimeMetrics,
    waits: VecDeque<u64>,
    since_percentiles: u32,
    /// Append-only score of accepted cells. Never rebuilt from the digit string.
    score: Option<Score>,
    score_delta: Vec<ScoreNote>,
    score_reset: bool,
    rolled_back_to: Option<u64>,
}

impl SessionRuntime {
    /// The caller starts the engine (so it keeps ownership of the session
    /// origin); the runtime is active from the moment it is constructed.
    pub fn new(engine: Engine, clock: Arc<dyn Clock>, source: SourceIdRef) -> Self {
        Self {
            engine,
            clock,
            source,
            last_seq: BTreeMap::new(),
            resync_after: BTreeMap::new(),
            active: true,
            metrics: RuntimeMetrics::default(),
            waits: VecDeque::with_capacity(WAIT_WINDOW),
            since_percentiles: 0,
            score: None,
            score_delta: Vec::new(),
            score_reset: false,
            rolled_back_to: None,
        }
    }

    pub fn source(&self) -> SourceIdRef {
        self.source
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        self.engine.snapshot()
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn metrics(&self) -> RuntimeMetrics {
        self.metrics.clone()
    }

    pub fn score(&self) -> Option<&Score> {
        self.score.as_ref()
    }

    /// Notes appended since the last call.
    pub fn take_score_delta(&mut self) -> Vec<ScoreNote> {
        std::mem::take(&mut self.score_delta)
    }

    /// True when the consumer must drop its mirror of the score.
    pub fn take_score_reset(&mut self) -> bool {
        std::mem::take(&mut self.score_reset)
    }

    /// Cell the score was rolled back to, when it moved.
    pub fn take_rolled_back_to(&mut self) -> Option<u64> {
        self.rolled_back_to.take()
    }

    fn reset_score(&mut self) {
        self.score = None;
        self.score_delta.clear();
        self.score_reset = true;
    }

    /// Feed one transport event. Stale or foreign events never reach the engine,
    /// so they can never commit text.
    pub fn push(&mut self, ev: TransportEvent) -> Vec<EngineEffect> {
        self.metrics.events_seen += 1;
        if !self.active || ev.source != self.source {
            self.metrics.events_dropped_stale += 1;
            return Vec::new();
        }
        let key = self.source.0;
        if self
            .last_seq
            .get(&key)
            .is_some_and(|last| ev.seq.0 <= *last)
        {
            self.metrics.events_dropped_stale += 1;
            return vec![EngineEffect::StaleEvent { seq: ev.seq.0 }];
        }
        if self
            .resync_after
            .get(&key)
            .is_some_and(|floor| ev.seq.0 <= *floor)
        {
            self.metrics.events_dropped_stale += 1;
            return Vec::new();
        }
        self.last_seq.insert(key, ev.seq.0);
        self.record_wait(self.clock.now_us().0.saturating_sub(ev.t_us.0));
        let fx = self.engine.step(ev);
        self.observe(&fx);
        fx
    }

    /// Advance deadlines from the shared clock. Called once per worker cycle.
    pub fn tick(&mut self) -> Vec<EngineEffect> {
        let fx = self.engine.tick(self.clock.now_us());
        self.observe(&fx);
        fx
    }

    pub fn handle(&mut self, cmd: SessionCommand) -> Vec<EngineEffect> {
        let fx = match cmd {
            SessionCommand::Start { now, caps } => {
                self.active = true;
                self.reset_score();
                self.engine.start(now, caps)
            }
            SessionCommand::Retry => {
                self.active = true;
                self.resync_after.remove(&self.source.0);
                let now = self.clock.now_us();
                self.engine.retry(now)
            }
            SessionCommand::Reset => {
                self.active = true;
                self.resync_after.remove(&self.source.0);
                self.reset_score();
                let now = self.clock.now_us();
                self.engine.reset(now)
            }
            SessionCommand::CancelPending => self.engine.cancel_pending(),
            SessionCommand::FinishSession => self.engine.finish_session(),
            SessionCommand::SetTempo { bpm } => {
                let caps = self.engine.snapshot().caps;
                let lexicon = self.engine.codec().lexicon.clone();
                let mut config = self.engine.config().clone();
                config.bpm = bpm;
                self.replace(config, lexicon, caps)
            }
            SessionCommand::Rebuild { config, lexicon } => {
                let caps = self.engine.snapshot().caps;
                self.replace(*config, *lexicon, caps)
            }
            SessionCommand::SourceSwitch { source, caps } => {
                self.reset_score();
                self.engine.set_source_filter(Some(source.0));
                self.source = source;
                self.last_seq.clear();
                self.resync_after.clear();
                self.active = true;
                let now = self.clock.now_us();
                self.engine.start(now, caps)
            }
            SessionCommand::Fault { source, reason } => {
                if source != self.source {
                    return Vec::new();
                }
                let floor = self.last_seq.get(&source.0).copied().unwrap_or(0);
                self.resync_after.insert(source.0, floor);
                self.active = false;
                self.engine.fault(reason)
            }
        };
        self.observe(&fx);
        fx
    }

    /// A source-side discontinuity: nothing at or below `max_seq` may be
    /// applied after this point.
    pub fn mark_resync_floor(&mut self, source: SourceIdRef, max_seq: u64) {
        let floor = self.resync_after.entry(source.0).or_insert(0);
        *floor = (*floor).max(max_seq);
        self.last_seq.remove(&source.0);
    }

    /// Account for events the transport queue had to discard.
    pub fn note_discarded(&mut self, count: usize) {
        self.metrics.events_dropped_stale += count as u64;
    }

    fn replace(
        &mut self,
        config: EngineConfig,
        lexicon: Lexicon,
        caps: SourceCaps,
    ) -> Vec<EngineEffect> {
        match Engine::new(config, lexicon) {
            Ok(mut engine) => {
                let now = self.clock.now_us();
                self.reset_score();
                let fx = engine.start(now, caps);
                self.engine = engine;
                fx
            }
            Err(e) => {
                let reason = RejectReason::Config {
                    message: e.to_string(),
                };
                self.active = false;
                self.engine.fault(reason)
            }
        }
    }

    fn observe(&mut self, fx: &[EngineEffect]) {
        self.metrics.effects_emitted += fx.len() as u64;
        for effect in fx {
            match effect {
                EngineEffect::CellAccepted { cell, digit, .. } => {
                    self.metrics.committed_events += 1;
                    let Ok((notes, _slots)) = self.engine.cell_score_notes(*cell, *digit) else {
                        continue;
                    };
                    if self.score.is_none() {
                        self.score = Some(self.engine.empty_score());
                    }
                    if let Some(score) = self.score.as_mut() {
                        score.notes.extend(notes.iter().cloned());
                    }
                    self.score_delta.extend(notes);
                    self.metrics.score_notes += 1;
                }
                EngineEffect::RolledBack { to_cell, .. } => {
                    let slots = self.engine.empty_score().slots_per_cell;
                    let cutoff = u32::try_from(*to_cell)
                        .ok()
                        .and_then(|c| c.checked_mul(slots))
                        .unwrap_or(u32::MAX);
                    if let Some(score) = self.score.as_mut() {
                        score.notes.retain(|n| n.slot < cutoff);
                        if score.notes.is_empty() {
                            self.score = None;
                        }
                    }
                    self.rolled_back_to = Some(*to_cell);
                }
                _ => {}
            }
        }
    }

    fn record_wait(&mut self, wait_us: u64) {
        if self.waits.len() == WAIT_WINDOW {
            self.waits.pop_front();
        }
        self.waits.push_back(wait_us);
        self.metrics.queue_wait_max_us = self.metrics.queue_wait_max_us.max(wait_us);
        self.since_percentiles += 1;
        if self.since_percentiles >= PERCENTILE_STRIDE || self.waits.len() == 1 {
            self.recompute_percentiles();
        }
    }

    fn recompute_percentiles(&mut self) {
        self.since_percentiles = 0;
        if self.waits.is_empty() {
            return;
        }
        let mut sorted: Vec<u64> = self.waits.iter().copied().collect();
        sorted.sort_unstable();
        let last = sorted.len() - 1;
        self.metrics.queue_wait_p50_us = sorted[last / 2];
        self.metrics.queue_wait_p99_us = sorted[(last * 99) / 100];
    }

    /// True while the engine can still accept a cell.
    pub fn is_terminal(&self) -> bool {
        self.engine.state() == EngineState::Finished
    }
}

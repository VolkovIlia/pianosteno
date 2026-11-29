//! Engine lifecycle: construction, accessors, session control, and stepping.

use crate::{Engine, EngineConfig, EngineEffect, EngineSnapshot, EngineState, RejectReason};
use pianosteno_carrier::CarrierKind;
use pianosteno_midi_io::TransportEvent;
use pianosteno_model::{
    Lifecycle, LifecycleOutcome, Micros, MidiMessage, Phase, Result, SourceCaps, TimingMode,
};
use pianosteno_stenocode::{Codec, Decoder, Lexicon};
use std::sync::Arc;

pub(crate) fn spec_for(kind: CarrierKind) -> pianosteno_model::ProfileSpec {
    match kind {
        CarrierKind::P2 => pianosteno_model::p2_spec(),
        CarrierKind::R3 => pianosteno_model::r3_spec(),
    }
}

impl Engine {
    pub fn new(config: EngineConfig, lexicon: Lexicon) -> Result<Self> {
        config.validate()?;
        let carrier = pianosteno_carrier::Carrier::new(config.carrier);
        let spec = spec_for(config.carrier);
        let slot_us = spec.slot_us(config.bpm)?;
        let codec = Arc::new(Codec::new(lexicon)?);
        let decoder = Decoder::new_owned(Arc::clone(&codec), config.decode_mode);
        Ok(Engine {
            config,
            carrier,
            decoder,
            codec,
            checkpoint: None,
            state: EngineState::Idle,
            lifecycle: Lifecycle::new(),
            origin_us: Micros::ZERO,
            slot_us,
            cell_index: 0,
            collecting: None,
            recovery: None,
            accepted_cells: 0,
            rejected_cells: 0,
            text_actions: 0,
            caps: SourceCaps::default(),
            pending_count_in: false,
        })
    }

    pub fn codec(&self) -> &Codec {
        &self.codec
    }

    pub fn carrier(&self) -> &pianosteno_carrier::Carrier {
        &self.carrier
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    pub fn state(&self) -> EngineState {
        self.state
    }

    pub fn phase(&self) -> Phase {
        Phase((self.decoder.phase()) % 4)
    }

    pub fn cell_index(&self) -> u64 {
        self.cell_index
    }

    pub fn slot_us(&self) -> u64 {
        self.slot_us
    }

    pub fn pending_outline(&self) -> &str {
        self.decoder.pending()
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        EngineSnapshot {
            state: self.state,
            phase: self.decoder.phase(),
            cell_index: self.cell_index,
            pending: self.decoder.pending().to_string(),
            bpm: self.config.bpm,
            slot_us: self.slot_us,
            timing: self.config.timing,
            recovery: self.recovery.clone(),
            accepted_cells: self.accepted_cells,
            rejected_cells: self.rejected_cells,
            text_actions: self.text_actions,
            caps: self.caps,
        }
    }

    /// Begin a session. `now` is the grid origin; count-in advances the first
    /// legal attack. No text action is created by starting.
    pub fn start(&mut self, now: Micros, caps: SourceCaps) -> Vec<EngineEffect> {
        self.state = EngineState::AwaitCell;
        self.origin_us = now;
        self.cell_index = 0;
        self.collecting = None;
        self.recovery = None;
        self.pending_count_in = self.config.count_in_beats > 0;
        self.caps = caps;
        self.reset_decoder();
        vec![
            EngineEffect::StateChanged { state: self.state },
            EngineEffect::Snapshot(self.snapshot()),
        ]
    }

    pub(crate) fn reset_decoder(&mut self) {
        self.decoder = Decoder::new_owned(Arc::clone(&self.codec), self.config.decode_mode);
        self.checkpoint = None;
    }

    pub(crate) fn cell_duration_us(&self) -> u64 {
        self.slot_us * self.carrier.slots_per_cell() as u64
    }

    /// Feed one transport event. Pure function of engine state and event.
    pub fn step(&mut self, ev: TransportEvent) -> Vec<EngineEffect> {
        if self.source_filtered(&ev) {
            return Vec::new();
        }
        if self.state == EngineState::Finished {
            return self.finished_rejection();
        }
        let msg = normalize_message(ev.message);
        self.apply_lifecycle(ev.source.0, ev.t_us, msg)
    }

    fn source_filtered(&self, ev: &TransportEvent) -> bool {
        self.config
            .source_filter
            .is_some_and(|filter| ev.source.0 != filter)
    }

    fn finished_rejection(&self) -> Vec<EngineEffect> {
        vec![EngineEffect::CellRejected {
            cell: self.cell_index,
            phase: self.decoder.phase(),
            reason: RejectReason::AlreadyFinished,
            observed: String::new(),
        }]
    }

    fn apply_lifecycle(&mut self, source: u16, t: Micros, msg: MidiMessage) -> Vec<EngineEffect> {
        match self.lifecycle.apply(source, msg) {
            LifecycleOutcome::Attack { key, .. } => {
                if self.state != EngineState::AwaitCell && self.state != EngineState::Collecting {
                    return Vec::new();
                }
                self.on_attack(t, key)
            }
            LifecycleOutcome::Reset { fault } => {
                let reason = RejectReason::Lifecycle {
                    message: format!("{fault:?}"),
                };
                let cell = self
                    .collecting
                    .as_ref()
                    .map(|c| c.index)
                    .unwrap_or(self.cell_index);
                self.reject(reason, cell)
            }
            LifecycleOutcome::Release { .. }
            | LifecycleOutcome::Sustain { .. }
            | LifecycleOutcome::Ignored => Vec::new(),
        }
    }

    /// Advance wall/virtual time. Closes an in-progress cell after its last
    /// legal onset window; strict mode reports empty cells as faults.
    pub fn tick(&mut self, now: Micros) -> Vec<EngineEffect> {
        if self.state == EngineState::Finished || self.state == EngineState::Idle {
            return Vec::new();
        }
        let cell_us = self.cell_duration_us();
        let mut effects = Vec::new();
        match self.config.timing {
            TimingMode::Strict => {
                if let Some(c) = &self.collecting {
                    let end = c.origin_us.0 + cell_us + self.config.clock_window_us;
                    if now.0 >= end {
                        let cell = self.collecting.take().unwrap();
                        effects.extend(self.finalize_cell(cell));
                    }
                } else if self.state == EngineState::AwaitCell {
                    let expected = self.origin_us.0
                        + (self.cell_index + 1) * cell_us
                        + self.config.clock_window_us;
                    if now.0 >= expected {
                        let reason = RejectReason::MissingCell {
                            expected: self.cell_index,
                            observed: self.cell_index,
                        };
                        effects.extend(self.reject(reason, self.cell_index));
                    }
                }
            }
            TimingMode::Elastic => {
                if let Some(c) = &self.collecting {
                    let end = c.origin_us.0 + cell_us + self.config.clock_window_us;
                    if now.0 >= end {
                        let cell = self.collecting.take().unwrap();
                        effects.extend(self.finalize_cell(cell));
                    }
                }
            }
        }
        if !effects.is_empty() {
            effects.push(EngineEffect::Snapshot(self.snapshot()));
        }
        effects
    }

    /// Explicit retry after a rejected cell. Re-bases the strict grid at `now`
    /// without changing the musical phase or committed text.
    pub fn retry(&mut self, now: Micros) -> Vec<EngineEffect> {
        if self.state != EngineState::Recovery {
            return Vec::new();
        }
        self.origin_us = now;
        self.collecting = None;
        self.recovery = None;
        self.state = EngineState::AwaitCell;
        vec![
            EngineEffect::StateChanged { state: self.state },
            EngineEffect::Snapshot(self.snapshot()),
        ]
    }

    /// Abort a pending prefix. This is a *new explicit action*, not a rollback
    /// of notes: the decoder is restored to the token boundary and the session
    /// stays usable. Text from earlier tokens is untouched.
    pub fn cancel_pending(&mut self) -> Vec<EngineEffect> {
        if let Some(cp) = self.checkpoint.take() {
            self.decoder = cp;
        }
        self.collecting = None;
        if self.state == EngineState::Recovery {
            self.state = EngineState::AwaitCell;
        }
        vec![EngineEffect::Snapshot(self.snapshot())]
    }

    /// Full musical reset. Committed text is not rolled back. Phase returns 0.
    pub fn reset(&mut self, now: Micros) -> Vec<EngineEffect> {
        self.reset_decoder();
        self.cell_index = 0;
        self.origin_us = now;
        self.collecting = None;
        self.recovery = None;
        self.state = EngineState::AwaitCell;
        self.lifecycle = Lifecycle::new();
        vec![
            EngineEffect::StateChanged { state: self.state },
            EngineEffect::Snapshot(self.snapshot()),
        ]
    }

    /// Explicitly finish the session without an END outline. This is a UI
    /// action only and must be visible; it never inserts text.
    pub fn finish_session(&mut self) -> Vec<EngineEffect> {
        self.state = EngineState::Finished;
        vec![
            EngineEffect::StateChanged { state: self.state },
            EngineEffect::Snapshot(self.snapshot()),
        ]
    }

    /// List currently available next digits/hints for the UI. This is read-only
    /// and does not alter the decoder.
    pub fn next_hints(&self, limit: usize) -> Vec<String> {
        let mut out = Vec::new();
        for (code, literal) in self.codec.literals() {
            if !literal.is_empty() {
                out.push(format!("{code} {literal}"));
            }
            if out.len() >= limit {
                break;
            }
        }
        out
    }

    /// Materialize a digit stream into cells with this engine's carrier.
    pub fn cells_for_digits(&self, digits: &str) -> Result<Vec<pianosteno_carrier::Cell>> {
        self.carrier.cells_from_digits(digits)
    }

    /// Convenience for fixtures: first phase and carrier hash.
    pub fn carrier_hash(&self) -> Result<pianosteno_model::ContentHash> {
        self.carrier.content_hash()
    }
}

fn normalize_message(msg: MidiMessage) -> MidiMessage {
    match msg {
        MidiMessage::NoteOn {
            channel,
            key,
            velocity,
        } if velocity.is_silent() => MidiMessage::NoteOff {
            channel,
            key,
            velocity,
        },
        other => other,
    }
}

//! Deterministic realtime engine: transport events -> quantized cells ->
//! carried digits -> prefix decoder -> semantic text effects.
//!
//! The engine never applies text itself; it emits `Text` effects for the editor
//! journal. Undo therefore cannot rewind notes. Rejection never guesses or
//! autocorrects: it enters `Recovery` and preserves already committed text.

use pianosteno_carrier::{Carrier, CarrierKind, Cell};
use pianosteno_midi_io::{replay::XorShift64, TransportEvent};
use pianosteno_model::{
    Action, Digit, Error, GestureSignature, Hand, HarmonicFunction, Lifecycle, LifecycleOutcome,
    Meter, Micros, MidiMessage, NoteRole, Phase, Pitch, ProfileId, Result, Score, ScoreNote,
    SourceCaps, TimingMode, TokenKind, Voice,
};
use pianosteno_stenocode::{close_padding, Codec, DecodeEvent, DecodeMode, Decoder, Lexicon};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineState {
    Idle,
    AwaitCell,
    Collecting,
    Recovery,
    Finished,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RejectReason {
    OutOfWindow { slot: i64, deviation_us: i64 },
    MissingCell { expected: u64, observed: u64 },
    LateEvent { cell: u64, current: u64 },
    UnknownSignature { observed: String },
    DuplicateOnset { slot: u32, pitch: u8 },
    Decoder { message: String, code: String },
    Lifecycle { message: String },
    NoSession,
    AlreadyFinished,
    TempoChangeRequiresBoundary,
    SourceFiltered,
}

impl fmt::Display for RejectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EngineEffect {
    StateChanged {
        state: EngineState,
    },
    CellAccepted {
        cell: u64,
        phase: u8,
        digit: u8,
        observed: String,
    },
    CellRejected {
        cell: u64,
        phase: u8,
        reason: RejectReason,
        observed: String,
    },
    /// Text insertion or explicit editor control. The caller applies it.
    Text {
        action: Action,
        outline: String,
        token_kind: TokenKind,
    },
    Pending {
        outline: String,
        phase: u8,
    },
    Finished {
        outline_len: usize,
    },
    RecoveryRequired {
        reason: RejectReason,
    },
    Snapshot(EngineSnapshot),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub state: EngineState,
    pub phase: u8,
    pub cell_index: u64,
    pub pending: String,
    pub bpm: u16,
    pub slot_us: u64,
    pub timing: TimingMode,
    pub recovery: Option<RejectReason>,
    pub accepted_cells: u64,
    pub rejected_cells: u64,
    pub text_actions: u64,
    pub caps: SourceCaps,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineConfig {
    pub carrier: CarrierKind,
    pub timing: TimingMode,
    pub bpm: u16,
    pub clock_window_us: u64,
    pub count_in_beats: u8,
    pub source_filter: Option<u16>,
    pub max_cells: u64,
    pub decode_mode: DecodeMode,
}

impl EngineConfig {
    pub fn strict(kind: CarrierKind, bpm: u16) -> Self {
        Self {
            carrier: kind,
            timing: TimingMode::Strict,
            bpm,
            clock_window_us: 45_000,
            count_in_beats: 0,
            source_filter: None,
            max_cells: 100_000,
            decode_mode: DecodeMode::V1,
        }
    }
    pub fn elastic(kind: CarrierKind, bpm: u16) -> Self {
        Self {
            timing: TimingMode::Elastic,
            ..Self::strict(kind, bpm)
        }
    }
    pub fn validate(&self) -> Result<()> {
        if self.bpm == 0 {
            return Err(Error::Validation("bpm must be positive".into()));
        }
        if self.clock_window_us == 0 {
            return Err(Error::Validation("clock window must be positive".into()));
        }
        if self.max_cells == 0 {
            return Err(Error::Validation("max_cells must be positive".into()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct CollectingCell {
    index: u64,
    origin_us: Micros,
    onsets: BTreeMap<(u32, u8), u32>,
}

impl CollectingCell {
    fn new(index: u64, origin_us: Micros) -> Self {
        Self {
            index,
            origin_us,
            onsets: BTreeMap::new(),
        }
    }
    fn signature(&self) -> GestureSignature {
        GestureSignature::new(
            self.onsets
                .keys()
                .map(|(slot, pitch)| pianosteno_model::QuantizedOnset {
                    slot: pianosteno_model::Slot(*slot),
                    pitch: Pitch::new(*pitch).expect("MIDI pitch validated on input"),
                })
                .collect(),
        )
    }
    fn observed(&self) -> String {
        self.onsets
            .iter()
            .map(|((s, p), n)| format!("{s}:{p}x{n}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub struct Engine {
    config: EngineConfig,
    carrier: Carrier,
    decoder: Decoder<'static>,
    codec: Arc<Codec>,
    checkpoint: Option<Decoder<'static>>,
    state: EngineState,
    lifecycle: Lifecycle,
    origin_us: Micros,
    slot_us: u64,
    cell_index: u64,
    collecting: Option<CollectingCell>,
    recovery: Option<RejectReason>,
    accepted_cells: u64,
    rejected_cells: u64,
    text_actions: u64,
    caps: SourceCaps,
    pending_count_in: bool,
}

impl Engine {
    pub fn new(config: EngineConfig, lexicon: Lexicon) -> Result<Self> {
        config.validate()?;
        let carrier = Carrier::new(config.carrier);
        let spec = match config.carrier {
            CarrierKind::P2 => pianosteno_model::p2_spec(),
            CarrierKind::R3 => pianosteno_model::r3_spec(),
        };
        let bpm = config.bpm;
        let slot_us = spec.slot_us(bpm)?;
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

    pub fn carrier(&self) -> &Carrier {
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

    fn reset_decoder(&mut self) {
        self.decoder = Decoder::new_owned(Arc::clone(&self.codec), self.config.decode_mode);
        self.checkpoint = None;
    }

    /// Feed one transport event. Pure function of engine state and event.
    pub fn step(&mut self, ev: TransportEvent) -> Vec<EngineEffect> {
        if let Some(filter) = self.config.source_filter {
            if ev.source.0 != filter {
                return Vec::new();
            }
        }
        if self.state == EngineState::Finished {
            return vec![EngineEffect::CellRejected {
                cell: self.cell_index,
                phase: self.decoder.phase(),
                reason: RejectReason::AlreadyFinished,
                observed: String::new(),
            }];
        }
        // Normalize note-on velocity 0 at the semantic boundary.
        let msg = match ev.message {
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
        };
        match self.lifecycle.apply(ev.source.0, msg) {
            LifecycleOutcome::Attack { key, .. } => {
                if self.state != EngineState::AwaitCell && self.state != EngineState::Collecting {
                    return Vec::new();
                }
                self.on_attack(ev.t_us, key)
            }
            LifecycleOutcome::Release { .. } => Vec::new(),
            LifecycleOutcome::Sustain { .. } => Vec::new(),
            LifecycleOutcome::Reset { fault } => {
                let reason = RejectReason::Lifecycle {
                    message: format!("{fault:?}"),
                };
                self.reject(
                    reason,
                    self.collecting
                        .as_ref()
                        .map(|c| c.index)
                        .unwrap_or(self.cell_index),
                )
            }
            LifecycleOutcome::Ignored => Vec::new(),
        }
    }

    /// Advance wall/virtual time. Closes an in-progress cell after its last
    /// legal onset window; strict mode reports empty cells as faults.
    pub fn tick(&mut self, now: Micros) -> Vec<EngineEffect> {
        if self.state == EngineState::Finished || self.state == EngineState::Idle {
            return Vec::new();
        }
        let cell_us = self
            .slot_us
            .saturating_mul(self.carrier.slots_per_cell() as u64);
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

    fn on_attack(&mut self, t: Micros, pitch: u8) -> Vec<EngineEffect> {
        let cell_us = self.slot_us * self.carrier.slots_per_cell() as u64;
        let (cell_idx, slot, origin) = match self.config.timing {
            TimingMode::Strict => {
                if self.pending_count_in {
                    let lead =
                        self.config.count_in_beats as u64 * 60_000_000 / self.config.bpm as u64;
                    if t.0 < self.origin_us.0 + lead {
                        return Vec::new();
                    }
                    self.origin_us = Micros(self.origin_us.0 + lead);
                    self.pending_count_in = false;
                }
                if t.0 < self.origin_us.0 {
                    return Vec::new();
                }
                let rel = t.0 - self.origin_us.0;
                let raw_slot = (rel + self.slot_us / 2) / self.slot_us;
                let center = raw_slot * self.slot_us;
                let dev = rel as i64 - center as i64;
                if dev.unsigned_abs() > self.config.clock_window_us {
                    let reason = RejectReason::OutOfWindow {
                        slot: raw_slot as i64,
                        deviation_us: dev,
                    };
                    return self.reject(reason, self.cell_index);
                }
                let idx = raw_slot / self.carrier.slots_per_cell() as u64;
                let slot = (raw_slot % self.carrier.slots_per_cell() as u64) as u32;
                let origin = Micros(self.origin_us.0 + idx * cell_us);
                (idx, slot, origin)
            }
            TimingMode::Elastic => {
                if let Some(c) = &self.collecting {
                    let rel = t.0.saturating_sub(c.origin_us.0);
                    let raw_slot = (rel + self.slot_us / 2) / self.slot_us;
                    if raw_slot >= self.carrier.slots_per_cell() as u64 {
                        let cell = self.collecting.take().unwrap();
                        let mut fx = self.finalize_cell(cell);
                        // A new cell starts at this attack; reference cells
                        // always begin with the bass at slot 0.
                        let idx = self.cell_index;
                        let mut c = CollectingCell::new(idx, t);
                        c.onsets.insert((0, pitch), 1);
                        self.collecting = Some(c);
                        self.state = EngineState::Collecting;
                        fx.extend(self.pending_effect());
                        fx.push(EngineEffect::StateChanged { state: self.state });
                        return fx;
                    }
                    let center = raw_slot * self.slot_us;
                    let dev = rel as i64 - center as i64;
                    if dev.unsigned_abs() > self.config.clock_window_us {
                        let reason = RejectReason::OutOfWindow {
                            slot: raw_slot as i64,
                            deviation_us: dev,
                        };
                        return self.reject(reason, self.cell_index);
                    }
                    (c.index, raw_slot as u32, c.origin_us)
                } else {
                    let idx = self.cell_index;
                    (idx, 0, t)
                }
            }
        };
        if cell_idx < self.cell_index {
            return self.reject(
                RejectReason::LateEvent {
                    cell: cell_idx,
                    current: self.cell_index,
                },
                self.cell_index,
            );
        }
        if cell_idx > self.cell_index {
            // Finalize the cell in hand. Finalization advances `cell_index`
            // by one; the newly observed cell must then be exactly next.
            let mut fx = Vec::new();
            if let Some(c) = self.collecting.take() {
                fx.extend(self.finalize_cell(c));
                if self.state == EngineState::Recovery {
                    return fx;
                }
                fx.extend(self.pending_effect());
            }
            if cell_idx != self.cell_index {
                let reason = RejectReason::MissingCell {
                    expected: self.cell_index,
                    observed: cell_idx,
                };
                fx.extend(self.reject(reason, self.cell_index));
                return fx;
            }
            let c = CollectingCell::new(cell_idx, origin);
            self.collecting = Some(c);
            self.state = EngineState::Collecting;
            fx.push(EngineEffect::StateChanged { state: self.state });
            fx.extend(self.add_onset(slot, pitch));
            return fx;
        }
        if self.collecting.is_none() {
            self.collecting = Some(CollectingCell::new(self.cell_index, origin));
        }
        self.state = EngineState::Collecting;
        let mut fx = self.pending_effect();
        fx.extend(self.add_onset(slot, pitch));
        fx.push(EngineEffect::StateChanged { state: self.state });
        fx
    }

    fn add_onset(&mut self, slot: u32, pitch: u8) -> Vec<EngineEffect> {
        let max_slot = self.carrier.slots_per_cell() as u32;
        let cell_index = self
            .collecting
            .as_ref()
            .map(|c| c.index)
            .unwrap_or(self.cell_index);
        if slot >= max_slot {
            let reason = RejectReason::OutOfWindow {
                slot: slot as i64,
                deviation_us: 0,
            };
            return self.reject(reason, cell_index);
        }
        let cell = self.collecting.as_mut().expect("collecting cell exists");
        *cell.onsets.entry((slot, pitch)).or_insert(0) += 1;
        vec![EngineEffect::Pending {
            outline: self.decoder.pending().to_string(),
            phase: self.decoder.phase(),
        }]
    }

    fn pending_effect(&self) -> Vec<EngineEffect> {
        vec![EngineEffect::Pending {
            outline: self.decoder.pending().to_string(),
            phase: self.decoder.phase(),
        }]
    }

    fn finalize_cell(&mut self, cell: CollectingCell) -> Vec<EngineEffect> {
        let phase = Phase((cell.index % 4) as u8);
        let sig = cell.signature();
        let observed = cell.observed();
        let Some(digit) = self.carrier.recognize(phase, &sig) else {
            return self.reject(
                RejectReason::UnknownSignature {
                    observed: observed.clone(),
                },
                cell.index,
            );
        };
        self.feed_digit(cell.index, phase, digit, observed)
    }

    fn feed_digit(
        &mut self,
        cell: u64,
        phase: Phase,
        digit: Digit,
        observed: String,
    ) -> Vec<EngineEffect> {
        let mut fx = Vec::new();
        if self.decoder.pending().is_empty() {
            self.checkpoint = Some(self.decoder.clone());
        }
        let res = self.decoder.push(digit.to_hex());
        match res {
            Ok(events) => {
                fx.push(EngineEffect::CellAccepted {
                    cell,
                    phase: phase.0,
                    digit: digit.0,
                    observed,
                });
                for ev in events {
                    match ev {
                        DecodeEvent::Text { text, code, .. } => {
                            let kind = self
                                .codec
                                .entry_by_code(&code)
                                .map(|e| e.kind)
                                .unwrap_or(TokenKind::Literal);
                            self.text_actions += 1;
                            fx.push(EngineEffect::Text {
                                action: Action::InsertLiteral {
                                    text,
                                    kind: Some(kind),
                                    outline_id: Some(code.clone()),
                                },
                                outline: code,
                                token_kind: kind,
                            });
                        }
                        DecodeEvent::Action { action, code, .. } => {
                            self.text_actions += 1;
                            fx.push(EngineEffect::Text {
                                action,
                                outline: code,
                                token_kind: TokenKind::Control,
                            });
                        }
                        DecodeEvent::End => {
                            self.state = EngineState::Finished;
                            self.collecting = None;
                            self.checkpoint = None;
                            fx.push(EngineEffect::Finished {
                                outline_len: cell as usize + 1,
                            });
                            fx.push(EngineEffect::StateChanged { state: self.state });
                        }
                    }
                }
                if self.decoder.pending().is_empty() {
                    self.checkpoint = None;
                }
                self.cell_index = cell + 1;
                if self.state != EngineState::Finished {
                    if self.cell_index >= self.config.max_cells {
                        fx.push(EngineEffect::Snapshot(self.snapshot()));
                        return fx;
                    }
                    self.state = EngineState::AwaitCell;
                    fx.push(EngineEffect::StateChanged { state: self.state });
                }
                self.accepted_cells += 1;
                fx.push(EngineEffect::Pending {
                    outline: self.decoder.pending().to_string(),
                    phase: self.decoder.phase(),
                });
                fx.push(EngineEffect::Snapshot(self.snapshot()));
                fx
            }
            Err(e) => {
                // Restore the decoder to the token boundary. No guessed text.
                if let Some(cp) = self.checkpoint.take() {
                    self.decoder = cp;
                }
                self.rejected_cells += 1;
                let reason = RejectReason::Decoder {
                    message: e.to_string(),
                    code: digit.to_hex().to_string(),
                };
                fx.push(EngineEffect::CellRejected {
                    cell,
                    phase: phase.0,
                    reason: reason.clone(),
                    observed: String::new(),
                });
                fx.push(EngineEffect::RecoveryRequired {
                    reason: reason.clone(),
                });
                self.recovery = Some(reason);
                self.state = EngineState::Recovery;
                self.collecting = None;
                fx.push(EngineEffect::StateChanged { state: self.state });
                fx.push(EngineEffect::Snapshot(self.snapshot()));
                fx
            }
        }
    }

    fn reject(&mut self, reason: RejectReason, cell: u64) -> Vec<EngineEffect> {
        if let Some(cp) = self.checkpoint.take() {
            self.decoder = cp;
        }
        self.collecting = None;
        self.rejected_cells += 1;
        self.recovery = Some(reason.clone());
        self.state = EngineState::Recovery;
        vec![
            EngineEffect::CellRejected {
                cell,
                phase: self.decoder.phase(),
                reason: reason.clone(),
                observed: String::new(),
            },
            EngineEffect::RecoveryRequired { reason },
            EngineEffect::StateChanged { state: self.state },
            EngineEffect::Snapshot(self.snapshot()),
        ]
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

    /// Build a performable score from materialized cells with declared fingers.
    pub fn score_from_cells(&self, cells: &[Cell]) -> Result<Score> {
        let spec = match self.config.carrier {
            CarrierKind::P2 => pianosteno_model::p2_spec(),
            CarrierKind::R3 => pianosteno_model::r3_spec(),
        };
        let slots = self.carrier.slots_per_cell() as u32;
        let mut notes = Vec::new();
        for (ci, cell) in cells.iter().enumerate() {
            let base = ci as u32 * slots;
            let phase = (cell.phase as usize) % 4;
            // Right hand: duration until the next onset in the same cell or the
            // cell end.
            let mut rh: Vec<(u32, u8)> = cell
                .right
                .iter()
                .enumerate()
                .map(|(s, p)| (s as u32, *p))
                .collect();
            rh.sort_unstable();
            for (i, (slot, pitch)) in rh.iter().enumerate() {
                let end = rh.get(i + 1).map(|(s, _)| *s).unwrap_or(slots);
                let dur = (end.saturating_sub(*slot)).max(1);
                let mut n = ScoreNote::new(
                    *pitch,
                    base + slot,
                    dur,
                    Hand::Right,
                    Voice::Upper,
                    NoteRole::ChordTone,
                )?;
                if let Some(f) = self.carrier.rh_finger(cell.phase, *pitch) {
                    n = n.with_finger(pianosteno_model::Finger::new(f)?);
                }
                n = n.with_harmony(self.carrier.phase(cell.phase).function);
                notes.push(n);
            }
            // Left hand: bass attacks until the next attack or cell end.
            let mut attacks = cell.left_attacks.clone();
            attacks.sort_unstable();
            for (i, slot) in attacks.iter().enumerate() {
                let end = attacks.get(i + 1).copied().unwrap_or(slots as u8) as u32;
                let dur = (end.saturating_sub(*slot as u32)).max(1);
                let mut n = ScoreNote::new(
                    cell.bass,
                    base + *slot as u32,
                    dur,
                    Hand::Left,
                    Voice::Bass,
                    NoteRole::Bass,
                )?;
                n = n.with_finger(pianosteno_model::Finger::new(
                    self.carrier.phase(cell.phase).lh_finger,
                )?);
                n = n.with_harmony(self.carrier.phase(cell.phase).function);
                notes.push(n);
            }
            let _ = phase;
        }
        let score = Score {
            schema_version: 1,
            profile_id: ProfileId::new(spec.id.0.clone()),
            key: spec.key,
            meter: Meter {
                beats: spec.meter.beats,
                beat_type: spec.meter.beat_type,
            },
            bpm: self.config.bpm,
            slots_per_cell: slots,
            notes,
        };
        score.validate_basic()?;
        Ok(score)
    }

    /// Materialize a digit stream into cells with this engine's carrier.
    pub fn cells_for_digits(&self, digits: &str) -> Result<Vec<Cell>> {
        self.carrier.cells_from_digits(digits)
    }

    /// Convenience for fixtures: first phase and carrier hash.
    pub fn carrier_hash(&self) -> Result<pianosteno_model::ContentHash> {
        self.carrier.content_hash()
    }
}

/// Build transport events for a materialized cell sequence. Both note-ons and
/// releases are emitted; the engine consumes only attacks, while the lifecycle
/// exercises the same normalization as a real device.
pub fn events_for_cells(
    cells: &[Cell],
    slots_per_cell: u8,
    bpm: u16,
    jitter_us: i64,
    seed: u64,
) -> Vec<TransportEvent> {
    let mut rng = XorShift64(seed | 1);
    let slot_us = 30_000_000u64 / bpm.max(1) as u64;
    let mut raw: Vec<(u64, u8, u8, bool)> = Vec::new();
    for (ci, cell) in cells.iter().enumerate() {
        let base = ci as u64 * slots_per_cell as u64;
        let mut attacks: Vec<(u32, u8, bool)> = cell
            .right
            .iter()
            .enumerate()
            .map(|(s, p)| (s as u32, *p, true))
            .collect();
        attacks.extend(
            cell.left_attacks
                .iter()
                .map(|s| (*s as u32, cell.bass, false)),
        );
        attacks.sort_unstable();
        for (slot, pitch, right) in attacks {
            let nominal = (base + slot as u64) * slot_us;
            let jitter = if jitter_us == 0 {
                0
            } else {
                rng.signed(jitter_us)
            };
            let t = (nominal as i64 + jitter).max(0) as u64;
            let vel = if right { 72 } else { 60 };
            raw.push((t, pitch, vel, true));
            raw.push((t + (slot_us * 85 / 100).max(1), pitch, 0, false));
        }
    }
    raw.sort_by_key(|(t, _, _, on)| (*t, if *on { 1 } else { 0 }));
    raw.into_iter()
        .enumerate()
        .map(|(seq, (t, pitch, vel, on))| TransportEvent {
            t_us: Micros(t),
            seq: pianosteno_model::Sequence(seq as u64),
            source: pianosteno_model::SourceIdRef(0),
            message: if on {
                MidiMessage::NoteOn {
                    channel: pianosteno_model::Channel::new(0).unwrap(),
                    key: Pitch::new(pitch).unwrap(),
                    velocity: pianosteno_model::Velocity::new(vel).unwrap(),
                }
            } else {
                MidiMessage::NoteOff {
                    channel: pianosteno_model::Channel::new(0).unwrap(),
                    key: Pitch::new(pitch).unwrap(),
                    velocity: pianosteno_model::Velocity::new(0).unwrap(),
                }
            },
        })
        .collect()
}

/// Convert cells to the replay generator's note-only cell shape.
pub fn authorized_cells(cells: &[Cell]) -> Vec<pianosteno_midi_io::replay::AuthorizedCell> {
    cells
        .iter()
        .map(|c| pianosteno_midi_io::replay::AuthorizedCell {
            right: c.right.clone(),
            left_attacks: c.left_attacks.to_vec(),
            bass: c.bass,
        })
        .collect()
}

/// Render effects to text for tests and the local editor. Control actions that
/// need a document (undo/delete) are ignored unless `apply_controls` is true;
/// this helper is not a substitute for the editor journal.
pub fn effects_to_text(effects: &[EngineEffect]) -> String {
    let mut out = String::new();
    for e in effects {
        if let EngineEffect::Text { action, .. } = e {
            if let Some(t) = action.appended_text() {
                out.push_str(t);
            }
        }
    }
    out
}

/// Apply a single text action to a simple buffer. Used by the CLI replay path
/// and tests; the desktop uses `editor::Document` for grapheme-safe undo.
pub fn apply_simple(buf: &mut String, action: &Action) {
    match action {
        Action::InsertLiteral { text, .. } => buf.push_str(text),
        Action::FinishParagraph { newline } => buf.push_str(newline.as_str()),
        Action::DeleteGrapheme => {
            if let Some((i, _)) = buf.char_indices().last() {
                buf.truncate(i);
            }
        }
        Action::UndoToken => {
            // Best effort without a journal: remove the last non-empty line
            // segment is not semantically safe, so do nothing here.
        }
        Action::Finish | Action::CapNext | Action::SetMode { .. } | Action::ToggleLiteralMode => {}
        Action::CancelPrefix => {}
        Action::SetDocument { text } => *buf = text.clone(),
    }
}

/// Build a 2/4 or 3/4 score's notes from a carrier digit stream.
pub fn score_for_digits(
    config: &EngineConfig,
    lexicon: Lexicon,
    digits: &str,
) -> Result<(Engine, Vec<Cell>, Score)> {
    let engine = Engine::new(config.clone(), lexicon)?;
    let cells = engine.cells_for_digits(digits)?;
    let score = engine.score_from_cells(&cells)?;
    Ok((engine, cells, score))
}

/// Helpers used by the UI to describe the next allowed harmonic phase without
/// inventing text.
pub fn phase_label(phase: Phase) -> (&'static str, HarmonicFunction) {
    match phase.0 % 4 {
        0 => ("I", HarmonicFunction::Tonic),
        1 => ("IV", HarmonicFunction::Subdominant),
        2 => ("V", HarmonicFunction::Dominant),
        _ => ("I", HarmonicFunction::TonicClose),
    }
}

/// The maximum number of bridge cells after END in the reference profiles.
pub fn max_bridge_cells() -> usize {
    close_padding(0).max(3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianosteno_carrier::CarrierKind;

    fn engine(kind: CarrierKind) -> Engine {
        let rows = pianosteno_stenocode::parse_frequency_tsv(
            "я 100\nне 90\nчто 80\nв 70\nи 60\nты 50\nэто 40\nна 30\nс 20\nон 10\n",
        );
        let lex = Lexicon::reference_from_rows(&rows).unwrap();
        Engine::new(EngineConfig::strict(kind, 72), lex).unwrap()
    }

    #[test]
    fn vertical_slice_p2_midi_to_text() {
        let mut e = engine(CarrierKind::P2);
        let text = "я не знаю.";
        let digits = e.codec().encode(text).unwrap();
        let cells = e.cells_for_digits(&digits).unwrap();
        let evs = events_for_cells(&cells, 4, 72, 0, 1);
        e.start(Micros::ZERO, SourceCaps::replay());
        let mut effects = Vec::new();
        for ev in evs {
            effects.extend(e.step(ev));
        }
        // Close the final cell at the end of its grid.
        effects.extend(e.tick(Micros(cells.len() as u64 * 4 * 416_666 + 100_000)));
        let mut out = String::new();
        for fx in &effects {
            if let EngineEffect::Text { action, .. } = fx {
                apply_simple(&mut out, action);
                if action == &Action::Finish {
                    break;
                }
            }
        }
        assert_eq!(out, text);
        assert_eq!(e.state(), EngineState::Finished);
    }

    #[test]
    fn unknown_cell_enters_recovery_and_commits_nothing() {
        let mut e = engine(CarrierKind::R3);
        e.start(Micros::ZERO, SourceCaps::replay());
        let mut effects = Vec::new();
        // One bogus note in cell 0.
        effects.extend(e.step(TransportEvent {
            t_us: Micros(0),
            seq: pianosteno_model::Sequence(0),
            source: pianosteno_model::SourceIdRef(0),
            message: MidiMessage::NoteOn {
                channel: pianosteno_model::Channel::new(0).unwrap(),
                key: Pitch::new(21).unwrap(),
                velocity: pianosteno_model::Velocity::new(64).unwrap(),
            },
        }));
        effects.extend(e.tick(Micros(6 * 416_666 + 100_000)));
        assert_eq!(e.state(), EngineState::Recovery);
        assert!(!effects
            .iter()
            .any(|x| matches!(x, EngineEffect::Text { .. })));
    }

    #[test]
    fn strict_missing_cell_is_a_fault() {
        let mut e = engine(CarrierKind::R3);
        e.start(Micros::ZERO, SourceCaps::replay());
        let fx = e.tick(Micros(6 * 416_666 + 100_000));
        assert_eq!(e.state(), EngineState::Recovery);
        assert!(fx
            .iter()
            .any(|x| matches!(x, EngineEffect::RecoveryRequired { .. })));
    }
}

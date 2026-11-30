//! Attack placement: strict grid positions versus elastic self-advancing cells.

use crate::cell::CollectingCell;
use crate::{Engine, EngineEffect, EngineState, ObservedAttack, RejectReason};
use pianosteno_model::{Micros, TimingMode};

impl Engine {
    pub(crate) fn on_attack(&mut self, t: Micros, pitch: u8, velocity: u8) -> Vec<EngineEffect> {
        let placed = match self.config.timing {
            TimingMode::Strict => self.strict_attack_position(t),
            TimingMode::Elastic => self.elastic_attack_position(t, pitch, velocity),
        };
        let (cell_idx, slot, origin) = match placed {
            Ok(position) => position,
            Err(effects) => return effects,
        };
        self.place_attack(cell_idx, slot, origin, pitch, t.0, velocity)
    }

    fn strict_attack_position(
        &mut self,
        t: Micros,
    ) -> Result<(u64, u32, Micros), Vec<EngineEffect>> {
        let cell_us = self.cell_duration_us();
        if self.pending_count_in {
            let lead = self.config.count_in_beats as u64 * 60_000_000 / self.config.bpm as u64;
            if t.0 < self.origin_us.0 + lead {
                return Err(Vec::new());
            }
            self.origin_us = Micros(self.origin_us.0 + lead);
            self.pending_count_in = false;
        }
        if t.0 < self.origin_us.0 {
            return Err(Vec::new());
        }
        let rel = t.0 - self.origin_us.0;
        let raw_slot = (rel + self.slot_us / 2) / self.slot_us;
        let dev = rel as i64 - (raw_slot * self.slot_us) as i64;
        if let Some(reason) = self.out_of_window(raw_slot, dev) {
            return Err(self.reject(reason, self.cell_index));
        }
        let slots = self.carrier.slots_per_cell() as u64;
        let idx = raw_slot / slots;
        let slot = (raw_slot % slots) as u32;
        let origin = Micros(self.origin_us.0 + idx * cell_us);
        Ok((idx, slot, origin))
    }

    fn elastic_attack_position(
        &mut self,
        t: Micros,
        pitch: u8,
        velocity: u8,
    ) -> Result<(u64, u32, Micros), Vec<EngineEffect>> {
        let (origin, index) = match &self.collecting {
            Some(c) => (c.origin_us, c.index),
            None => return Ok((self.cell_index, 0, t)),
        };
        let rel = t.0.saturating_sub(origin.0);
        let raw_slot = (rel + self.slot_us / 2) / self.slot_us;
        if raw_slot >= self.carrier.slots_per_cell() as u64 {
            return Err(self.start_cell_at_attack(t, pitch, velocity));
        }
        let dev = rel as i64 - (raw_slot * self.slot_us) as i64;
        if let Some(reason) = self.out_of_window(raw_slot, dev) {
            return Err(self.reject(reason, self.cell_index));
        }
        Ok((index, raw_slot as u32, origin))
    }

    /// Finalize the previous cell and open a fresh elastic cell at this attack;
    /// reference cells always begin with the bass at slot 0.
    fn start_cell_at_attack(&mut self, t: Micros, pitch: u8, velocity: u8) -> Vec<EngineEffect> {
        let Some(cell) = self.collecting.take() else {
            return Vec::new();
        };
        let mut fx = self.finalize_cell(cell);
        if self.state != EngineState::AwaitCell {
            return fx;
        }
        let mut next = CollectingCell::new(self.cell_index, t);
        next.onsets.insert((0, pitch), 1);
        next.raw.push(ObservedAttack {
            slot: 0,
            pitch,
            t_us: t.0,
            velocity,
        });
        self.collecting = Some(next);
        self.state = EngineState::Collecting;
        fx.extend(self.pending_effect());
        fx.push(EngineEffect::StateChanged { state: self.state });
        fx
    }

    fn out_of_window(&self, raw_slot: u64, dev: i64) -> Option<RejectReason> {
        (dev.unsigned_abs() > self.config.clock_window_us).then_some(RejectReason::OutOfWindow {
            slot: raw_slot as i64,
            deviation_us: dev,
        })
    }

    fn place_attack(
        &mut self,
        cell_idx: u64,
        slot: u32,
        origin: Micros,
        pitch: u8,
        t_us: u64,
        velocity: u8,
    ) -> Vec<EngineEffect> {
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
            return self.open_next_cell(cell_idx, slot, origin, pitch, t_us, velocity);
        }
        self.extend_current_cell(origin, slot, pitch, t_us, velocity)
    }

    /// Close the cell in hand, then open the observed next cell. Finalization
    /// advances `cell_index` by one, so the observed cell must be exactly next.
    fn open_next_cell(
        &mut self,
        cell_idx: u64,
        slot: u32,
        origin: Micros,
        pitch: u8,
        t_us: u64,
        velocity: u8,
    ) -> Vec<EngineEffect> {
        let mut fx = Vec::new();
        if let Some(cell) = self.collecting.take() {
            fx.extend(self.finalize_cell(cell));
            if self.state != EngineState::AwaitCell {
                return fx;
            }
        }
        if cell_idx != self.cell_index {
            let reason = RejectReason::MissingCell {
                expected: self.cell_index,
                observed: cell_idx,
            };
            fx.extend(self.reject(reason, self.cell_index));
            return fx;
        }
        self.collecting = Some(CollectingCell::new(cell_idx, origin));
        self.state = EngineState::Collecting;
        fx.push(EngineEffect::StateChanged { state: self.state });
        fx.extend(self.add_onset(slot, pitch, t_us, velocity));
        fx
    }

    fn extend_current_cell(
        &mut self,
        origin: Micros,
        slot: u32,
        pitch: u8,
        t_us: u64,
        velocity: u8,
    ) -> Vec<EngineEffect> {
        if matches!(self.state, EngineState::Recovery | EngineState::Finished) {
            return Vec::new();
        }
        if self.collecting.is_none() {
            self.collecting = Some(CollectingCell::new(self.cell_index, origin));
        }
        self.state = EngineState::Collecting;
        let mut fx = self.pending_effect();
        fx.extend(self.add_onset(slot, pitch, t_us, velocity));
        fx.push(EngineEffect::StateChanged { state: self.state });
        fx
    }
}

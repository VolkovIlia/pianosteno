//! Cell recognition and decoder commit: accepted prefixes, explicit recovery.

use crate::cell::CollectingCell;
use crate::{CellObservation, Engine, EngineEffect, EngineState, ObservedAttack, RejectReason};
use pianosteno_model::{Action, Digit, Phase, TokenKind};
use pianosteno_stenocode::DecodeEvent;

impl Engine {
    pub(crate) fn add_onset(
        &mut self,
        slot: u32,
        pitch: u8,
        t_us: u64,
        velocity: u8,
    ) -> Vec<EngineEffect> {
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
        cell.raw.push(ObservedAttack {
            slot,
            pitch,
            t_us,
            velocity,
        });
        self.pending_effect()
    }

    pub(crate) fn pending_effect(&self) -> Vec<EngineEffect> {
        vec![EngineEffect::Pending {
            outline: self.decoder.pending().to_string(),
            phase: self.current_phase(),
        }]
    }

    /// Phase the next digit belongs to: the decoder's last token boundary plus
    /// the digits still buffered in the pending token. This is the musical
    /// phase of the cell currently being played, and it equals
    /// `cell_index % 4` in every legal flow.
    pub(crate) fn current_phase(&self) -> u8 {
        ((self.decoder.phase() as usize + self.decoder.pending().len()) % 4) as u8
    }

    pub(crate) fn finalize_cell(&mut self, cell: CollectingCell) -> Vec<EngineEffect> {
        // The musical grid and the text parser must agree before any commit.
        let musical = (cell.index % 4) as u8;
        let parser = self.current_phase();
        if musical != parser {
            return self.reject(RejectReason::PhaseMismatch { musical, parser }, cell.index);
        }
        let phase = Phase(musical);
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
        self.feed_digit(cell, phase, digit, observed)
    }

    fn feed_digit(
        &mut self,
        cell: CollectingCell,
        phase: Phase,
        digit: Digit,
        observed: String,
    ) -> Vec<EngineEffect> {
        if self.decoder.pending().is_empty() {
            debug_assert_eq!(cell.index, self.cell_index);
            self.checkpoint = Some(self.decoder.clone());
            self.checkpoint_cell = Some(cell.index);
        }
        match self.decoder.push(digit.to_hex()) {
            Ok(events) => self.commit_accepted(&cell, phase, digit, observed, events),
            Err(e) => self.commit_rejected(cell.index, phase, digit, e.to_string()),
        }
    }

    /// Restore the decoder to the token boundary recorded when the pending token
    /// started. Only the uncommitted cell bookkeeping moves; committed text and
    /// note history are untouched.
    pub(crate) fn restore_checkpoint(&mut self) -> Option<u64> {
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

    /// Roll the pending token back and report the move as a visible effect.
    pub(crate) fn rollback(&mut self) -> Option<EngineEffect> {
        let before = self.cell_index;
        let to_cell = self.restore_checkpoint()?;
        if to_cell < before {
            Some(EngineEffect::RolledBack {
                to_cell,
                to_phase: self.current_phase(),
            })
        } else {
            None
        }
    }

    fn commit_accepted(
        &mut self,
        cell: &CollectingCell,
        phase: Phase,
        digit: Digit,
        observed: String,
        events: Vec<DecodeEvent>,
    ) -> Vec<EngineEffect> {
        let expected = self.carrier.cell(phase, digit).map(|c| c.onsets());
        let expected = match expected {
            Ok(expected) => expected,
            // Unreachable for a recognized digit; reject rather than unwrap.
            Err(e) => return self.commit_rejected(cell.index, phase, digit, e.to_string()),
        };
        let observation = CellObservation {
            cell: cell.index,
            phase: phase.0,
            digit: digit.0,
            expected,
            observed: cell.raw.clone(),
            origin_us: cell.origin_us.0,
            slot_us: self.slot_us,
            caps: self.caps,
        };
        let mut fx = vec![
            EngineEffect::CellObservation(observation),
            EngineEffect::CellAccepted {
                cell: cell.index,
                phase: phase.0,
                digit: digit.0,
                observed,
            },
        ];
        for ev in events {
            self.apply_decode_event(ev, cell.index, &mut fx);
        }
        self.finish_accept(cell.index, &mut fx);
        fx
    }

    fn apply_decode_event(&mut self, ev: DecodeEvent, cell: u64, fx: &mut Vec<EngineEffect>) {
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

    fn finish_accept(&mut self, cell: u64, fx: &mut Vec<EngineEffect>) {
        if self.decoder.pending().is_empty() {
            self.checkpoint = None;
            self.checkpoint_cell = None;
        }
        self.cell_index = cell + 1;
        self.accepted_cells += 1;
        if self.state == EngineState::Finished {
            fx.push(EngineEffect::Pending {
                outline: self.decoder.pending().to_string(),
                phase: self.current_phase(),
            });
            fx.push(EngineEffect::Snapshot(self.snapshot()));
            return;
        }
        if self.cell_index >= self.config.max_cells {
            self.state = EngineState::Finished;
            self.collecting = None;
            fx.push(EngineEffect::SessionLimit {
                cells: self.cell_index,
            });
            fx.push(EngineEffect::StateChanged { state: self.state });
        } else {
            self.state = EngineState::AwaitCell;
            fx.push(EngineEffect::StateChanged { state: self.state });
        }
        fx.push(EngineEffect::Pending {
            outline: self.decoder.pending().to_string(),
            phase: self.current_phase(),
        });
        fx.push(EngineEffect::Snapshot(self.snapshot()));
    }

    fn commit_rejected(
        &mut self,
        cell: u64,
        phase: Phase,
        digit: Digit,
        message: String,
    ) -> Vec<EngineEffect> {
        // Restore the decoder to the token boundary. No guessed text.
        let mut fx = Vec::new();
        fx.extend(self.rollback());
        self.rejected_cells += 1;
        let reason = RejectReason::Decoder {
            message,
            code: digit.to_hex().to_string(),
        };
        self.recovery = Some(reason.clone());
        self.state = EngineState::Recovery;
        self.collecting = None;
        fx.push(EngineEffect::CellRejected {
            cell,
            phase: phase.0,
            reason: reason.clone(),
            observed: String::new(),
        });
        fx.push(EngineEffect::RecoveryRequired { reason });
        fx.push(EngineEffect::StateChanged { state: self.state });
        fx.push(EngineEffect::Snapshot(self.snapshot()));
        fx
    }

    pub(crate) fn reject(&mut self, reason: RejectReason, cell: u64) -> Vec<EngineEffect> {
        let mut fx = Vec::new();
        fx.extend(self.rollback());
        self.collecting = None;
        self.rejected_cells += 1;
        self.recovery = Some(reason.clone());
        self.state = EngineState::Recovery;
        fx.push(EngineEffect::CellRejected {
            cell,
            phase: self.current_phase(),
            reason: reason.clone(),
            observed: String::new(),
        });
        fx.push(EngineEffect::RecoveryRequired { reason });
        fx.push(EngineEffect::StateChanged { state: self.state });
        fx.push(EngineEffect::Snapshot(self.snapshot()));
        fx
    }
}

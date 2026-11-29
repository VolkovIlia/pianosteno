//! Cell recognition and decoder commit: accepted prefixes, explicit recovery.

use crate::cell::CollectingCell;
use crate::{Engine, EngineEffect, EngineState, RejectReason};
use pianosteno_model::{Action, Digit, Phase, TokenKind};
use pianosteno_stenocode::DecodeEvent;

impl Engine {
    pub(crate) fn add_onset(&mut self, slot: u32, pitch: u8) -> Vec<EngineEffect> {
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
        self.pending_effect()
    }

    pub(crate) fn pending_effect(&self) -> Vec<EngineEffect> {
        vec![EngineEffect::Pending {
            outline: self.decoder.pending().to_string(),
            phase: self.decoder.phase(),
        }]
    }

    pub(crate) fn finalize_cell(&mut self, cell: CollectingCell) -> Vec<EngineEffect> {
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
        if self.decoder.pending().is_empty() {
            self.checkpoint = Some(self.decoder.clone());
        }
        match self.decoder.push(digit.to_hex()) {
            Ok(events) => self.commit_accepted(cell, phase, digit, observed, events),
            Err(e) => self.commit_rejected(cell, phase, digit, e.to_string()),
        }
    }

    fn commit_accepted(
        &mut self,
        cell: u64,
        phase: Phase,
        digit: Digit,
        observed: String,
        events: Vec<DecodeEvent>,
    ) -> Vec<EngineEffect> {
        let mut fx = vec![EngineEffect::CellAccepted {
            cell,
            phase: phase.0,
            digit: digit.0,
            observed,
        }];
        for ev in events {
            self.apply_decode_event(ev, cell, &mut fx);
        }
        self.finish_accept(cell, &mut fx);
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
        }
        self.cell_index = cell + 1;
        if self.state != EngineState::Finished {
            if self.cell_index >= self.config.max_cells {
                fx.push(EngineEffect::Snapshot(self.snapshot()));
                return;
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
    }

    fn commit_rejected(
        &mut self,
        cell: u64,
        phase: Phase,
        digit: Digit,
        message: String,
    ) -> Vec<EngineEffect> {
        // Restore the decoder to the token boundary. No guessed text.
        if let Some(cp) = self.checkpoint.take() {
            self.decoder = cp;
        }
        self.rejected_cells += 1;
        let reason = RejectReason::Decoder {
            message,
            code: digit.to_hex().to_string(),
        };
        let mut fx = vec![
            EngineEffect::CellRejected {
                cell,
                phase: phase.0,
                reason: reason.clone(),
                observed: String::new(),
            },
            EngineEffect::RecoveryRequired {
                reason: reason.clone(),
            },
        ];
        self.recovery = Some(reason);
        self.state = EngineState::Recovery;
        self.collecting = None;
        fx.push(EngineEffect::StateChanged { state: self.state });
        fx.push(EngineEffect::Snapshot(self.snapshot()));
        fx
    }

    pub(crate) fn reject(&mut self, reason: RejectReason, cell: u64) -> Vec<EngineEffect> {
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
}

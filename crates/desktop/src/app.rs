//! Application state: construction and effect application.

use crate::load::{build_engine, load_lexicon, reference_lexicon};
use crate::PianoStenoApp;
use pianosteno_carrier::CarrierKind;
use pianosteno_editor::Document;
use pianosteno_engine::{EngineEffect, EngineState};
use pianosteno_midi_io::{QwertySource, TransportEvent};
use pianosteno_model::{Micros, MidiMessage, Sequence, SourceCaps, SourceIdRef};
use std::time::Instant;

impl PianoStenoApp {
    pub(crate) fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let lexicon = load_lexicon().unwrap_or_else(|_| reference_lexicon());
        let profile = CarrierKind::R3;
        let bpm = 72;
        let engine = build_engine(profile, bpm, &lexicon).expect("reference lexicon is valid");
        let mut app = PianoStenoApp {
            profile,
            bpm,
            engine,
            doc: Document::new(),
            qwerty: QwertySource::new(),
            start: Instant::now(),
            lexicon,
            accepted_digits: String::new(),
            score: None,
            status: "Ready. Use Z/S/X/D/C… and Q/2/W/3… for two octaves; [ ] octave; Space pedal."
                .into(),
            recovery: None,
            focused_last: true,
            hints: Vec::new(),
            midi_log: Vec::new(),
            alsa: None,
            alsa_rx: None,
            port_input: String::new(),
            ports: Vec::new(),
            export_path: "target/desktop-session.mid".into(),
            last_cell: None,
        };
        app.engine.start(Micros::ZERO, SourceCaps::qwerty());
        app.refresh_hints();
        app
    }

    pub(crate) fn now(&self) -> Micros {
        Micros(self.start.elapsed().as_micros() as u64)
    }

    pub(crate) fn feed_message(&mut self, now: Micros, msg: MidiMessage) {
        let ev = TransportEvent {
            t_us: now,
            seq: Sequence(0),
            source: SourceIdRef(0),
            message: msg,
        };
        let fx = self.engine.step(ev);
        self.apply(fx);
    }

    pub(crate) fn apply(&mut self, effects: Vec<EngineEffect>) {
        for e in effects {
            match e {
                EngineEffect::Text {
                    action, outline, ..
                } => {
                    if let Err(err) = self.doc.apply(action) {
                        self.status = format!("editor rejected {outline}: {err}");
                    }
                }
                EngineEffect::CellAccepted {
                    digit, cell, phase, ..
                } => {
                    self.accepted_digits.push(
                        char::from_digit(digit as u32, 16)
                            .unwrap()
                            .to_ascii_uppercase(),
                    );
                    self.last_cell = Some(cell);
                    self.status = format!("accepted cell {cell} phase {phase} digit {digit:X}");
                    self.recompute_score();
                }
                EngineEffect::CellRejected { reason, .. } => {
                    self.status = format!("rejected: {reason}");
                }
                EngineEffect::RecoveryRequired { reason } => {
                    self.recovery = Some(reason.clone());
                    self.status = format!("recovery required: {reason}");
                }
                EngineEffect::Finished { .. } => {
                    self.status =
                        "Finished. Text is committed; music phase remains advanced.".into();
                }
                EngineEffect::Pending { outline, phase } => {
                    self.status = format!("pending {outline:?} at phase {phase}");
                }
                EngineEffect::StateChanged { state } => {
                    if state == EngineState::Recovery {
                        self.recovery = self.engine.snapshot().recovery;
                    }
                }
                EngineEffect::Snapshot(_) => {}
            }
        }
        self.refresh_hints();
    }

    fn recompute_score(&mut self) {
        if self.accepted_digits.is_empty() {
            self.score = None;
            return;
        }
        match self.engine.cells_for_digits(&self.accepted_digits) {
            Ok(cells) => match self.engine.score_from_cells(&cells) {
                Ok(s) => self.score = Some(s),
                Err(e) => self.status = format!("score: {e}"),
            },
            Err(e) => self.status = format!("cells: {e}"),
        }
    }

    pub(crate) fn refresh_hints(&mut self) {
        self.hints = self.engine.next_hints(24);
    }

    pub(crate) fn reset_music(&mut self) {
        let now = self.now();
        self.accepted_digits.clear();
        self.score = None;
        self.last_cell = None;
        self.recovery = None;
        let fx = self.engine.reset(now);
        self.apply(fx);
        self.status = "Music reset. Text preserved.".into();
    }

    pub(crate) fn rebuild_engine(&mut self) {
        match build_engine(self.profile, self.bpm, &self.lexicon) {
            Ok(e) => {
                self.engine = e;
                self.engine.start(self.now(), SourceCaps::qwerty());
                self.accepted_digits.clear();
                self.score = None;
                self.recovery = None;
                self.status = format!("Profile {} at {} bpm", self.profile, self.bpm);
            }
            Err(e) => self.status = format!("profile error: {e}"),
        }
    }
}

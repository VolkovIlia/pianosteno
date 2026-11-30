//! Application state: construction and effect application.

use crate::load::{engine_config, load_vocabulary, reference_lexicon};
use crate::persist::init_storage;
use crate::worker::WorkerHandle;
use crate::{PianoStenoApp, SessionRecord};
use pianosteno_carrier::{Carrier, CarrierKind};
use pianosteno_engine::{
    hints_from_codec, Engine, EngineEffect, RuntimeMetrics, SessionCommand, SessionRuntime,
};
use pianosteno_midi_io::replay::ReplayCommand;
use pianosteno_midi_io::{QwertySource, TransportEvent, SOURCE_QWERTY};
use pianosteno_model::{
    Action, Clock, Micros, MidiMessage, Sequence, SourceCaps, SourceIdRef, SystemClock,
};
use pianosteno_stenocode::Codec;
use std::sync::Arc;

impl PianoStenoApp {
    pub(crate) fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let clock = Arc::new(SystemClock::new());
        // The manifest's selected bundle is the only production vocabulary. A
        // failure blocks input and says so; the reference fixture lexicon is used
        // only with an explicit opt-in.
        let allow_reference = std::env::var("PIANOSTENO_ALLOW_REFERENCE").as_deref() == Ok("1");
        let loaded = load_vocabulary(|k| std::env::var_os(k));
        let (profile, lexicon, vocabulary_error, input_blocked, vocabulary_label) = match loaded {
            Ok(v) => {
                let label = format!(
                    "bundle {} · lexicon {} · carrier {}",
                    v.bundle.bundle_id,
                    v.lexicon_hash.get(..12).unwrap_or(&v.lexicon_hash),
                    v.carrier_hash.get(..12).unwrap_or(&v.carrier_hash)
                );
                (
                    v.profile,
                    v.bundle.lexicon.clone(),
                    None,
                    false,
                    Some(label),
                )
            }
            Err(e) if allow_reference => (
                CarrierKind::R3,
                reference_lexicon(),
                Some(format!(
                    "FALLBACK: reference fixture lexicon; production vocabulary not loaded ({e})"
                )),
                false,
                None,
            ),
            Err(e) => (
                CarrierKind::R3,
                reference_lexicon(),
                Some(format!("production vocabulary not loaded: {e}")),
                true,
                None,
            ),
        };
        let bpm = 72;
        let codec = Codec::new(lexicon.clone()).expect("reference lexicon is valid");
        let carrier = Carrier::new(profile);
        let mut engine = Engine::new(engine_config(profile, bpm, SOURCE_QWERTY), lexicon.clone())
            .expect("reference lexicon is valid");
        engine.start(clock.now_us(), SourceCaps::qwerty());
        let runtime = SessionRuntime::new(engine, clock.clone(), SourceIdRef(SOURCE_QWERTY));
        let snapshot = runtime.snapshot();
        let runtime = WorkerHandle::spawn(runtime, None).expect("session worker starts");
        let init = init_storage();
        let session_start = clock.now_us();
        let export_path = init
            .data_dir
            .join("exports/desktop-session.mid")
            .display()
            .to_string();
        let mut app = PianoStenoApp {
            profile,
            bpm,
            runtime,
            vocabulary_error,
            vocabulary_label,
            input_blocked,
            snapshot,
            runtime_metrics: RuntimeMetrics::default(),
            clock,
            carrier,
            codec,
            doc: init.doc,
            storage: init.storage,
            learning: init.learning,
            write_queue: init.queue,
            storage_error: init.error,
            data_dir: init.data_dir,
            session_accepted: 0,
            session_rejected: 0,
            records: Vec::new(),
            session_start,
            generation: 0,
            qwerty: QwertySource::new(),
            qwerty_seq: 0,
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
            port_input: String::new(),
            ports: Vec::new(),
            export_path,
            last_cell: None,
        };
        app.refresh_hints();
        app
    }

    pub(crate) fn now(&self) -> Micros {
        self.clock.now_us()
    }

    pub(crate) fn send(&mut self, cmd: SessionCommand) {
        // Record the semantic commands a replay must reproduce. Session-only
        // plumbing (Start/Fault/Rebuild) is implied by the header and events.
        let mapped = match &cmd {
            SessionCommand::Retry => Some(ReplayCommand::Retry),
            SessionCommand::Reset => Some(ReplayCommand::Reset),
            SessionCommand::CancelPending => Some(ReplayCommand::CancelPending),
            SessionCommand::FinishSession => Some(ReplayCommand::FinishSession),
            SessionCommand::SetTempo { bpm } => Some(ReplayCommand::SetTempo { bpm: *bpm }),
            _ => None,
        };
        if let Some(command) = mapped {
            let seq = self.records.len() as u64;
            let t_us = self.now();
            self.records
                .push(SessionRecord::Command { t_us, seq, command });
        }
        if let Err(e) = self.runtime.send(cmd) {
            self.status = format!("session: {e}");
        }
    }

    /// Feed one transport event through the worker. The GUI never steps the
    /// engine itself, so musical time does not depend on frame rate.
    pub(crate) fn feed_message(&mut self, now: Micros, msg: MidiMessage) {
        if self.input_blocked {
            self.status = "input blocked: production vocabulary not loaded".into();
            return;
        }
        let ev = TransportEvent {
            t_us: now,
            seq: Sequence(self.qwerty_seq),
            source: SourceIdRef(SOURCE_QWERTY),
            message: msg,
        };
        self.qwerty_seq += 1;
        self.records.push(SessionRecord::Midi(ev));
        if let Err(e) = self.runtime.send_step(ev) {
            self.status = format!("session: {e}");
        }
    }

    pub(crate) fn apply_action(&mut self, action: Action) {
        let recorded = action.clone();
        match self.apply_doc(action) {
            Ok(()) => {
                let seq = self.records.len() as u64;
                let t_us = self.now();
                self.records.push(SessionRecord::Command {
                    t_us,
                    seq,
                    command: ReplayCommand::Editor { action: recorded },
                });
                self.status = format!("mode {:?}", self.doc.mode());
            }
            Err(e) => self.status = format!("action: {e}"),
        }
    }

    /// Drain every published update without blocking the frame.
    pub(crate) fn drain_worker(&mut self) {
        for update in self.runtime.poll(64) {
            self.snapshot = update.snapshot;
            self.runtime_metrics = update.metrics;
            self.apply_score(
                update.score_reset,
                update.rolled_back_to,
                update.score_delta,
            );
            self.apply(update.effects);
        }
    }

    /// Grow the score by the notes the worker appended. The GUI never rebuilds
    /// the whole score, so a long session stays linear.
    fn apply_score(
        &mut self,
        reset: bool,
        rolled_back_to: Option<u64>,
        delta: Vec<pianosteno_model::ScoreNote>,
    ) {
        if reset {
            self.score = None;
        }
        if let Some(to_cell) = rolled_back_to {
            let slots = self.profile.slots_per_cell() as u32;
            let cutoff = u32::try_from(to_cell)
                .ok()
                .and_then(|c| c.checked_mul(slots))
                .unwrap_or(u32::MAX);
            if let Some(score) = self.score.as_mut() {
                score.notes.retain(|n| n.slot < cutoff);
                if score.notes.is_empty() {
                    self.score = None;
                }
            }
        }
        if delta.is_empty() {
            return;
        }
        if self.score.is_none() {
            self.score = Some(
                pianosteno_engine::Engine::new(
                    engine_config(self.profile, self.bpm, SOURCE_QWERTY),
                    self.lexicon.clone(),
                )
                .map(|e| e.empty_score())
                .unwrap_or_else(|_| unreachable!("config was valid at startup")),
            );
        }
        if let Some(score) = self.score.as_mut() {
            score.notes.extend(delta);
        }
    }

    pub(crate) fn apply(&mut self, effects: Vec<EngineEffect>) {
        for e in effects {
            match e {
                EngineEffect::Text {
                    action, outline, ..
                } => {
                    if let Err(err) = self.apply_doc(action) {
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
                    self.session_accepted += 1;
                    self.status = format!("accepted cell {cell} phase {phase} digit {digit:X}");
                }
                EngineEffect::CellRejected { reason, .. } => {
                    self.session_rejected += 1;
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
                EngineEffect::StateChanged { .. } => {}
                EngineEffect::RolledBack { to_cell, to_phase } => {
                    self.accepted_digits.truncate(to_cell as usize);
                    self.last_cell = to_cell.checked_sub(1);
                    self.status = format!(
                        "rolled back to cell {to_cell} at phase {to_phase}; text preserved"
                    );
                }
                EngineEffect::SessionLimit { cells } => {
                    self.status = format!("session limit reached at {cells} cells; input stopped");
                }
                EngineEffect::StaleEvent { seq } => {
                    self.status = format!("dropped stale transport event seq {seq}");
                }
                EngineEffect::Snapshot(_) => {}
            }
        }
        self.refresh_hints();
    }

    pub(crate) fn refresh_hints(&mut self) {
        self.hints = hints_from_codec(&self.codec, 24);
    }

    pub(crate) fn reset_music(&mut self) {
        self.accepted_digits.clear();
        self.score = None;
        self.last_cell = None;
        self.recovery = None;
        self.send(SessionCommand::Reset);
        self.status = "Music reset. Text preserved.".into();
    }

    pub(crate) fn rebuild_engine(&mut self) {
        let config = engine_config(self.profile, self.bpm, SOURCE_QWERTY);
        self.send(SessionCommand::Rebuild {
            config: Box::new(config),
            lexicon: Box::new(self.lexicon.clone()),
        });
        self.accepted_digits.clear();
        self.score = None;
        self.recovery = None;
        self.status = format!("Profile {} at {} bpm", self.profile, self.bpm);
    }

    /// Start a fresh session on `source`, joining the old worker first so two
    /// sources can never drive one engine.
    pub(crate) fn start_session(
        &mut self,
        source: SourceIdRef,
        caps: SourceCaps,
        rx: Option<pianosteno_midi_io::EventReceiver>,
    ) -> Result<(), String> {
        self.runtime.shutdown();
        let config = engine_config(self.profile, self.bpm, source.0);
        let mut engine = Engine::new(config, self.lexicon.clone()).map_err(|e| e.to_string())?;
        engine.start(self.now(), caps);
        let runtime = SessionRuntime::new(engine, self.clock.clone(), source);
        self.snapshot = runtime.snapshot();
        self.runtime = WorkerHandle::spawn(runtime, rx)?;
        self.records.clear();
        self.session_start = self.now();
        self.generation += 1;
        self.accepted_digits.clear();
        self.score = None;
        self.last_cell = None;
        self.recovery = None;
        self.qwerty_seq = 0;
        Ok(())
    }
}

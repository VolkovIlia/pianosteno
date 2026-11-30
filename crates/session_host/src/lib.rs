//! Session host: the only place that advances session deadlines.
//!
//! The UI thread feeds transport events and semantic commands over bounded
//! channels and renders the published snapshots. It never calls `tick`, so a
//! stalled frame cannot freeze musical time, and a dropped frame cannot apply
//! half a drained batch.

use pianosteno_engine::{
    EngineEffect, EngineSnapshot, RejectReason, RuntimeMetrics, SessionCommand, SessionRuntime,
};
use pianosteno_midi_io::{EventReceiver, TransportEvent};
use pianosteno_model::{ScoreNote, SourceIdRef};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{
    channel, sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError,
};
use std::thread::JoinHandle;
use std::time::Duration;

/// Effects kept between publishes before the worker declares explicit
/// backpressure. Text is never silently dropped: the worker faults instead.
const MAX_PENDING_EFFECTS: usize = 100_000;
const COMMAND_QUEUE: usize = 1024;
const TICK_INTERVAL: Duration = Duration::from_millis(2);
const DRAIN_BATCH: usize = 512;

static NEXT_GENERATION: AtomicU32 = AtomicU32::new(1);

#[derive(Debug)]
pub enum HostInput {
    Session(SessionCommand),
    Step(TransportEvent),
}

#[derive(Debug, Clone)]
pub struct HostUpdate {
    pub effects: Vec<EngineEffect>,
    pub snapshot: EngineSnapshot,
    pub metrics: RuntimeMetrics,
    /// Notes appended since the last update; the GUI grows its score by these.
    pub score_delta: Vec<ScoreNote>,
    pub score_reset: bool,
    pub rolled_back_to: Option<u64>,
}

pub struct HostHandle {
    cmd_tx: Option<SyncSender<HostInput>>,
    update_rx: Receiver<HostUpdate>,
    join: Option<JoinHandle<()>>,
    generation: u32,
    source: SourceIdRef,
}

impl HostHandle {
    pub fn spawn(runtime: SessionRuntime, alsa_rx: Option<EventReceiver>) -> Result<Self, String> {
        Self::spawn_with(runtime, alsa_rx, MAX_PENDING_EFFECTS)
    }

    pub fn spawn_with(
        runtime: SessionRuntime,
        alsa_rx: Option<EventReceiver>,
        max_pending: usize,
    ) -> Result<Self, String> {
        let source = runtime.source();
        let (cmd_tx, cmd_rx) = sync_channel(COMMAND_QUEUE);
        let (update_tx, update_rx) = channel();
        let join = std::thread::Builder::new()
            .name("pianosteno-session".into())
            .spawn(move || run(runtime, alsa_rx, cmd_rx, update_tx, max_pending))
            .map_err(|e| format!("spawn session worker: {e}"))?;
        Ok(Self {
            cmd_tx: Some(cmd_tx),
            update_rx,
            join: Some(join),
            generation: NEXT_GENERATION.fetch_add(1, Ordering::Relaxed),
            source,
        })
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    pub fn source(&self) -> SourceIdRef {
        self.source
    }

    pub fn send(&self, cmd: SessionCommand) -> Result<(), String> {
        self.send_input(HostInput::Session(cmd))
    }

    pub fn send_step(&self, ev: TransportEvent) -> Result<(), String> {
        self.send_input(HostInput::Step(ev))
    }

    fn send_input(&self, input: HostInput) -> Result<(), String> {
        let Some(tx) = &self.cmd_tx else {
            return Err("session worker is stopped".into());
        };
        match tx.try_send(input) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err("session command queue full".into()),
            Err(TrySendError::Disconnected(_)) => Err("session worker stopped".into()),
        }
    }

    /// Collect published updates without blocking the frame.
    pub fn poll(&mut self, max: usize) -> Vec<HostUpdate> {
        let mut out = Vec::new();
        while out.len() < max {
            match self.update_rx.try_recv() {
                Ok(update) => out.push(update),
                Err(_) => break,
            }
        }
        out
    }

    /// Stop accepting input, then join. Safe to call more than once.
    pub fn shutdown(&mut self) {
        self.cmd_tx.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for HostHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run(
    mut runtime: SessionRuntime,
    mut alsa_rx: Option<EventReceiver>,
    cmd_rx: Receiver<HostInput>,
    update_tx: Sender<HostUpdate>,
    max_pending: usize,
) {
    let source = runtime.source();
    let mut pending: Vec<EngineEffect> = Vec::new();
    let mut last_snapshot = runtime.snapshot();
    loop {
        let (fx, disconnected) = step_input(&mut runtime, &mut alsa_rx, &cmd_rx, source);
        pending.extend(fx);
        clamp_backpressure(&mut runtime, source, &mut pending, max_pending);
        if !publish(&mut runtime, &mut pending, &update_tx, &mut last_snapshot) {
            break;
        }
        if disconnected {
            break;
        }
    }
}

/// One worker cycle: command, source drain, deadlines. Faults are latched inside
/// `drain_alsa` before any queued event is applied.
fn step_input(
    runtime: &mut SessionRuntime,
    alsa_rx: &mut Option<EventReceiver>,
    cmd_rx: &Receiver<HostInput>,
    source: SourceIdRef,
) -> (Vec<EngineEffect>, bool) {
    let mut fx: Vec<EngineEffect> = Vec::new();
    let mut disconnected = false;
    match cmd_rx.recv_timeout(TICK_INTERVAL) {
        Ok(HostInput::Step(ev)) => fx.extend(runtime.push(ev)),
        Ok(HostInput::Session(cmd)) => fx.extend(runtime.handle(cmd)),
        Err(RecvTimeoutError::Timeout) => {}
        Err(RecvTimeoutError::Disconnected) => disconnected = true,
    }
    if let Some(rx) = alsa_rx.as_mut() {
        fx.extend(drain_alsa(runtime, rx, source));
    }
    fx.extend(runtime.tick());
    (fx, disconnected)
}

/// A slow consumer becomes one explicit fault; text is never silently dropped.
fn clamp_backpressure(
    runtime: &mut SessionRuntime,
    source: SourceIdRef,
    pending: &mut Vec<EngineEffect>,
    max_pending: usize,
) {
    if pending.len() <= max_pending {
        return;
    }
    pending.clear();
    pending.extend(fault(
        runtime,
        source,
        RejectReason::SourceFault {
            source: source.0,
            message: "GUI backpressure".into(),
        },
    ));
}

/// Publish only when something changed. Returns false when the consumer is gone.
fn publish(
    runtime: &mut SessionRuntime,
    pending: &mut Vec<EngineEffect>,
    update_tx: &Sender<HostUpdate>,
    last_snapshot: &mut EngineSnapshot,
) -> bool {
    let snapshot = runtime.snapshot();
    let score_delta = runtime.take_score_delta();
    let score_reset = runtime.take_score_reset();
    let rolled_back_to = runtime.take_rolled_back_to();
    let changed = !pending.is_empty()
        || snapshot != *last_snapshot
        || !score_delta.is_empty()
        || score_reset
        || rolled_back_to.is_some();
    if !changed {
        return true;
    }
    let update = HostUpdate {
        effects: std::mem::take(pending),
        snapshot: snapshot.clone(),
        metrics: runtime.metrics(),
        score_delta,
        score_reset,
        rolled_back_to,
    };
    if update_tx.send(update).is_err() {
        return false;
    }
    *last_snapshot = snapshot;
    true
}

/// One drain cycle for a real source. Fault and overflow are checked *before*
/// any queued event is applied: a dead or lossy stream can never commit text.
pub fn drain_alsa(
    runtime: &mut SessionRuntime,
    rx: &mut EventReceiver,
    source: SourceIdRef,
) -> Vec<EngineEffect> {
    if let Some(message) = rx.take_fault() {
        let fx = fault(
            runtime,
            source,
            RejectReason::SourceFault {
                source: source.0,
                message,
            },
        );
        discard_and_floor(runtime, rx, source);
        return fx;
    }
    if rx.overflowed() {
        let fx = fault(
            runtime,
            source,
            RejectReason::QueueOverflow { source: source.0 },
        );
        discard_and_floor(runtime, rx, source);
        rx.reset_overflow();
        return fx;
    }
    let mut fx = Vec::new();
    for ev in rx.drain(DRAIN_BATCH) {
        fx.extend(runtime.push(ev));
    }
    fx
}

/// A faulted source is drained and quarantined: nothing already queued from a
/// dead stream may be applied as if it were fresh.
fn fault(
    runtime: &mut SessionRuntime,
    source: SourceIdRef,
    reason: RejectReason,
) -> Vec<EngineEffect> {
    runtime.handle(SessionCommand::Fault { source, reason })
}

fn discard_and_floor(runtime: &mut SessionRuntime, rx: &mut EventReceiver, source: SourceIdRef) {
    let (dropped, max_seq) = rx.discard_all();
    runtime.note_discarded(dropped);
    runtime.mark_resync_floor(source, max_seq);
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianosteno_carrier::CarrierKind;
    use pianosteno_engine::{Engine, EngineConfig, EngineEffect};
    use pianosteno_midi_io::SOURCE_QWERTY;
    use pianosteno_model::{
        Channel, Clock, ManualClock, Micros, MidiMessage, Pitch, Sequence, SourceCaps, SourceIdRef,
        Velocity,
    };
    use pianosteno_stenocode::{parse_frequency_tsv, Lexicon};
    use std::sync::Arc;
    use std::time::Instant;

    fn tiny_runtime() -> (SessionRuntime, Arc<ManualClock>) {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/frequency_sample.tsv"
        ))
        .unwrap();
        let lex = Lexicon::reference_from_rows(&parse_frequency_tsv(&text)).unwrap();
        let clock = Arc::new(ManualClock::at(Micros(1_000_000)));
        let mut config = EngineConfig::elastic(CarrierKind::R3, 72);
        config.source_filter = Some(SOURCE_QWERTY);
        let mut engine = Engine::new(config, lex).unwrap();
        engine.start(clock.now_us(), SourceCaps::qwerty());
        let runtime = SessionRuntime::new(engine, clock.clone(), SourceIdRef(SOURCE_QWERTY));
        (runtime, clock)
    }

    fn note(seq: u64, t_us: u64, pitch: u8) -> TransportEvent {
        TransportEvent {
            t_us: Micros(t_us),
            seq: Sequence(seq),
            source: SourceIdRef(SOURCE_QWERTY),
            message: MidiMessage::NoteOn {
                channel: Channel::new(0).unwrap(),
                key: Pitch::new(pitch).unwrap(),
                velocity: Velocity::new(72).unwrap(),
            },
        }
    }

    #[test]
    fn backpressure_is_explicit_and_never_drops_text_silently() {
        let (runtime, _clock) = tiny_runtime();
        let mut worker = HostHandle::spawn_with(runtime, None, 2).expect("worker starts");
        for i in 0..8u64 {
            worker
                .send_step(note(i, 1_000_000 + i, 60 + i as u8))
                .expect("event queued");
        }

        let mut effects = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            for update in worker.poll(64) {
                effects.extend(update.effects);
            }
            if effects.iter().any(is_backpressure) {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        worker.shutdown();

        let faults = effects.iter().filter(|e| is_backpressure(e)).count();
        assert_eq!(faults, 1, "exactly one explicit backpressure fault");
        assert_eq!(
            effects
                .iter()
                .filter(|e| matches!(e, EngineEffect::Text { .. }))
                .count(),
            0,
            "no text was produced, so none could be dropped"
        );
    }

    #[test]
    fn overflow_does_not_apply_the_drained_batch() {
        let (mut rt, _clock) = tiny_runtime();
        let (tx, mut rx) = pianosteno_midi_io::bounded_queue(2);
        for i in 0..4u64 {
            let _ = tx.try_push(note(i, 1_000_000 + i, 60 + i as u8));
        }
        assert!(tx.overflowed(), "the queue latched the overflow");

        let fx = drain_alsa(&mut rt, &mut rx, SourceIdRef(SOURCE_QWERTY));
        assert!(fx.iter().any(|e| matches!(
            e,
            EngineEffect::RecoveryRequired {
                reason: RejectReason::QueueOverflow { .. }
            }
        )));
        assert!(!fx.iter().any(|e| matches!(e, EngineEffect::Text { .. })));
        assert_eq!(
            rt.metrics().events_seen,
            0,
            "no queued event was applied before the fault"
        );
        assert_eq!(
            rt.snapshot().state,
            pianosteno_engine::EngineState::Recovery
        );
        assert!(!rx.overflowed(), "the latch is cleared after the fault");
    }

    #[test]
    fn source_fault_is_latched_before_any_event_applies() {
        let (mut rt, _clock) = tiny_runtime();
        let (tx, mut rx) = pianosteno_midi_io::bounded_queue(8);
        tx.try_push(note(0, 1_000_000, 60)).expect("queued");
        tx.fault("ALSA input stopped: device gone");

        let fx = drain_alsa(&mut rt, &mut rx, SourceIdRef(SOURCE_QWERTY));
        assert!(fx.iter().any(|e| matches!(
            e,
            EngineEffect::RecoveryRequired {
                reason: RejectReason::SourceFault { .. }
            }
        )));
        assert_eq!(rt.metrics().events_seen, 0);
        assert!(!fx.iter().any(|e| matches!(e, EngineEffect::Text { .. })));
    }

    fn is_backpressure(e: &EngineEffect) -> bool {
        matches!(
            e,
            EngineEffect::RecoveryRequired {
                reason: RejectReason::SourceFault { message, .. }
            } if message == "GUI backpressure"
        )
    }
}

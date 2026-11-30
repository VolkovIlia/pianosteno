//! Fail-closed transport contracts (#3): a dead or lossy stream cannot commit.

use pianosteno_carrier::CarrierKind;
use pianosteno_engine::{
    effects_to_text, events_for_cells, Engine, EngineConfig, EngineEffect, EngineState,
    RejectReason, SessionCommand, SessionRuntime,
};
use pianosteno_midi_io::{TransportEvent, SOURCE_ALSA, SOURCE_QWERTY};
use pianosteno_model::{
    Channel, Clock, ManualClock, Micros, MidiMessage, Pitch, Sequence, SourceCaps, SourceIdRef,
    Velocity,
};
use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};
use std::sync::Arc;

const BPM: u16 = 72;
const KIND: CarrierKind = CarrierKind::R3;
const TEXT: &str = "Привет, мир! 2026";

fn lexicon() -> Lexicon {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/frequency_sample.tsv"
    ))
    .unwrap();
    Lexicon::reference_from_rows(&parse_frequency_tsv(&text)).unwrap()
}

fn note(seq: u64, t_us: u64, pitch: u8, on: bool) -> TransportEvent {
    let channel = Channel::new(0).unwrap();
    let key = Pitch::new(pitch).unwrap();
    let message = if on {
        MidiMessage::NoteOn {
            channel,
            key,
            velocity: Velocity::new(72).unwrap(),
        }
    } else {
        MidiMessage::NoteOff {
            channel,
            key,
            velocity: Velocity::new(0).unwrap(),
        }
    };
    TransportEvent {
        t_us: Micros(t_us),
        seq: Sequence(seq),
        source: SourceIdRef(SOURCE_ALSA),
        message,
    }
}

struct Sim {
    rt: SessionRuntime,
    groups: Vec<Vec<TransportEvent>>,
    cell_us: u64,
    fx: Vec<EngineEffect>,
    next_seq: u64,
    clock: Arc<ManualClock>,
}

impl Sim {
    fn new(text: &str) -> Self {
        let lex = lexicon();
        let codec = Codec::new(lex.clone()).unwrap();
        let digits = codec.encode(text).unwrap();
        let clock = Arc::new(ManualClock::at(Micros(0)));
        let mut config = EngineConfig::elastic(KIND, BPM);
        config.source_filter = Some(SOURCE_ALSA);
        let mut engine = Engine::new(config, lex).unwrap();
        let cell_us = engine.slot_us() * KIND.slots_per_cell() as u64;
        let cells = engine.cells_for_digits(&digits).unwrap();
        let mut groups: Vec<Vec<TransportEvent>> = vec![Vec::new(); cells.len()];
        for (i, ev) in events_for_cells(&cells, KIND.slots_per_cell(), BPM, 0, 11)
            .into_iter()
            .enumerate()
        {
            let idx = (ev.t_us.0 / cell_us) as usize;
            let mut ev = ev;
            ev.seq = Sequence(i as u64);
            ev.source = SourceIdRef(SOURCE_ALSA);
            groups[idx.min(cells.len() - 1)].push(ev);
        }
        engine.start(clock.now_us(), SourceCaps::hardware());
        let rt = SessionRuntime::new(engine, clock.clone(), SourceIdRef(SOURCE_ALSA));
        Self {
            rt,
            groups,
            cell_us,
            fx: Vec::new(),
            next_seq: 0,
            clock,
        }
    }

    fn collect(&mut self, fx: Vec<EngineEffect>) {
        self.fx.extend(fx);
    }

    fn handle(&mut self, cmd: SessionCommand) {
        let fx = self.rt.handle(cmd);
        self.collect(fx);
    }

    fn play(&mut self, from: usize, to: usize, at_us: u64) {
        let by = at_us as i64 - (from as u64 * self.cell_us) as i64;
        for j in from..to.min(self.groups.len()) {
            let group = self.groups[j].clone();
            for ev in group {
                let mut ev = ev;
                ev.t_us = Micros((ev.t_us.0 as i64 + by).max(0) as u64);
                // A replay is a new stream: fresh monotonic sequence numbers.
                ev.seq = Sequence(self.next_seq);
                self.next_seq += 1;
                let fx = self.rt.push(ev);
                self.collect(fx);
            }
        }
    }

    fn text(&self) -> String {
        effects_to_text(&self.fx)
    }

    /// Advance the shared clock and let the runtime close the last cell.
    fn close(&mut self, at_us: u64) {
        self.clock.set(Micros(at_us));
        let fx = self.rt.tick();
        self.collect(fx);
    }

    fn fault(&mut self, message: &str) {
        let fx = self.rt.handle(SessionCommand::Fault {
            source: SourceIdRef(SOURCE_ALSA),
            reason: RejectReason::SourceFault {
                source: SOURCE_ALSA,
                message: message.into(),
            },
        });
        self.collect(fx);
    }
}

#[test]
fn dropped_note_on_cannot_commit() {
    let mut sim = Sim::new(TEXT);
    sim.play(0, 2, 0);
    assert_eq!(sim.text(), "", "no token completed yet");

    sim.fault("unplugged");
    assert_eq!(sim.rt.snapshot().state, EngineState::Recovery);
    assert!(!sim
        .fx
        .iter()
        .any(|e| matches!(e, EngineEffect::Text { .. })));

    // Everything still arriving from the dead stream is dropped, not applied.
    for i in 0..10u64 {
        let fx = sim
            .rt
            .push(note(100 + i, 100 * sim.cell_us + i, 60 + i as u8, true));
        assert!(fx.is_empty(), "faulted stream must not reach the engine");
    }
    assert_eq!(sim.rt.metrics().events_dropped_stale, 10);
    assert_eq!(sim.text(), "");

    // Retry, then replay from the token boundary: exact text.
    sim.handle(SessionCommand::Retry);
    let start = sim.rt.snapshot().cell_index as usize;
    assert_eq!(start, 0);
    let now = 200 * sim.cell_us;
    let cells = sim.groups.len();
    sim.play(0, cells, now);
    sim.close(now + (cells as u64 + 2) * sim.cell_us);
    assert_eq!(sim.text(), TEXT);
    assert_eq!(sim.rt.snapshot().state, EngineState::Finished);
}

#[test]
fn over_unplug_while_held() {
    let mut sim = Sim::new(TEXT);
    sim.rt.push(note(0, 0, 60, true));
    assert_eq!(sim.rt.engine().sounding_count(), 1);

    sim.fault("unplugged");
    assert_eq!(
        sim.rt.engine().sounding_count(),
        0,
        "a fault releases every held key"
    );
    // The orphan release cannot be mistaken for an attack.
    assert!(sim.rt.push(note(1, 10, 60, false)).is_empty());
    assert_eq!(sim.text(), "");
    assert_eq!(sim.rt.snapshot().state, EngineState::Recovery);
}

#[test]
fn stale_callback_is_dropped() {
    let mut sim = Sim::new(TEXT);
    sim.rt.push(note(7, 0, 60, true));
    let fx = sim.rt.push(note(7, 10, 62, true));
    assert!(matches!(
        fx.as_slice(),
        [EngineEffect::StaleEvent { seq: 7 }]
    ));
    let fx = sim.rt.push(note(6, 20, 64, true));
    assert!(matches!(
        fx.as_slice(),
        [EngineEffect::StaleEvent { seq: 6 }]
    ));
    assert_eq!(sim.rt.metrics().events_dropped_stale, 2);
}

#[test]
fn simultaneous_sources_are_isolated() {
    let mut sim = Sim::new(TEXT);
    let mut qwerty = note(1, 0, 60, true);
    qwerty.source = SourceIdRef(SOURCE_QWERTY);
    assert!(
        sim.rt.push(qwerty).is_empty(),
        "qwerty while ALSA is active"
    );

    sim.handle(SessionCommand::SourceSwitch {
        source: SourceIdRef(SOURCE_QWERTY),
        caps: SourceCaps::qwerty(),
    });
    let mut alsa = note(2, 1_000, 60, true);
    alsa.source = SourceIdRef(SOURCE_ALSA);
    assert!(
        sim.rt.push(alsa).is_empty(),
        "the previous ALSA stream is not the active source"
    );
    assert_eq!(sim.rt.source().0, SOURCE_QWERTY);
    assert_eq!(sim.rt.snapshot().caps, SourceCaps::qwerty());
}

#[test]
fn reconnect_requires_explicit_retry() {
    let mut sim = Sim::new(TEXT);
    sim.fault("driver stopped");
    let floor = sim.rt.metrics().events_seen;

    for i in 0..100u64 {
        assert!(sim
            .rt
            .push(note(i, 100 * sim.cell_us + i, 60, true))
            .is_empty());
    }
    assert_eq!(sim.rt.snapshot().state, EngineState::Recovery);
    assert_eq!(sim.text(), "");

    sim.handle(SessionCommand::Retry);
    assert_eq!(sim.rt.snapshot().state, EngineState::AwaitCell);
    let accepted = sim.rt.push(note(1_000_000, 200 * sim.cell_us, 60, true));
    assert!(
        !accepted.is_empty(),
        "an event above the resync floor is accepted after retry"
    );
    assert_eq!(sim.rt.metrics().events_seen, floor + 101);
}

#[test]
fn diagnostics_are_deterministic() {
    let mut a = Sim::new(TEXT);
    let mut b = Sim::new(TEXT);
    for sim in [&mut a, &mut b] {
        sim.play(0, 2, 0);
        sim.fault("unplugged");
        sim.handle(SessionCommand::Retry);
        sim.play(0, 4, 100 * sim.cell_us);
        sim.handle(SessionCommand::CancelPending);
    }
    assert_eq!(a.fx, b.fx, "identical fault sequence, identical effects");
    assert!(a
        .fx
        .iter()
        .any(|e| matches!(e, EngineEffect::RecoveryRequired { .. })));
    assert!(a
        .fx
        .iter()
        .any(|e| matches!(e, EngineEffect::RolledBack { .. })));
}

//! Session runtime contracts (#2): one clock, one owner, stale-sequence safety.

use pianosteno_carrier::CarrierKind;
use pianosteno_engine::{
    events_for_cells, Engine, EngineConfig, EngineEffect, SessionCommand, SessionRuntime,
};
use pianosteno_midi_io::{TransportEvent, SOURCE_ALSA, SOURCE_QWERTY};
use pianosteno_model::{
    Channel, Clock, ManualClock, Micros, MidiMessage, Pitch, Sequence, SourceCaps, SourceIdRef,
    TimingMode, Velocity,
};
use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};
use std::sync::Arc;

const BPM: u16 = 72;
const KIND: CarrierKind = CarrierKind::R3;

fn lexicon() -> Lexicon {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/frequency_sample.tsv"
    ))
    .unwrap();
    let rows = parse_frequency_tsv(&text);
    Lexicon::reference_from_rows(&rows).unwrap()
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

fn runtime(source: u16, timing: TimingMode) -> (SessionRuntime, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::at(Micros(5_000_000)));
    let mut config = EngineConfig::strict(KIND, BPM);
    config.timing = timing;
    config.source_filter = Some(source);
    let mut engine = Engine::new(config, lexicon()).unwrap();
    engine.start(clock.now_us(), SourceCaps::hardware());
    let runtime = SessionRuntime::new(engine, clock.clone(), SourceIdRef(source));
    (runtime, clock)
}

#[test]
fn virtual_time_late_connect() {
    let (mut rt, clock) = runtime(SOURCE_ALSA, TimingMode::Strict);
    // The session clock is already at 5 s when the first event arrives; the
    // engine grid must start there, not at zero.
    let cell_us = 416_666u64 * KIND.slots_per_cell() as u64;
    rt.push(note(0, clock.now_us().0, 60, true));
    assert_eq!(rt.metrics().queue_wait_max_us, 0);

    clock.set(Micros(5_000_000 + 50_000));
    rt.push(note(1, 5_000_000, 60, false));
    assert_eq!(rt.metrics().queue_wait_max_us, 50_000);
    assert!(rt.metrics().events_seen >= 2);
    assert_eq!(rt.metrics().events_dropped_stale, 0);
    // Nothing was accepted yet: one cell needs its onsets and a close.
    assert_eq!(rt.snapshot().accepted_cells, 0);
    rt.tick();
    assert!(rt.snapshot().cell_index <= cell_us);
}

#[test]
fn stale_and_foreign_events_never_reach_the_engine() {
    let (mut rt, _clock) = runtime(SOURCE_ALSA, TimingMode::Elastic);
    rt.push(note(5, 5_000_000, 60, true));
    let fx = rt.push(note(5, 5_000_010, 60, false));
    assert!(matches!(
        fx.as_slice(),
        [EngineEffect::StaleEvent { seq: 5 }]
    ));
    let fx = rt.push(note(4, 5_000_020, 60, true));
    assert!(matches!(
        fx.as_slice(),
        [EngineEffect::StaleEvent { seq: 4 }]
    ));
    assert_eq!(rt.metrics().events_dropped_stale, 2);

    // A different source handle is dropped without touching the engine.
    let mut foreign = note(6, 5_000_030, 62, true);
    foreign.source = SourceIdRef(SOURCE_QWERTY);
    assert!(rt.push(foreign).is_empty());
    assert_eq!(rt.snapshot().accepted_cells, 0);
}

#[test]
fn reconnect_generation_drops_old_stream_numbers() {
    let (mut rt, _clock) = runtime(SOURCE_ALSA, TimingMode::Elastic);
    rt.push(note(9, 5_000_000, 60, true));
    rt.handle(SessionCommand::SourceSwitch {
        source: SourceIdRef(SOURCE_QWERTY),
        caps: SourceCaps::qwerty(),
    });
    // Numbers from the old stream are not fresh on the new one.
    assert!(rt.push(note(9, 5_000_100, 60, false)).is_empty());
    assert!(rt.push(note(8, 5_000_200, 60, false)).is_empty());
    assert_eq!(rt.metrics().events_dropped_stale, 2);
    assert_eq!(rt.source().0, SOURCE_QWERTY);
}

#[test]
fn frame_stall_keeps_processing() {
    let (mut rt, clock) = runtime(SOURCE_ALSA, TimingMode::Elastic);
    let lex = lexicon();
    let codec = Codec::new(lex.clone()).unwrap();
    let digits = codec.encode("Ёж — ёлка; «плот» ≠ «плод».").unwrap();
    let cells = rt.engine().cells_for_digits(&digits).unwrap();
    let slots = KIND.slots_per_cell();
    let events = events_for_cells(&cells, slots, BPM, 0, 3);
    let base = clock.now_us().0;
    for (i, ev) in events.into_iter().enumerate() {
        let mut ev = ev;
        ev.t_us = Micros(base + ev.t_us.0);
        ev.source = SourceIdRef(SOURCE_ALSA);
        ev.seq = Sequence(i as u64);
        rt.push(ev);
    }
    // One deadline pass for the whole stalled window.
    clock.set(Micros(
        base + cells.len() as u64 * 416_666 * slots as u64 + 1_000_000,
    ));
    rt.tick();
    assert_eq!(rt.snapshot().cell_index, cells.len() as u64);
    assert_eq!(rt.metrics().events_dropped_stale, 0);
    assert_eq!(rt.metrics().queue_wait_max_us, 0);
}

#[test]
fn jitter_at_the_clock_window_boundary() {
    let window = EngineConfig::strict(KIND, BPM).clock_window_us;
    let lex = lexicon();
    let codec = Codec::new(lex.clone()).unwrap();
    let digits = codec.encode("я не знаю.").unwrap();
    let slots = KIND.slots_per_cell();

    for (offset, accepted) in [
        (i64::from(window as i32), true),
        (-(window as i64), true),
        (window as i64 + 1, false),
        (-(window as i64) - 1, false),
    ] {
        let clock = Arc::new(ManualClock::at(Micros(0)));
        let mut config = EngineConfig::elastic(KIND, BPM);
        config.source_filter = Some(SOURCE_ALSA);
        let mut engine = Engine::new(config, lex.clone()).unwrap();
        let cells = engine.cells_for_digits(&digits).unwrap();
        engine.start(clock.now_us(), SourceCaps::hardware());
        let mut rt = SessionRuntime::new(engine, clock, SourceIdRef(SOURCE_ALSA));
        let events = events_for_cells(&cells, slots, BPM, 0, 5);
        // Shift only the second attack event; the first lands exactly on slot 0.
        let mut shifted = 0;
        for (i, ev) in events.into_iter().enumerate() {
            let mut ev = ev;
            ev.source = SourceIdRef(SOURCE_ALSA);
            ev.seq = Sequence(i as u64);
            if ev.t_us.0 > 0
                && shifted == 0
                && offset != 0
                && matches!(ev.message, MidiMessage::NoteOn { .. })
            {
                ev.t_us = Micros((ev.t_us.0 as i64 + offset).max(0) as u64);
                shifted = 1;
            }
            rt.push(ev);
        }
        rt.tick();
        let rejected = rt.snapshot().rejected_cells > 0;
        assert_eq!(!rejected, accepted, "offset {offset}");
    }
}

#[test]
fn append_only_score_matches_the_batch_build() {
    let (mut rt, clock) = runtime(SOURCE_ALSA, TimingMode::Elastic);
    let lex = lexicon();
    let codec = Codec::new(lex).unwrap();
    let text = "Ёж — ёлка; «плот» ≠ «плод».";
    let digits = codec.encode(text).unwrap();
    let cells = rt.engine().cells_for_digits(&digits).unwrap();
    let slots = KIND.slots_per_cell();
    let events = events_for_cells(&cells, slots, BPM, 0, 3);
    let base = clock.now_us().0;
    for (i, ev) in events.into_iter().enumerate() {
        let mut ev = ev;
        ev.t_us = Micros(base + ev.t_us.0);
        ev.source = SourceIdRef(SOURCE_ALSA);
        ev.seq = Sequence(i as u64);
        rt.push(ev);
    }
    clock.set(Micros(
        base + cells.len() as u64 * 416_666 * slots as u64 + 1_000_000,
    ));
    rt.tick();

    let appended = rt.score().expect("score exists").notes.clone();
    let batch = pianosteno_engine::score_for_cells(KIND, BPM, &cells).unwrap();
    assert_eq!(appended, batch.notes);
    assert!(appended.len() > cells.len());
    assert_eq!(rt.metrics().score_notes, cells.len() as u64);
}

#[test]
fn rollback_truncates_the_appended_score() {
    let (mut rt, clock) = runtime(SOURCE_ALSA, TimingMode::Elastic);
    // The first token must be several digits long for a mid-token fault.
    let text = "Ёж — ёлка; «плот» ≠ «плод».";
    let lex = lexicon();
    let codec = Codec::new(lex).unwrap();
    let digits = codec.encode(text).unwrap();
    let cells = rt.engine().cells_for_digits(&digits).unwrap();
    let slots = KIND.slots_per_cell();
    let cell_us = 416_666u64 * slots as u64;
    let events = events_for_cells(&cells, slots, BPM, 0, 3);
    let base = clock.now_us().0;
    // Cell 0 is accepted (the token is still pending), then cell 1 is corrupt,
    // so the fault lands inside the token and must roll back to cell 0.
    for (i, ev) in events.into_iter().enumerate() {
        if ev.t_us.0 >= cell_us {
            break;
        }
        let mut ev = ev;
        ev.t_us = Micros(base + ev.t_us.0);
        ev.source = SourceIdRef(SOURCE_ALSA);
        ev.seq = Sequence(i as u64);
        rt.push(ev);
    }
    rt.push(note(100, base + cell_us, 21, true));
    rt.push(note(101, base + cell_us + 350_000, 21, false));
    clock.set(Micros(base + 2 * cell_us + 1_000_000));
    rt.tick();
    assert_eq!(
        rt.snapshot().state,
        pianosteno_engine::EngineState::Recovery
    );
    let to_cell = rt.take_rolled_back_to().expect("rollback reported");
    assert_eq!(to_cell, 0);
    let remaining = rt.score().map(|s| s.notes.len()).unwrap_or(0);
    assert_eq!(remaining, 0, "no notes survive the rollback to cell 0");
}

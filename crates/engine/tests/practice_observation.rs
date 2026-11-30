//! Measured cell observations: exact timestamps/velocities, duplicates, and
//! the guarantee that observations never change text.

use pianosteno_carrier::{Carrier, CarrierKind, Cell};
use pianosteno_editor::Document;
use pianosteno_engine::{
    effects_to_text, CellObservation, Engine, EngineConfig, EngineEffect, EngineState,
    ObservedAttack,
};
use pianosteno_midi_io::{TransportEvent, SOURCE_QWERTY};
use pianosteno_model::{
    Channel, Micros, MidiMessage, Pitch, Sequence, SourceCaps, SourceIdRef, Velocity,
};
use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};

const BPM: u16 = 72;
const T0: u64 = 1_000_000;
const TARGET: &str = "я не знаю.";

fn lexicon() -> Lexicon {
    let rows = parse_frequency_tsv(
        "я 100\nне 90\nчто 80\nв 70\nи 60\nты 50\nэто 40\nна 30\nс 20\nон 10\n",
    );
    Lexicon::reference_from_rows(&rows).unwrap()
}

fn engine() -> Engine {
    Engine::new(EngineConfig::elastic(CarrierKind::R3, BPM), lexicon()).unwrap()
}

fn cell_us(slot_us: u64) -> u64 {
    slot_us * u64::from(CarrierKind::R3.slots_per_cell())
}

fn event(t: u64, seq: u64, pitch: u8, velocity: u8, on: bool) -> TransportEvent {
    let channel = Channel::new(0).unwrap();
    let key = Pitch::new(pitch).unwrap();
    let message = if on {
        MidiMessage::NoteOn {
            channel,
            key,
            velocity: Velocity::new(velocity).unwrap(),
        }
    } else {
        MidiMessage::NoteOff {
            channel,
            key,
            velocity: Velocity::new(0).unwrap(),
        }
    };
    TransportEvent {
        t_us: Micros(t),
        seq: Sequence(seq),
        source: SourceIdRef(SOURCE_QWERTY),
        message,
    }
}

/// One injected attack with the timing error it deliberately carries.
struct Injected {
    attack: ObservedAttack,
    offset_us: i64,
}

fn push_attack(events: &mut Vec<TransportEvent>, seq: &mut u64, attack: &ObservedAttack) {
    events.push(event(
        attack.t_us,
        *seq,
        attack.pitch,
        attack.velocity,
        true,
    ));
    *seq += 1;
    events.push(event(attack.t_us + 1, *seq, attack.pitch, 0, false));
    *seq += 1;
}

/// Repeat the last attack of the cell after a release, 900 us later.
fn duplicate_last(events: &mut Vec<TransportEvent>, seq: &mut u64, cell: &mut Vec<Injected>) {
    let Some(last) = cell.last() else { return };
    let attack = ObservedAttack {
        slot: last.attack.slot,
        pitch: last.attack.pitch,
        t_us: last.attack.t_us + 900,
        velocity: 111,
    };
    let offset_us = last.offset_us + 900;
    push_attack(events, seq, &attack);
    cell.push(Injected { attack, offset_us });
}

/// Build the transport stream for `cells` at exact slot times plus a known
/// sub-window offset, and the matching per-cell expected observations.
///
/// The first attack of every cell carries no offset, so the elastic cell opens
/// exactly there and `origin_us` is that first attack's timestamp. The last
/// attack of the first cell is repeated to prove duplicates are recorded.
fn schedule(cells: &[Cell], slot_us: u64) -> (Vec<TransportEvent>, Vec<Vec<Injected>>) {
    let mut events = Vec::new();
    let mut injected = Vec::with_capacity(cells.len());
    let mut seq = 0u64;

    for (ci, cell) in cells.iter().enumerate() {
        let base = T0 + ci as u64 * cell_us(slot_us);
        let mut cell_injected = Vec::new();
        for (ordinal, onset) in cell.onsets().onsets().iter().enumerate() {
            let offset_us = if ordinal == 0 {
                0
            } else {
                1_000 + ordinal as i64 * 700
            };
            let attack = ObservedAttack {
                slot: onset.slot.0,
                pitch: onset.pitch.get(),
                t_us: base + u64::from(onset.slot.0) * slot_us + offset_us as u64,
                velocity: 50 + (ordinal as u8 % 8) * 5,
            };
            push_attack(&mut events, &mut seq, &attack);
            cell_injected.push(Injected { attack, offset_us });
        }
        if ci == 0 {
            duplicate_last(&mut events, &mut seq, &mut cell_injected);
        }
        injected.push(cell_injected);
    }
    (events, injected)
}

struct AcceptedRun {
    effects: Vec<EngineEffect>,
    cells: Vec<Cell>,
    injected: Vec<Vec<Injected>>,
    slot_us: u64,
}

fn run_accepted() -> AcceptedRun {
    let lex = lexicon();
    let codec = Codec::new(lex.clone()).unwrap();
    let (body, _phase) = codec.encode_body(TARGET, 0).unwrap();
    assert!(!body.is_empty(), "target must encode to cells");
    let cells = Carrier::new(CarrierKind::R3)
        .cells_from_digits(&body)
        .unwrap();

    let mut engine = Engine::new(EngineConfig::elastic(CarrierKind::R3, BPM), lex).unwrap();
    let slot_us = engine.slot_us();
    let (events, injected) = schedule(&cells, slot_us);

    let mut effects = engine.start(Micros(T0), SourceCaps::qwerty());
    for ev in events {
        effects.extend(engine.step(ev));
    }
    let close = T0 + cells.len() as u64 * cell_us(slot_us) + engine.config().clock_window_us + 1;
    effects.extend(engine.tick(Micros(close)));
    assert_eq!(engine.state(), EngineState::AwaitCell);
    AcceptedRun {
        effects,
        cells,
        injected,
        slot_us,
    }
}

fn accepted_cells(effects: &[EngineEffect]) -> Vec<u64> {
    effects
        .iter()
        .filter_map(|e| match e {
            EngineEffect::CellAccepted { cell, .. } => Some(*cell),
            _ => None,
        })
        .collect()
}

fn observations(effects: &[EngineEffect]) -> Vec<&CellObservation> {
    effects
        .iter()
        .filter_map(|e| match e {
            EngineEffect::CellObservation(obs) => Some(obs),
            _ => None,
        })
        .collect()
}

fn assert_cell_matches(
    i: usize,
    obs: &CellObservation,
    accepted: u64,
    cell: &Cell,
    injected: &[Injected],
    slot_us: u64,
) {
    let origin = T0 + i as u64 * cell_us(slot_us);
    assert_eq!(obs.cell, accepted);
    assert_eq!(obs.cell, i as u64);
    assert_eq!(obs.phase, cell.phase);
    assert_eq!(obs.digit, cell.digit);
    assert_eq!(obs.expected, cell.onsets());
    assert_eq!(obs.slot_us, slot_us);
    assert_eq!(obs.origin_us, origin);
    assert_eq!(obs.caps, SourceCaps::qwerty());
    assert!(obs.caps.synthetic, "QWERTY input is synthetic by contract");

    let expected: Vec<ObservedAttack> = injected.iter().map(|x| x.attack.clone()).collect();
    assert_eq!(obs.observed, expected, "cell {i} attack stream");
    assert_eq!(
        obs.origin_us, expected[0].t_us,
        "cell {i} origin is its first attack"
    );
    for (attack, injected) in obs.observed.iter().zip(injected) {
        let nominal = obs.origin_us + u64::from(attack.slot) * obs.slot_us;
        let residual = attack.t_us as i64 - nominal as i64;
        assert_eq!(residual, injected.offset_us, "cell {i} slot residual");
    }
}

fn assert_duplicate_recorded(obs: &CellObservation, injected: &[Injected]) {
    let duplicate = &injected[injected.len() - 1].attack;
    let repeats = obs
        .observed
        .iter()
        .filter(|a| a.slot == duplicate.slot && a.pitch == duplicate.pitch)
        .count();
    assert_eq!(repeats, 2, "a duplicate attack appears twice, not once");
}

/// Every `CellAccepted` must be immediately preceded by its observation.
fn assert_observation_precedes_acceptance(effects: &[EngineEffect]) {
    for (i, effect) in effects.iter().enumerate() {
        if let EngineEffect::CellAccepted { cell, .. } = effect {
            match effects.get(i.wrapping_sub(1)) {
                Some(EngineEffect::CellObservation(obs)) => assert_eq!(obs.cell, *cell),
                other => panic!("CellAccepted at {i} preceded by {other:?}"),
            }
        }
    }
}

#[test]
fn accepted_cells_emit_exact_measured_observations() {
    let run = run_accepted();
    let accepted = accepted_cells(&run.effects);
    let observations = observations(&run.effects);

    assert_eq!(
        accepted.len(),
        run.cells.len(),
        "every encoded cell is accepted"
    );
    assert_eq!(
        observations.len(),
        accepted.len(),
        "exactly one observation per accepted cell"
    );
    assert!(!run
        .effects
        .iter()
        .any(|e| matches!(e, EngineEffect::CellRejected { .. })));

    for (i, obs) in observations.iter().enumerate() {
        assert_cell_matches(
            i,
            obs,
            accepted[i],
            &run.cells[i],
            &run.injected[i],
            run.slot_us,
        );
    }
    assert_observation_precedes_acceptance(&run.effects);
    assert_duplicate_recorded(observations[0], &run.injected[0]);
}

#[test]
fn rejected_cell_emits_no_observation() {
    let mut engine = engine();
    let slot_us = engine.slot_us();
    let window = engine.config().clock_window_us;

    let mut effects = engine.start(Micros(T0), SourceCaps::qwerty());
    effects.extend(engine.step(event(T0, 0, 21, 72, true)));
    effects.extend(engine.step(event(T0 + 1, 1, 21, 0, false)));
    effects.extend(engine.tick(Micros(T0 + cell_us(slot_us) + window + 1)));

    assert_eq!(engine.state(), EngineState::Recovery);
    assert!(effects
        .iter()
        .any(|e| matches!(e, EngineEffect::CellRejected { .. })));
    assert!(!effects
        .iter()
        .any(|e| matches!(e, EngineEffect::CellObservation(_))));
    assert!(!effects
        .iter()
        .any(|e| matches!(e, EngineEffect::Text { .. })));
}

#[test]
fn observations_do_not_change_text() {
    let run = run_accepted();

    let with_observations = effects_to_text(&run.effects);
    assert_eq!(with_observations, TARGET);

    let without_observations: Vec<EngineEffect> = run
        .effects
        .iter()
        .filter(|e| !matches!(e, EngineEffect::CellObservation(_)))
        .cloned()
        .collect();
    assert_eq!(effects_to_text(&without_observations), with_observations);

    let mut doc = Document::new();
    for effect in &without_observations {
        if let EngineEffect::Text { action, .. } = effect {
            doc.apply(action.clone())
                .expect("editor accepts engine text");
        }
    }
    assert_eq!(doc.text(), TARGET);
}

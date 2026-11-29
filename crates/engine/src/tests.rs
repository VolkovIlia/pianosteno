use super::*;
use pianosteno_carrier::CarrierKind;
use pianosteno_midi_io::TransportEvent;
use pianosteno_model::{Action, Micros, MidiMessage, Pitch, SourceCaps};
use pianosteno_stenocode::Lexicon;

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

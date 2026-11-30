//! Unit tests kept out of the production files (size budget).

use super::*;
use pianosteno_carrier::{Carrier, CarrierKind};
use pianosteno_model::{Digit, Phase};

fn cell() -> Cell {
    Carrier::new(CarrierKind::R3)
        .cell(Phase(0), Digit(0))
        .unwrap()
        .clone()
}

fn ctx<'a>(expected: Option<&'a Cell>) -> StaffContext<'a> {
    StaffContext {
        score: None,
        expected,
        cell_index: 0,
        active_slot: Some(0),
        show_fingers: true,
    }
}

#[test]
fn every_midi_pitch_maps_without_panic_and_non_decreasing() {
    let mut last = i32::MIN;
    for p in 21..=108u8 {
        let s = diatonic_step(p);
        assert!(s >= last, "pitch {p} step {s} after {last}");
        last = s;
    }
    assert_eq!(diatonic_step(60), 4 * 7);
    assert_eq!(diatonic_step(61), 4 * 7);
    assert_eq!(diatonic_step(62), 4 * 7 + 1);
    assert_eq!(diatonic_step(12), 0);
}

#[test]
fn expected_cell_places_both_hands_on_their_staves() {
    let c = cell();
    let notes = staff_notes(&ctx(Some(&c)));
    assert!(notes.iter().any(|n| n.hand == Hand::Right));
    assert!(notes.iter().any(|n| n.hand == Hand::Left));
    let rh = notes.iter().find(|n| n.hand == Hand::Right).unwrap();
    let lh = notes.iter().find(|n| n.hand == Hand::Left).unwrap();
    assert!(
        diatonic_step(rh.pitch) >= 4 * 7,
        "C4 sits one ledger below the treble staff"
    );
    assert!(diatonic_step(lh.pitch) < 4 * 7);
    assert_eq!(lh.finger, Some(5));
}

#[test]
fn text_alternative_names_notes_and_fingers() {
    let c = cell();
    let text = staff_text_alternative(&ctx(Some(&c)));
    assert!(text.starts_with("Ноты: "));
    assert!(text.contains("ЛР До3 (5)"), "{text}");
    assert!(text.contains("ПР "), "{text}");
}

#[test]
fn empty_cell_reports_a_rest() {
    let text = staff_text_alternative(&ctx(None));
    assert!(text.contains("пауза"));
}

#[test]
fn expected_notes_carry_finger_proposals_and_performed_notes_keep_theirs() {
    let c = cell();
    let notes = staff_notes(&ctx(Some(&c)));
    assert!(notes.iter().all(|n| n.finger.is_some()));
    let score = Score {
        schema_version: 1,
        profile_id: pianosteno_model::ProfileId::new("R3"),
        key: Key::C,
        meter: pianosteno_model::Meter::new(3, 4).unwrap(),
        bpm: 72,
        slots_per_cell: 6,
        notes: vec![pianosteno_model::ScoreNote::new(
            60,
            0,
            1,
            Hand::Right,
            pianosteno_model::Voice::Upper,
            pianosteno_model::NoteRole::ChordTone,
        )
        .unwrap()
        .with_finger(Finger::new(2).unwrap())],
    };
    let performed = staff_notes(&StaffContext {
        score: Some(&score),
        expected: None,
        cell_index: 0,
        active_slot: None,
        show_fingers: true,
    });
    assert_eq!(performed.len(), 1);
    assert_eq!(performed[0].finger, Some(2));
    assert!(!performed[0].expected);
}

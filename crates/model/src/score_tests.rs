use super::*;

#[test]
fn finger_range() {
    assert!(Finger::new(1).is_ok());
    assert!(Finger::new(5).is_ok());
    assert!(Finger::new(0).is_err());
    assert!(Finger::new(6).is_err());
}

#[test]
fn score_basic_validation() {
    let s = Score {
        schema_version: 1,
        profile_id: ProfileId::new("test"),
        key: Key::C,
        meter: Meter {
            beats: 2,
            beat_type: 4,
        },
        bpm: 72,
        slots_per_cell: 4,
        notes: vec![
            ScoreNote::new(60, 0, 1, Hand::Right, Voice::Upper, NoteRole::ChordTone).unwrap(),
        ],
    };
    s.validate_basic().unwrap();
    assert_eq!(s.cell_count(), 1);
}

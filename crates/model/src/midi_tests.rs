use super::*;

#[test]
fn note_on_zero_is_note_off() {
    let m = parse_channel_message(0x90, &[60, 0]).unwrap();
    assert!(matches!(m, MidiMessage::NoteOff { key, .. } if key.get() == 60));
}

#[test]
fn lifecycle_rejects_repeated_attack() {
    let mut l = Lifecycle::new();
    let on = parse_channel_message(0x90, &[60, 80]).unwrap();
    let off = parse_channel_message(0x80, &[60, 0]).unwrap();
    assert!(matches!(l.apply(0, on), LifecycleOutcome::Attack { .. }));
    assert!(matches!(l.apply(0, on), LifecycleOutcome::Reset { .. }));
    assert_eq!(l.sounding_count(), 1);
    assert!(matches!(l.apply(0, off), LifecycleOutcome::Release { .. }));
    assert_eq!(l.sounding_count(), 0);
    assert!(matches!(l.apply(0, off), LifecycleOutcome::Release { .. }));
    assert_eq!(l.faults().len(), 2);
}

#[test]
fn all_notes_off_clears_channel() {
    let mut l = Lifecycle::new();
    l.apply(0, parse_channel_message(0x90, &[60, 80]).unwrap());
    l.apply(0, parse_channel_message(0x90, &[64, 80]).unwrap());
    let cc = parse_channel_message(0xB0, &[123, 0]).unwrap();
    assert!(matches!(l.apply(0, cc), LifecycleOutcome::Reset { .. }));
    assert_eq!(l.sounding_count(), 0);
}

#[test]
fn pitch_names_are_correct() {
    assert_eq!(Pitch::new(60).unwrap().name(), "C4");
    assert_eq!(Pitch::new(69).unwrap().name(), "A4");
    assert_eq!(Pitch::new(21).unwrap().name(), "A0");
}

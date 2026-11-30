use super::*;

#[test]
fn mapping_is_layout_independent_and_two_octaves() {
    assert_eq!(QwertyKey::from_char('z'), QwertyKey::Lower(0));
    assert_eq!(QwertyKey::from_char('Z'), QwertyKey::Lower(0));
    assert_eq!(QwertyKey::from_char('q'), QwertyKey::Upper(0));
    assert_eq!(QwertyKey::from_char('u'), QwertyKey::Upper(11));
}

#[test]
fn auto_repeat_does_not_duplicate_attack() {
    let mut s = QwertySource::new();
    let a = s.key_down(QwertyKey::Lower(0));
    assert!(matches!(a, QwertyEvent::NoteOn { pitch, .. } if pitch.get() == 48));
    let b = s.key_down(QwertyKey::Lower(0));
    assert!(matches!(b, QwertyEvent::AutoRepeatIgnored { .. }));
    assert_eq!(s.held_count(), 1);
    assert!(matches!(
        s.key_up(QwertyKey::Lower(0)),
        QwertyEvent::NoteOff { .. }
    ));
    assert_eq!(s.held_count(), 0);
}

#[test]
fn octave_shift_blocked_while_holding() {
    let mut s = QwertySource::new();
    s.key_down(QwertyKey::Lower(0));
    assert!(matches!(
        s.key_down(QwertyKey::OctaveUp),
        QwertyEvent::OctaveChangeBlocked { .. }
    ));
    s.key_up(QwertyKey::Lower(0));
    assert!(matches!(
        s.key_down(QwertyKey::OctaveUp),
        QwertyEvent::OctaveChanged { octave: 1 }
    ));
}

#[test]
fn focus_loss_releases_all() {
    let mut s = QwertySource::new();
    s.key_down(QwertyKey::Lower(0));
    s.key_down(QwertyKey::Lower(4));
    let ev = s.focus_lost();
    assert!(matches!(ev, QwertyEvent::FocusLost { ref released } if released.len() == 2));
    assert_eq!(s.held_count(), 0);
    assert!(!s.pedal());
}

#[test]
fn velocity_is_simulated_not_hardware() {
    let s = QwertySource::new();
    assert!(s.caps().synthetic);
    assert!(!s.caps().hardware_velocity);
    assert!(!s.caps().finger_observation);
}

#[test]
fn physical_mapping_table_is_complete() {
    // Lower row: 12 chromatic keys from C3.
    for (i, c) in "zsxdcvgbhnjm".chars().enumerate() {
        let key = QwertyKey::Lower(i as u8);
        assert_eq!(QwertyKey::from_char(c), key, "lower {c}");
        assert_eq!(
            QwertyKey::from_char(c.to_ascii_uppercase()),
            key,
            "uppercase must be the same physical key: {c}"
        );
    }
    // Upper row: the next 12 chromatic keys.
    for (i, c) in "q2w3er5t6y7u".chars().enumerate() {
        let key = QwertyKey::Upper(i as u8);
        assert_eq!(QwertyKey::from_char(c), key, "upper {c}");
        assert_eq!(
            QwertyKey::from_char(c.to_ascii_uppercase()),
            key,
            "upper {c}"
        );
    }
    assert_eq!(QwertyKey::from_char('['), QwertyKey::OctaveDown);
    assert_eq!(QwertyKey::from_char(']'), QwertyKey::OctaveUp);
    assert_eq!(QwertyKey::from_char(' '), QwertyKey::Pedal);
    for unknown in ['!', '1', '0', 'p', ',', '\t'] {
        assert_eq!(
            QwertyKey::from_char(unknown),
            QwertyKey::Unknown,
            "{unknown:?} is not a piano key"
        );
    }
}

#[test]
fn two_octaves_are_contiguous_semitones() {
    let mut s = QwertySource::new();
    let base = s.base_pitch();
    for semitone in 0..24u8 {
        let key = if semitone < 12 {
            QwertyKey::Lower(semitone)
        } else {
            QwertyKey::Upper(semitone - 12)
        };
        let ev = s.key_down(key);
        assert!(
            matches!(ev, QwertyEvent::NoteOn { pitch, .. } if pitch.get() == (base + i16::from(semitone)) as u8),
            "semitone {semitone}"
        );
        s.key_up(key);
    }
    assert_eq!(s.held_count(), 0);
}

#[test]
fn octave_bounds_are_clamped() {
    let mut s = QwertySource::new();
    for _ in 0..10 {
        s.key_down(QwertyKey::OctaveUp);
    }
    assert_eq!(s.octave(), 4);
    for _ in 0..20 {
        s.key_down(QwertyKey::OctaveDown);
    }
    assert_eq!(s.octave(), -4);
}

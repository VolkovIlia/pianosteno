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

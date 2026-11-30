//! U2 regression: arming the external sink must release held notes while the
//! local sink is still open, then freeze local input.

use pianosteno_desktop::test_support::Harness;

#[test]
fn arming_releases_held_notes_before_the_local_sink_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path().to_path_buf());
    assert!(h.prepare_lesson(0));
    h.hold_qwerty('q');
    assert_eq!(h.held_keys(), 1);
    h.set_system_armed(true);
    h.settle();
    assert_eq!(h.held_keys(), 0, "no key stays held across the switch");
    assert!(
        h.note_offs(60) >= 1,
        "the note-off must reach the engine before local input is gated"
    );
    h.set_system_armed(false);
    assert!(!h.system_armed(), "disarm restores local input");
}

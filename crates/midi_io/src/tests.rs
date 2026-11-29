use super::*;

#[test]
fn qwerty_source_info_marks_synthetic_capabilities() {
    let s = QwertySource::new();
    let info = s.info();
    assert_eq!(info.kind, SourceKind::Qwerty);
    assert!(info.caps.synthetic);
    assert!(!info.caps.hardware_velocity);
}

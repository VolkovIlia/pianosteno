use super::*;

#[test]
fn reference_profiles_validate() {
    p2_spec().validate().unwrap();
    r3_spec().validate().unwrap();
}

#[test]
fn slot_duration_is_integer() {
    let s = r3_spec();
    // 3 beats / 6 slots at 72 bpm = one eighth = 416666.67us -> 416666
    assert_eq!(s.slot_us(72).unwrap(), 416_666);
}

#[test]
fn bad_meter_is_rejected() {
    assert!(Meter::new(0, 4).is_err());
    assert!(Meter::new(2, 3).is_err());
}

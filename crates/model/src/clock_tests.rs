use super::*;

#[test]
fn manual_clock_has_no_wall_time() {
    let mut c = ManualClock::new();
    assert_eq!(c.now_us(), Micros::ZERO);
    c.advance(Micros(250_000));
    assert_eq!(c.now_us().0, 250_000);
}

#[test]
fn tempo_conversion_roundtrips() {
    let us = beats_to_us(1.0, 120.0).unwrap();
    assert_eq!(us.0, 500_000);
    assert!((us_to_beats(us, 120.0).unwrap() - 1.0).abs() < 1e-9);
    assert!(beats_to_us(1.0, 0.0).is_none());
}

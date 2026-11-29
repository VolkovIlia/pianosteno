use super::*;

#[test]
fn pitch_is_range_checked() {
    assert!(Pitch::new(0).is_ok());
    assert!(Pitch::new(127).is_ok());
    assert!(Pitch::new(128).is_err());
}

#[test]
fn content_hash_roundtrip() {
    let h = ContentHash::of(&b"pianosteno"[..]);
    let s = h.to_hex();
    assert_eq!(ContentHash::parse_hex(&s).unwrap(), h);
    assert_eq!(s.len(), 64);
}

#[test]
fn digit_hex_roundtrip() {
    for d in 0..16 {
        let digit = Digit::new(d).unwrap();
        assert_eq!(Digit::from_hex(digit.to_hex()), Some(digit));
    }
    assert_eq!(Digit::from_hex('G'), None);
}

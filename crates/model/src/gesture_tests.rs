use super::*;

#[test]
fn signature_order_is_canonical() {
    let a = GestureSignature::new(vec![
        QuantizedOnset::new(1, 64).unwrap(),
        QuantizedOnset::new(0, 48).unwrap(),
        QuantizedOnset::new(1, 60).unwrap(),
    ]);
    let b = GestureSignature::new(vec![
        QuantizedOnset::new(1, 60).unwrap(),
        QuantizedOnset::new(0, 48).unwrap(),
        QuantizedOnset::new(1, 64).unwrap(),
    ]);
    assert_eq!(a, b);
    assert_eq!(a.canonical_bytes(), b.canonical_bytes());
}

#[test]
fn duplicates_are_preserved() {
    let a = GestureSignature::new(vec![
        QuantizedOnset::new(0, 60).unwrap(),
        QuantizedOnset::new(0, 60).unwrap(),
    ]);
    assert_eq!(a.len(), 2);
}

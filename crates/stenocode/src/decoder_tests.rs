use super::*;
use crate::codec::Codec;
use crate::lexicon::{parse_frequency_tsv, Lexicon};

fn codec() -> Codec {
    let rows = parse_frequency_tsv("я 10\nне 9\nчто 8\nв 7\nи 6\nты 5\nэто 4\nна 3\nс 2\nон 1\n");
    Codec::new(Lexicon::reference_from_rows(&rows).unwrap()).unwrap()
}

#[test]
fn incremental_token_waits_for_all_digits() {
    let c = codec();
    let mut d = Decoder::new_borrowed(&c, DecodeMode::Reference);
    assert!(d.push('8').unwrap().is_empty());
    assert!(d.push('0').unwrap().is_empty()); // punctuation still needs bridge (phase 2)
    assert!(d.push('0').unwrap().is_empty());
    let ev = d.push('0').unwrap();
    assert_eq!(ev.len(), 1);
    assert!(matches!(&ev[0], DecodeEvent::Text { text, .. } if text == "."));
}

#[test]
fn f1_waits_for_full_scalar() {
    let c = codec();
    let mut d = Decoder::new_borrowed(&c, DecodeMode::Reference);
    let mut evs = Vec::new();
    for ch in "F101F600".chars() {
        evs.extend(d.push(ch).unwrap());
    }
    assert_eq!(evs.len(), 1);
    assert!(matches!(&evs[0], DecodeEvent::Text { text, .. } if text == "😀"));
    evs.extend(d.push('F').unwrap());
    evs.extend(d.push('0').unwrap());
    evs.extend(d.push('0').unwrap());
    evs.extend(d.push('0').unwrap());
    assert!(d.is_finished());
}

#[test]
fn controls_only_in_v1() {
    let c = codec();
    let mut d = Decoder::new_borrowed(&c, DecodeMode::Reference);
    assert!(d.push('F').and_then(|_| d.push('2')).is_err());
    let mut d = Decoder::new_borrowed(&c, DecodeMode::V1);
    let evs = d.push('F').unwrap();
    assert!(evs.is_empty());
    let evs = d.push('2').unwrap();
    assert!(matches!(
        &evs[0],
        DecodeEvent::Action {
            action: Action::UndoToken,
            ..
        }
    ));
}

#[test]
fn nonzero_bridge_rejected() {
    let c = codec();
    // One space token leaves phase=1. F1 "." then requires three zero
    // bridge digits; feed three ones instead.
    let mut d = Decoder::new_borrowed(&c, DecodeMode::Reference);
    let mut result = Ok(Vec::new());
    for ch in "0F100002E111".chars() {
        result = d.push(ch);
    }
    assert!(result.is_err());
}

#[test]
fn scalar_cadence_bridge_is_consumed() {
    let c = codec();
    let mut d = Decoder::new_borrowed(&c, DecodeMode::Reference);
    let mut evs = Vec::new();
    for ch in "0F100002E000".chars() {
        evs.extend(d.push(ch).unwrap());
    }
    assert!(matches!(&evs[1], DecodeEvent::Text { text, cadence_bridge: 3, .. } if text == "."));
}

use super::*;
use pianosteno_model::{Digit, GestureSignature, Phase, QuantizedOnset};

#[test]
fn p2_matches_oracle_verification_counts() {
    let c = Carrier::new(CarrierKind::P2);
    let v = c.verify().unwrap();
    assert_eq!(v.cells, 64);
    assert_eq!(v.internal_steps, 192);
    assert_eq!(v.adjacent_cell_pairs, 1024);
    assert_eq!(v.capacity_bits_per_cell, 4);
    assert_eq!(v.hamming_distance, None);
    let m = c.mutation_audit().unwrap();
    assert_eq!(m.rejected_single_note_deletions, 416);
    assert_eq!(m.rejected_single_note_insertions, 22_528);
    assert_eq!(m.rejected_same_slot_pitch_substitutions, 36_192);
    assert_eq!(m.undetected_single_note_slot_shifts, 96);
}

#[test]
fn r3_matches_oracle_verification_counts() {
    let c = Carrier::new(CarrierKind::R3);
    let v = c.verify().unwrap();
    assert_eq!(v.cells, 64);
    assert_eq!(v.internal_steps, 320);
    assert_eq!(v.adjacent_cell_pairs, 1024);
    assert_eq!(v.hamming_distance, Some(3));
    let m = c.mutation_audit().unwrap();
    assert_eq!(m.rejected_single_note_deletions, 544);
    assert_eq!(m.rejected_single_note_insertions, 33_792);
    assert_eq!(m.rejected_same_slot_pitch_substitutions, 47_328);
    assert_eq!(m.rejected_single_note_slot_shifts, 2_720);
    assert_eq!(m.undetected_single_note_slot_shifts, 0);
}

#[test]
fn every_digit_recognizes_in_every_phase() {
    for kind in [CarrierKind::P2, CarrierKind::R3] {
        let c = Carrier::new(kind);
        for p in 0..4u8 {
            for d in 0..16u8 {
                let cell = c.cell(Phase(p), Digit::new(d).unwrap()).unwrap();
                assert_eq!(
                    c.recognize(Phase(p), &cell.onsets()),
                    Some(Digit::new(d).unwrap())
                );
            }
        }
    }
}

#[test]
fn unknown_signature_is_not_guessed() {
    let c = Carrier::new(CarrierKind::R3);
    let bogus = GestureSignature::new(vec![QuantizedOnset::new(0, 21).unwrap()]);
    assert_eq!(c.recognize(Phase(0), &bogus), None);
}

#[test]
fn p2_case_phase_zero_uses_two_pairs() {
    let c = Carrier::new(CarrierKind::P2);
    // digit 0b0100 has bit2 set -> pair2 high (67), bit3 low (64)
    let cell = c.cell(Phase(0), Digit::new(0x4).unwrap()).unwrap();
    assert_eq!(cell.right, vec![60, 64, 67, 64]);
}

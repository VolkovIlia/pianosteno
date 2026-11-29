//! Cell materialization: turn one phase/digit pair into pitches and attacks.

use crate::types::{CarrierKind, Cell, PhaseDef, P2_PHASES, R3_PHASES};

pub(crate) fn materialize(kind: CarrierKind, phase: u8, digit: u8) -> Cell {
    assert!(phase < 4 && digit < 16);
    let ph = match kind {
        CarrierKind::P2 => &P2_PHASES[phase as usize],
        CarrierKind::R3 => &R3_PHASES[phase as usize],
    };
    let (right, left_attacks) = match kind {
        CarrierKind::P2 => p2_shape(ph, phase, digit),
        CarrierKind::R3 => r3_shape(ph, phase, digit),
    };
    Cell {
        phase,
        digit,
        right,
        left_attacks,
        bass: ph.bass,
    }
}

fn p2_shape(ph: &PhaseDef, phase: u8, digit: u8) -> (Vec<u8>, Vec<u8>) {
    let pair2 = if phase == 0 { (60, 67) } else { ph.pair };
    let mid = (
        pair_index(ph.pair, (digit >> 3) & 1),
        pair_index(pair2, (digit >> 2) & 1),
    );
    // Two observable LH articulation bits plus parity at bit 2.
    let mask = (digit & 3) | ((digit.count_ones() as u8 % 2) << 2);
    let mut left = vec![0u8];
    left.extend((1..=3u8).filter(|j| mask & (1 << (j - 1)) != 0));
    (vec![ph.rh_start, mid.0, mid.1, ph.rh_end], left)
}

fn r3_shape(ph: &PhaseDef, phase: u8, digit: u8) -> (Vec<u8>, Vec<u8>) {
    let bits = hamming(digit);
    let alt = if phase == 0 { (60, 67) } else { ph.pair };
    let choices = [ph.pair, alt, ph.pair, alt];
    let right = vec![
        ph.rh_start,
        pair_index(choices[0], bits[0]),
        pair_index(choices[1], bits[1]),
        pair_index(choices[2], bits[2]),
        pair_index(choices[3], bits[3]),
        ph.rh_end,
    ];
    let mut left = vec![0u8];
    for (slot, bit) in [(1u8, bits[4]), (3, bits[5]), (5, bits[6])] {
        if bit != 0 {
            left.push(slot);
        }
    }
    (right, left)
}

fn pair_index(pair: (u8, u8), bit: u8) -> u8 {
    if bit & 1 == 0 {
        pair.0
    } else {
        pair.1
    }
}

pub(crate) fn hamming(digit: u8) -> [u8; 7] {
    let a = (digit >> 3) & 1;
    let b = (digit >> 2) & 1;
    let c = (digit >> 1) & 1;
    let e = digit & 1;
    [a, b, c, e, a ^ b ^ e, a ^ c ^ e, b ^ c ^ e]
}

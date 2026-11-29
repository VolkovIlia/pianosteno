//! Reference musical carriers P2 and R3, generated algorithmically and
//! independently verified.
//!
//! P2 is the oracle's 2/4 arpeggio cell: four observed RH slots, a held bass,
//! eight data cells plus one neutral cadence. R3 is the 3/4 systematic
//! Hamming(7,4)-based cell with six slots. Both are *symbolic* profiles: the
//! certificate covers pitches, slots, chord membership, and voice-leading
//! predicates, not anatomy or aesthetics.

use pianosteno_model::{
    ContentHash, Digit, Error, GestureSignature, HarmonicFunction, Phase, Pitch, QuantizedOnset,
    Result,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

pub const LEFTEST_MIDI: u8 = 21;
pub const RIGHTEST_MIDI: u8 = 108;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CarrierKind {
    /// 2/4 four-eighth arpeggio carrier from `reference.py`.
    P2,
    /// 3/4 six-eighth Hamming(7,4,3) carrier from `robust_profile.py`.
    R3,
}

impl CarrierKind {
    pub fn profile_id(self) -> &'static str {
        match self {
            CarrierKind::P2 => "P2-C-major-v1",
            CarrierKind::R3 => "R3-C-major-v1",
        }
    }
    pub fn slots_per_cell(self) -> u8 {
        match self {
            CarrierKind::P2 => 4,
            CarrierKind::R3 => 6,
        }
    }
    pub fn beats_per_cell(self) -> u8 {
        match self {
            CarrierKind::P2 => 2,
            CarrierKind::R3 => 3,
        }
    }
}

impl fmt::Display for CarrierKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CarrierKind::P2 => f.write_str("P2"),
            CarrierKind::R3 => f.write_str("R3"),
        }
    }
}

/// One phase definition. Right-hand suggested fingers are declarative
/// pedagogy, not observed finger identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseDef {
    pub name: &'static str,
    pub function: HarmonicFunction,
    pub bass: u8,
    pub rh_start: u8,
    pub pair: (u8, u8),
    pub rh_end: u8,
    pub lh_finger: u8,
}

pub const P2_PHASES: [PhaseDef; 4] = [
    PhaseDef {
        name: "I",
        function: HarmonicFunction::Tonic,
        bass: 48,
        rh_start: 60,
        pair: (64, 67),
        rh_end: 64,
        lh_finger: 5,
    },
    PhaseDef {
        name: "IV",
        function: HarmonicFunction::Subdominant,
        bass: 53,
        rh_start: 69,
        pair: (65, 69),
        rh_end: 65,
        lh_finger: 2,
    },
    PhaseDef {
        name: "V",
        function: HarmonicFunction::Dominant,
        bass: 55,
        rh_start: 62,
        pair: (62, 67),
        rh_end: 59,
        lh_finger: 1,
    },
    PhaseDef {
        name: "I",
        function: HarmonicFunction::TonicClose,
        bass: 48,
        rh_start: 60,
        pair: (64, 67),
        rh_end: 60,
        lh_finger: 5,
    },
];
pub const R3_PHASES: [PhaseDef; 4] = P2_PHASES;

pub const P2_CHORD_PCS: [&[u8]; 4] = [&[0, 4, 7], &[5, 9, 0], &[7, 11, 2], &[0, 4, 7]];
pub const R3_CHORD_PCS: [&[u8]; 4] = P2_CHORD_PCS;

/// One fully materialized cell.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Cell {
    pub phase: u8,
    pub digit: u8,
    pub right: Vec<u8>,
    pub left_attacks: Vec<u8>,
    pub bass: u8,
}

impl Cell {
    pub fn onsets(&self) -> GestureSignature {
        let mut v: Vec<QuantizedOnset> = self
            .right
            .iter()
            .enumerate()
            .map(|(i, p)| QuantizedOnset {
                slot: pianosteno_model::Slot(i as u32),
                pitch: Pitch::new(*p).expect("carrier pitches are in range"),
            })
            .collect();
        for slot in &self.left_attacks {
            v.push(QuantizedOnset {
                slot: pianosteno_model::Slot(*slot as u32),
                pitch: Pitch::new(self.bass).expect("carrier bass is in range"),
            });
        }
        GestureSignature::new(v)
    }

    pub fn rh_notes(&self) -> impl Iterator<Item = u8> + '_ {
        self.right.iter().copied()
    }
}

/// A carrier owns its phase table and precomputed per-phase lookup.
#[derive(Debug, Clone)]
pub struct Carrier {
    kind: CarrierKind,
    phases: [PhaseDef; 4],
    chord_pcs: [&'static [u8]; 4],
    book: Vec<Vec<Cell>>,
    lookup: Vec<BTreeMap<GestureSignature, u8>>,
}

impl Carrier {
    pub fn new(kind: CarrierKind) -> Self {
        let phases = match kind {
            CarrierKind::P2 => P2_PHASES,
            CarrierKind::R3 => R3_PHASES,
        };
        let chord_pcs = match kind {
            CarrierKind::P2 => P2_CHORD_PCS,
            CarrierKind::R3 => R3_CHORD_PCS,
        };
        let book: Vec<Vec<Cell>> = (0..4)
            .map(|p| {
                (0..16)
                    .map(|d| materialize(kind, p as u8, d as u8))
                    .collect()
            })
            .collect();
        let lookup = book
            .iter()
            .map(|row| row.iter().map(|c| (c.onsets(), c.digit)).collect())
            .collect();
        let c = Carrier {
            kind,
            phases,
            chord_pcs,
            book,
            lookup,
        };
        c.assert_well_formed();
        c
    }

    fn assert_well_formed(&self) {
        for (p, row) in self.book.iter().enumerate() {
            assert_eq!(row.len(), 16, "phase {p} must have 16 cells");
            assert_eq!(
                self.lookup[p].len(),
                16,
                "phase {p} signatures must be unique"
            );
            for c in row {
                debug_assert_eq!(c.phase as usize, p);
                debug_assert_eq!(c.onsets().len(), c.right.len() + c.left_attacks.len());
            }
        }
    }

    pub fn kind(&self) -> CarrierKind {
        self.kind
    }
    pub fn phases(&self) -> &[PhaseDef; 4] {
        &self.phases
    }
    pub fn phase(&self, p: u8) -> &PhaseDef {
        &self.phases[(p as usize) % 4]
    }
    pub fn slots_per_cell(&self) -> u8 {
        self.kind.slots_per_cell()
    }
    pub fn beats_per_cell(&self) -> u8 {
        self.kind.beats_per_cell()
    }
    pub fn chord_pcs(&self, phase: u8) -> &'static [u8] {
        self.chord_pcs[(phase as usize) % 4]
    }

    pub fn cell(&self, phase: Phase, digit: Digit) -> Result<&Cell> {
        self.book
            .get(phase.index())
            .and_then(|row| row.get(digit.index()))
            .ok_or_else(|| Error::Carrier(format!("cell out of range: {phase:?}/{digit:?}")))
    }

    pub fn cells(&self) -> &[Vec<Cell>] {
        &self.book
    }

    /// Map a canonical observable signature to one digit in the given phase.
    pub fn recognize(&self, phase: Phase, signature: &GestureSignature) -> Option<Digit> {
        self.lookup
            .get(phase.index())
            .and_then(|m| m.get(signature))
            .copied()
            .and_then(|d| Digit::new(d).ok())
    }

    /// Materialize a canonical hex digit stream into cells. The stream length
    /// must be a whole number of four phases (the reference stream is always a
    /// multiple of four digits).
    pub fn cells_from_digits(&self, digits: &str) -> Result<Vec<Cell>> {
        let mut out = Vec::with_capacity(digits.len());
        for (i, ch) in digits.chars().enumerate() {
            let d = Digit::from_hex(ch)
                .ok_or_else(|| Error::Codec(format!("non-hex digit {ch:?} at {i}")))?;
            out.push(self.cell(Phase((i % 4) as u8), d)?.clone());
        }
        Ok(out)
    }

    /// Suggested finger for a pitch in a phase. Returns `None` for pitches the
    /// phase table does not cover; a caller must not invent an assignment.
    pub fn rh_finger(&self, phase: u8, pitch: u8) -> Option<u8> {
        match (self.kind, phase % 4) {
            (CarrierKind::P2, 0) => match pitch {
                60 => Some(1),
                64 => Some(3),
                67 => Some(5),
                _ => None,
            },
            (CarrierKind::P2, 1) => match pitch {
                65 => Some(3),
                69 => Some(5),
                _ => None,
            },
            (CarrierKind::P2, 2) => match pitch {
                59 => Some(1),
                62 => Some(2),
                67 => Some(5),
                _ => None,
            },
            (CarrierKind::P2, 3) => match pitch {
                60 => Some(1),
                64 => Some(3),
                67 => Some(5),
                _ => None,
            },
            (CarrierKind::R3, 0) => match pitch {
                60 => Some(1),
                64 => Some(3),
                67 => Some(5),
                _ => None,
            },
            (CarrierKind::R3, 1) => match pitch {
                65 => Some(3),
                69 => Some(5),
                _ => None,
            },
            (CarrierKind::R3, 2) => match pitch {
                59 => Some(1),
                62 => Some(2),
                67 => Some(5),
                _ => None,
            },
            (CarrierKind::R3, 3) => match pitch {
                60 => Some(1),
                64 => Some(3),
                67 => Some(5),
                _ => None,
            },
            (_, _) => None,
        }
    }

    /// Hamming bits for R3; `None` for P2.
    pub fn hamming_bits(&self, digit: u8) -> Option<[u8; 7]> {
        match self.kind {
            CarrierKind::P2 => None,
            CarrierKind::R3 => {
                let a = (digit >> 3) & 1;
                let b = (digit >> 2) & 1;
                let c = (digit >> 1) & 1;
                let e = digit & 1;
                Some([a, b, c, e, a ^ b ^ e, a ^ c ^ e, b ^ c ^ e])
            }
        }
    }

    /// Structural and musical certificate. All predicates are exhaustively
    /// checked over the finite 4x16 graph.
    pub fn verify(&self) -> Result<CarrierVerification> {
        let mut internal_steps = 0u64;
        let mut adjacent_pairs = 0u64;
        let mut cells_checked = 0u64;
        for p in 0..4u8 {
            let row = &self.book[p as usize];
            if row.len() != 16 {
                return Err(Error::Carrier(format!("phase {p} has {} cells", row.len())));
            }
            if self.lookup[p as usize].len() != 16 {
                return Err(Error::Carrier(format!(
                    "phase {p} has duplicate observable signatures"
                )));
            }
            let chord = self.chord_pcs[p as usize];
            let phase = &self.phases[p as usize];
            for c in row {
                cells_checked += 1;
                if c.digit >= 16 || c.phase != p {
                    return Err(Error::Carrier("cell identity mismatch".into()));
                }
                if c.left_attacks.first() != Some(&0) {
                    return Err(Error::Carrier(format!(
                        "cell {p}/{} lacks initial bass attack",
                        c.digit
                    )));
                }
                if c.left_attacks.windows(2).any(|w| w[0] >= w[1]) {
                    return Err(Error::Carrier(format!(
                        "cell {p}/{} left attacks not strictly increasing",
                        c.digit
                    )));
                }
                if c.left_attacks.last().copied().unwrap_or(0) >= self.slots_per_cell() {
                    return Err(Error::Carrier("left attack outside cell".into()));
                }
                if !(21..=108).contains(&c.bass) {
                    return Err(Error::InvalidPitch(c.bass));
                }
                let min_rh = *c
                    .right
                    .iter()
                    .min()
                    .ok_or_else(|| Error::Carrier("empty RH".into()))?;
                let max_rh = *c.right.iter().max().unwrap();
                if !(c.bass < min_rh && max_rh <= 108) {
                    return Err(Error::Carrier(format!(
                        "cell {p}/{} hand crossing or range: bass {} rh {}..{}",
                        c.digit, c.bass, min_rh, max_rh
                    )));
                }
                if max_rh - min_rh > 9 {
                    return Err(Error::Carrier(format!(
                        "cell {p}/{} RH span {} exceeds 9 semitones",
                        c.digit,
                        max_rh - min_rh
                    )));
                }
                for n in c.right.iter().chain(std::iter::once(&c.bass)) {
                    if !chord.contains(&(n % 12)) {
                        return Err(Error::Carrier(format!(
                            "cell {p}/{} pitch {n} outside chord {:?}",
                            c.digit, chord
                        )));
                    }
                }
                if phase.bass != c.bass {
                    return Err(Error::Carrier("bass does not match phase".into()));
                }
                if self.rh_finger(p, min_rh).is_none()
                    || self.rh_finger(p, max_rh).is_none()
                    || c.right.iter().any(|n| self.rh_finger(p, *n).is_none())
                {
                    return Err(Error::Carrier(format!(
                        "cell {p}/{} has a pitch without a declared finger",
                        c.digit
                    )));
                }
                for w in c.right.windows(2) {
                    check_step((c.bass, w[0]), (c.bass, w[1]))
                        .map_err(|e| Error::Carrier(e.to_string()))?;
                    internal_steps += 1;
                }
                for q in &self.book[((p + 1) % 4) as usize] {
                    check_step((c.bass, *c.right.last().unwrap()), (q.bass, q.right[0]))
                        .map_err(|e| Error::Carrier(e.to_string()))?;
                    adjacent_pairs += 1;
                }
            }
        }
        let hamming_distance = if self.kind == CarrierKind::R3 {
            let mut min = 7u8;
            for i in 0u8..16 {
                for j in (i + 1)..16 {
                    let a = self.hamming_bits(i).unwrap();
                    let b = self.hamming_bits(j).unwrap();
                    let d = a.iter().zip(b.iter()).filter(|(x, y)| x != y).count() as u8;
                    min = min.min(d);
                }
            }
            Some(min)
        } else {
            None
        };
        let report = CarrierVerification {
            kind: self.kind,
            cells: cells_checked,
            unique_per_phase: 16,
            internal_steps,
            adjacent_cell_pairs: adjacent_pairs,
            capacity_bits_per_cell: 4,
            capacity_bits_per_beat: 4.0 / self.beats_per_cell() as f64,
            beats_per_cell: self.beats_per_cell(),
            hamming_distance,
            qualification:
                "symbolic C-major finite graph; no anatomical, timing, or aesthetic validation"
                    .into(),
        };
        Ok(report)
    }

    /// Exhaustive single-edit audit over the declared mutation model. The
    /// counts are evidence, not a completeness claim over human performance.
    pub fn mutation_audit(&self) -> Result<MutationAudit> {
        let mut rejected_del = 0u64;
        let mut rejected_add = 0u64;
        let mut rejected_sub = 0u64;
        let mut rejected_shift = 0u64;
        let mut undetected_shift = 0u64;
        let slots = self.slots_per_cell() as u32;
        for p in 0..4usize {
            for c in &self.book[p] {
                let mut onsets: Vec<(u32, u8)> = c
                    .right
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (i as u32, *n))
                    .collect();
                onsets.extend(c.left_attacks.iter().map(|s| (*s as u32, c.bass)));
                onsets.sort_unstable();
                debug_assert_eq!(
                    GestureSignature::new(
                        onsets
                            .iter()
                            .map(|(s, n)| QuantizedOnset {
                                slot: pianosteno_model::Slot(*s),
                                pitch: Pitch::new(*n).unwrap(),
                            })
                            .collect()
                    ),
                    c.onsets()
                );
                for (i, &(slot, pitch)) in onsets.iter().enumerate() {
                    let rem: Vec<(u32, u8)> = onsets
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != i)
                        .map(|(_, v)| *v)
                        .collect();
                    if !self.contains_signature(p, &rem) {
                        rejected_del += 1;
                    }
                    for replacement in LEFTEST_MIDI..=RIGHTEST_MIDI {
                        if replacement == pitch {
                            continue;
                        }
                        let mut v = rem.clone();
                        v.push((slot, replacement));
                        v.sort_unstable();
                        if !self.contains_signature(p, &v) {
                            rejected_sub += 1;
                        }
                    }
                    for other in 0..slots {
                        if other == slot {
                            continue;
                        }
                        let mut v = rem.clone();
                        v.push((other, pitch));
                        v.sort_unstable();
                        if self.contains_signature(p, &v) {
                            undetected_shift += 1;
                        } else {
                            rejected_shift += 1;
                        }
                    }
                }
                for slot in 0..slots {
                    for pitch in LEFTEST_MIDI..=RIGHTEST_MIDI {
                        let mut v = onsets.clone();
                        v.push((slot, pitch));
                        v.sort_unstable();
                        if !self.contains_signature(p, &v) {
                            rejected_add += 1;
                        }
                    }
                }
            }
        }
        Ok(MutationAudit {
            rejected_single_note_deletions: rejected_del,
            rejected_single_note_insertions: rejected_add,
            rejected_same_slot_pitch_substitutions: rejected_sub,
            rejected_single_note_slot_shifts: rejected_shift,
            undetected_single_note_slot_shifts: undetected_shift,
        })
    }

    fn contains_signature(&self, phase: usize, onsets: &[(u32, u8)]) -> bool {
        let sig = GestureSignature::new(
            onsets
                .iter()
                .map(|(s, n)| QuantizedOnset {
                    slot: pianosteno_model::Slot(*s),
                    pitch: Pitch::new(*n).expect("audit pitches are valid MIDI"),
                })
                .collect(),
        );
        self.lookup[phase].contains_key(&sig)
    }

    /// Deterministic content hash of the canonical profile graph.
    pub fn content_hash(&self) -> Result<ContentHash> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&[self.kind as u8]);
        for row in &self.book {
            for c in row {
                bytes.push(c.phase);
                bytes.push(c.digit);
                bytes.push(c.bass);
                bytes.push(c.right.len() as u8);
                bytes.extend_from_slice(&c.right);
                bytes.push(c.left_attacks.len() as u8);
                bytes.extend_from_slice(&c.left_attacks);
            }
        }
        Ok(ContentHash::of(&bytes))
    }
}

fn materialize(kind: CarrierKind, phase: u8, digit: u8) -> Cell {
    assert!(phase < 4 && digit < 16);
    let ph = match kind {
        CarrierKind::P2 => &P2_PHASES[phase as usize],
        CarrierKind::R3 => &R3_PHASES[phase as usize],
    };
    let (right, left_attacks) = match kind {
        CarrierKind::P2 => {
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
        CarrierKind::R3 => {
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
    };
    Cell {
        phase,
        digit,
        right,
        left_attacks,
        bass: ph.bass,
    }
}

fn pair_index(pair: (u8, u8), bit: u8) -> u8 {
    if bit & 1 == 0 {
        pair.0
    } else {
        pair.1
    }
}

fn hamming(digit: u8) -> [u8; 7] {
    let a = (digit >> 3) & 1;
    let b = (digit >> 2) & 1;
    let c = (digit >> 1) & 1;
    let e = digit & 1;
    [a, b, c, e, a ^ b ^ e, a ^ c ^ e, b ^ c ^ e]
}

/// Voice-leading predicate used by the reference certificate.
///
/// `a=(bass, previous RH tone)`, `b=(bass, next RH tone)` for one hand. This is
/// a deliberately conservative two-voice textbook rule, not four-part SATB.
pub fn check_step(a: (u8, u8), b: (u8, u8)) -> Result<()> {
    let (l, r) = a;
    let (l2, r2) = b;
    if !(l < r && l2 < r2) {
        return Err(Error::Carrier(format!(
            "voice ordering violated: {a:?} -> {b:?}"
        )));
    }
    if (r2 as i16 - r as i16).abs() > 8 || (l2 as i16 - l as i16).abs() > 7 {
        return Err(Error::Carrier(format!("leap too large: {a:?} -> {b:?}")));
    }
    let similar = (l2 as i16 - l as i16) * (r2 as i16 - r as i16) > 0;
    let perfect = matches!((r2 as i16 - l2 as i16).rem_euclid(12), 0 | 7);
    if similar && perfect {
        return Err(Error::Carrier(format!(
            "similar motion into perfect interval: {a:?} -> {b:?}"
        )));
    }
    if r % 12 == 11 && r2 as i16 - r as i16 != 1 {
        return Err(Error::Carrier(format!(
            "leading tone did not resolve up: {a:?} -> {b:?}"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CarrierVerification {
    pub kind: CarrierKind,
    pub cells: u64,
    pub unique_per_phase: u64,
    pub internal_steps: u64,
    pub adjacent_cell_pairs: u64,
    pub capacity_bits_per_cell: u32,
    pub capacity_bits_per_beat: f64,
    pub beats_per_cell: u8,
    pub hamming_distance: Option<u8>,
    pub qualification: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutationAudit {
    pub rejected_single_note_deletions: u64,
    pub rejected_single_note_insertions: u64,
    pub rejected_same_slot_pitch_substitutions: u64,
    pub rejected_single_note_slot_shifts: u64,
    pub undetected_single_note_slot_shifts: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

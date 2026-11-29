//! Carrier data model: phase tables, materialized cells, and the carrier
//! itself with its recognition/access surface.

use crate::fingers;
use crate::materialize::{hamming, materialize};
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
    pub(crate) kind: CarrierKind,
    pub(crate) phases: [PhaseDef; 4],
    pub(crate) chord_pcs: [&'static [u8]; 4],
    pub(crate) book: Vec<Vec<Cell>>,
    pub(crate) lookup: Vec<BTreeMap<GestureSignature, u8>>,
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
        fingers::rh_finger(phase, pitch)
    }

    /// Hamming bits for R3; `None` for P2.
    pub fn hamming_bits(&self, digit: u8) -> Option<[u8; 7]> {
        match self.kind {
            CarrierKind::P2 => None,
            CarrierKind::R3 => Some(hamming(digit)),
        }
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

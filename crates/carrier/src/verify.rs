//! Structural and musical certificate for a carrier.

use crate::types::{Carrier, CarrierKind, Cell};
use pianosteno_model::{Error, Result};
use serde::{Deserialize, Serialize};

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

impl Carrier {
    /// Structural and musical certificate. All predicates are exhaustively
    /// checked over the finite 4x16 graph.
    pub fn verify(&self) -> Result<CarrierVerification> {
        let cells = self.verify_structure()?;
        let (internal_steps, adjacent_cell_pairs) = self.verify_musical()?;
        Ok(self.summary(cells, internal_steps, adjacent_cell_pairs))
    }

    /// Per-phase population plus every per-cell structural invariant.
    fn verify_structure(&self) -> Result<u64> {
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
                let (min_rh, max_rh) = self.check_cell_shape(p, c)?;
                self.check_cell_harmony(p, c, chord, min_rh, max_rh, phase.bass)?;
            }
        }
        Ok(cells_checked)
    }

    /// Identity, attack ordering, ranges, and hand separation of one cell.
    fn check_cell_shape(&self, p: u8, c: &Cell) -> Result<(u8, u8)> {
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
        Ok((min_rh, max_rh))
    }

    /// Chord membership, phase bass agreement, and declarative finger coverage.
    fn check_cell_harmony(
        &self,
        p: u8,
        c: &Cell,
        chord: &[u8],
        min_rh: u8,
        max_rh: u8,
        phase_bass: u8,
    ) -> Result<()> {
        for n in c.right.iter().chain(std::iter::once(&c.bass)) {
            if !chord.contains(&(n % 12)) {
                return Err(Error::Carrier(format!(
                    "cell {p}/{} pitch {n} outside chord {:?}",
                    c.digit, chord
                )));
            }
        }
        if phase_bass != c.bass {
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
        Ok(())
    }

    /// Count every internal and cross-phase voice-leading step.
    fn verify_musical(&self) -> Result<(u64, u64)> {
        let mut internal_steps = 0u64;
        let mut adjacent_pairs = 0u64;
        for p in 0..4u8 {
            for c in &self.book[p as usize] {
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
        Ok((internal_steps, adjacent_pairs))
    }

    fn summary(
        &self,
        cells: u64,
        internal_steps: u64,
        adjacent_cell_pairs: u64,
    ) -> CarrierVerification {
        CarrierVerification {
            kind: self.kind,
            cells,
            unique_per_phase: 16,
            internal_steps,
            adjacent_cell_pairs,
            capacity_bits_per_cell: 4,
            capacity_bits_per_beat: 4.0 / self.beats_per_cell() as f64,
            beats_per_cell: self.beats_per_cell(),
            hamming_distance: self.min_hamming_distance(),
            qualification:
                "symbolic C-major finite graph; no anatomical, timing, or aesthetic validation"
                    .into(),
        }
    }

    fn min_hamming_distance(&self) -> Option<u8> {
        if self.kind != CarrierKind::R3 {
            return None;
        }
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
    }
}

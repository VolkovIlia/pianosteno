//! Canonical observable gesture signatures.
//!
//! A signature is exactly what the decoder may use: slot + MIDI pitch,
//! including multiplicity. Velocity, channel, hand, and fingering are excluded
//! because they do not carry mandatory text bits in the reference profiles.

use crate::{Error, Micros, Phase, Pitch, Slot, SourceCaps};
use serde::{Deserialize, Serialize};
use std::fmt;

/// One onset inside a cell. Simultaneous notes are ordered canonically by
/// `(slot, pitch)`; their arrival order inside the chord window is irrelevant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct QuantizedOnset {
    pub slot: Slot,
    pub pitch: Pitch,
}

impl QuantizedOnset {
    pub fn new(slot: u32, pitch: u8) -> Result<Self, Error> {
        Ok(QuantizedOnset {
            slot: Slot(slot),
            pitch: Pitch::new(pitch)?,
        })
    }
}

/// Canonical observable cell signature.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GestureSignature(pub Vec<QuantizedOnset>);

impl GestureSignature {
    /// Sort onsets canonically; duplicates are preserved because repeated
    /// attacks are observable and part of the reference cells.
    pub fn new(mut onsets: Vec<QuantizedOnset>) -> Self {
        onsets.sort();
        GestureSignature(onsets)
    }

    pub fn onsets(&self) -> &[QuantizedOnset] {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Bounded canonical byte encoding used for hashing and trie keys.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.0.len() * 6 + 2);
        out.extend_from_slice(&(self.0.len() as u16).to_be_bytes());
        for o in &self.0 {
            out.extend_from_slice(&o.slot.0.to_be_bytes());
            out.push(o.pitch.get());
        }
        out
    }

    pub fn max_slot(&self) -> Option<u32> {
        self.0.iter().map(|o| o.slot.0).max()
    }
}

impl fmt::Display for GestureSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, o) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{}:{}", o.slot.0, o.pitch)?;
        }
        Ok(())
    }
}

/// A completed or in-progress performed gesture with transport metadata.
/// Only `signature` affects decoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedGesture {
    pub signature: GestureSignature,
    pub start_us: Micros,
    pub end_us: Micros,
    pub source: u16,
    pub caps: SourceCaps,
    pub phase: Phase,
}

impl ObservedGesture {
    pub fn duration_us(&self) -> u64 {
        self.end_us.saturating_sub(self.start_us).0
    }
}

#[cfg(test)]
mod tests {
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
}

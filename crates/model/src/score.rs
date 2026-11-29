//! Symbolic score model. Time is integer ticks; rendering to microseconds is
//! explicit and checked. Pitch spelling metadata can be added without changing
//! MIDI identity.

use crate::{Error, HarmonicFunction, Key, Meter, ProfileId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hand {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    Upper,
    Lower,
    Bass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Finger(pub(crate) u8);

impl Finger {
    pub fn new(v: u8) -> Result<Self, Error> {
        if (1..=5).contains(&v) {
            Ok(Finger(v))
        } else {
            Err(Error::Validation(format!("finger out of range: {v}")))
        }
    }
    pub fn get(self) -> u8 {
        self.0
    }
}
impl TryFrom<u8> for Finger {
    type Error = Error;
    fn try_from(v: u8) -> Result<Self, Error> {
        Finger::new(v)
    }
}
impl From<Finger> for u8 {
    fn from(f: Finger) -> u8 {
        f.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteRole {
    ChordTone,
    Passing,
    Neighbor,
    Suspension,
    Bass,
}

/// A note in a performable score. `slot` is relative to the profile cell grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreNote {
    pub pitch: u8,
    pub slot: u32,
    pub duration_slots: u32,
    pub hand: Hand,
    pub voice: Voice,
    pub finger: Option<Finger>,
    pub role: NoteRole,
    pub harmony: Option<HarmonicFunction>,
}

impl ScoreNote {
    pub fn new(
        pitch: u8,
        slot: u32,
        duration_slots: u32,
        hand: Hand,
        voice: Voice,
        role: NoteRole,
    ) -> Result<Self, Error> {
        if pitch > 127 {
            return Err(Error::InvalidPitch(pitch));
        }
        if duration_slots == 0 {
            return Err(Error::Validation("zero note duration".into()));
        }
        Ok(ScoreNote {
            pitch,
            slot,
            duration_slots,
            hand,
            voice,
            finger: None,
            role,
            harmony: None,
        })
    }

    pub fn with_finger(mut self, f: Finger) -> Self {
        self.finger = Some(f);
        self
    }

    pub fn with_harmony(mut self, h: HarmonicFunction) -> Self {
        self.harmony = Some(h);
        self
    }

    pub fn end_slot(&self) -> u32 {
        self.slot.saturating_add(self.duration_slots)
    }
}

/// Complete symbolic score for one profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    pub schema_version: u32,
    pub profile_id: ProfileId,
    pub key: Key,
    pub meter: Meter,
    pub bpm: u16,
    pub slots_per_cell: u32,
    pub notes: Vec<ScoreNote>,
}

impl Score {
    pub fn validate_basic(&self) -> Result<(), Error> {
        if self.schema_version != 1 {
            return Err(Error::Validation(format!(
                "unknown score schema {}",
                self.schema_version
            )));
        }
        if self.bpm == 0 || self.bpm > 400 {
            return Err(Error::Validation(format!("bpm out of range: {}", self.bpm)));
        }
        if self.slots_per_cell == 0 {
            return Err(Error::Validation("slots_per_cell is zero".into()));
        }
        if self.notes.is_empty() {
            return Err(Error::Validation("empty score".into()));
        }
        for n in &self.notes {
            if n.pitch > 127 {
                return Err(Error::InvalidPitch(n.pitch));
            }
            if n.duration_slots == 0 {
                return Err(Error::Validation("zero note duration".into()));
            }
            if let Some(f) = n.finger {
                if !(1..=5).contains(&f.get()) {
                    return Err(Error::Validation("finger out of range".into()));
                }
            }
        }
        Ok(())
    }

    pub fn total_slots(&self) -> u32 {
        self.notes
            .iter()
            .map(ScoreNote::end_slot)
            .max()
            .unwrap_or(0)
    }

    pub fn cell_count(&self) -> u32 {
        let s = self.total_slots();
        if s == 0 {
            0
        } else {
            s.div_ceil(self.slots_per_cell)
        }
    }

    /// Notes restored in canonical order: slot, then pitched ascending, then
    /// voice. Useful for stable music exports and hashes.
    pub fn canonical_notes(&self) -> Vec<&ScoreNote> {
        let mut v: Vec<&ScoreNote> = self.notes.iter().collect();
        v.sort_by_key(|n| (n.slot, n.pitch, n.voice as u8, n.hand as u8));
        v
    }
}

/// Integer score ticks at a given PPQ division.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Ticks(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Division(pub u16);

impl Division {
    pub fn new(ppq: u16) -> Result<Self, Error> {
        if ppq == 0 {
            Err(Error::Validation("PPQ must be positive".into()))
        } else {
            Ok(Division(ppq))
        }
    }
    pub fn ppq(self) -> u16 {
        self.0
    }
    pub fn ticks_to_us(self, ticks: Ticks, bpm: f64) -> Option<u64> {
        if !(bpm.is_finite() && bpm > 0.0) {
            return None;
        }
        let quarters = ticks.0 as f64 / self.0 as f64;
        let us = quarters * 60_000_000.0 / bpm;
        if us.is_finite() && us >= 0.0 && us <= u64::MAX as f64 {
            Some(us.round() as u64)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finger_range() {
        assert!(Finger::new(1).is_ok());
        assert!(Finger::new(5).is_ok());
        assert!(Finger::new(0).is_err());
        assert!(Finger::new(6).is_err());
    }

    #[test]
    fn score_basic_validation() {
        let s = Score {
            schema_version: 1,
            profile_id: ProfileId::new("test"),
            key: Key::C,
            meter: Meter {
                beats: 2,
                beat_type: 4,
            },
            bpm: 72,
            slots_per_cell: 4,
            notes: vec![
                ScoreNote::new(60, 0, 1, Hand::Right, Voice::Upper, NoteRole::ChordTone).unwrap(),
            ],
        };
        s.validate_basic().unwrap();
        assert_eq!(s.cell_count(), 1);
    }
}

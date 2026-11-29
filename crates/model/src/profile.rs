//! Versioned immutable profile descriptions shared by compiler, engine, and UI.

use crate::{Error, Phase, ProfileId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Major,
    Minor,
}

/// Named major keys used by the released profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    C,
    G,
    D,
    F,
}

impl Key {
    pub fn tonic_pitch_class(self) -> u8 {
        match self {
            Key::C => 0,
            Key::G => 7,
            Key::D => 2,
            Key::F => 5,
        }
    }
    pub fn fifths(self) -> i8 {
        match self {
            Key::C => 0,
            Key::G => 1,
            Key::D => 2,
            Key::F => -1,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Key::C => "C",
            Key::G => "G",
            Key::D => "D",
            Key::F => "F",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Meter {
    pub beats: u8,
    pub beat_type: u8,
}

impl Meter {
    pub fn new(beats: u8, beat_type: u8) -> Result<Self, Error> {
        if beats == 0 || beats > 16 {
            return Err(Error::Profile(format!("bad meter beats {beats}")));
        }
        if !matches!(beat_type, 2 | 4 | 8 | 16) {
            return Err(Error::Profile(format!("bad meter beat type {beat_type}")));
        }
        Ok(Meter { beats, beat_type })
    }
    pub fn label(self) -> String {
        format!("{}/{}", self.beats, self.beat_type)
    }
}

/// Functional harmonic category. The reference profiles are deliberately
/// restricted; richer styles need their own certified rule set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarmonicFunction {
    Tonic,
    Subdominant,
    Dominant,
    TonicClose,
}

impl HarmonicFunction {
    pub fn label(self) -> &'static str {
        match self {
            HarmonicFunction::Tonic => "I",
            HarmonicFunction::Subdominant => "IV",
            HarmonicFunction::Dominant => "V",
            HarmonicFunction::TonicClose => "I",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Texture {
    TwoVoiceArpeggio,
    TwoVoiceHamming,
    Satb,
    ScalePassage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleSeverity {
    Hard,
    Soft,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TempoBounds {
    pub min_bpm: u16,
    pub max_bpm: u16,
    pub default_bpm: u16,
}

impl TempoBounds {
    pub fn validate(&self) -> Result<(), Error> {
        if self.min_bpm == 0
            || self.min_bpm > self.default_bpm
            || self.default_bpm > self.max_bpm
            || self.max_bpm > 400
        {
            return Err(Error::Profile(format!("invalid tempo bounds {self:?}")));
        }
        Ok(())
    }
}

/// Immutable description of one released carrier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileSpec {
    pub schema_version: u32,
    pub id: ProfileId,
    pub style_id: String,
    pub key: Key,
    pub mode: Mode,
    pub meter: Meter,
    pub slots_per_cell: u8,
    pub beats_per_cell: u8,
    pub phase_count: u8,
    pub initial_phase: Phase,
    pub max_stroke_beats: u8,
    pub max_bridge_beats: u8,
    pub tempo: TempoBounds,
    /// Default half-window for onset quantization, in microseconds.
    pub clock_window_us: u64,
    pub texture: Texture,
    pub required_actions: Vec<String>,
    pub supported_hand_profiles: Vec<String>,
    /// True only for the exact Python-oracle-compatible families. This flag is
    /// evidence, not a claim that hardware timing is certified.
    pub reference_compatible: bool,
}

impl ProfileSpec {
    pub fn validate(&self) -> Result<(), Error> {
        if self.schema_version != 1 {
            return Err(Error::Profile(format!(
                "unknown profile schema {}",
                self.schema_version
            )));
        }
        if self.slots_per_cell == 0 || self.slots_per_cell > 16 {
            return Err(Error::Profile("slots_per_cell out of range".into()));
        }
        if self.beats_per_cell == 0 || self.max_stroke_beats == 0 {
            return Err(Error::Profile("zero-length cell/stroke".into()));
        }
        if self.phase_count == 0 || self.phase_count > 4 {
            return Err(Error::Profile("phase count out of range".into()));
        }
        if self.initial_phase.0 >= self.phase_count {
            return Err(Error::Profile("initial phase outside profile".into()));
        }
        if self.clock_window_us == 0 {
            return Err(Error::Profile("zero clock window".into()));
        }
        self.tempo.validate()?;
        if self.required_actions.is_empty() {
            return Err(Error::Profile("no required actions".into()));
        }
        Ok(())
    }

    /// Slot duration at a tempo, in microseconds. Integer rounding is done once
    /// at session start; per-event quantization uses this integer.
    pub fn slot_us(&self, bpm: u16) -> Result<u64, Error> {
        if bpm == 0 {
            return Err(Error::Profile("zero bpm".into()));
        }
        let us = 60_000_000u64
            .checked_mul(self.beats_per_cell as u64)
            .ok_or_else(|| Error::Profile("tempo overflow".into()))?
            / (bpm as u64 * self.slots_per_cell as u64);
        if us == 0 {
            return Err(Error::Profile("slot shorter than 1us".into()));
        }
        Ok(us)
    }
}

/// Stable reference to a compiled profile asset.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProfileRef {
    pub id: ProfileId,
    pub hash: crate::ContentHash,
}

pub fn p2_spec() -> ProfileSpec {
    ProfileSpec {
        schema_version: 1,
        id: ProfileId::new("P2-C-major-v1"),
        style_id: "reference-2voice-arpeggio-v1".into(),
        key: Key::C,
        mode: Mode::Major,
        meter: Meter {
            beats: 2,
            beat_type: 4,
        },
        slots_per_cell: 4,
        beats_per_cell: 2,
        phase_count: 4,
        initial_phase: Phase(0),
        max_stroke_beats: 2,
        max_bridge_beats: 6,
        tempo: TempoBounds {
            min_bpm: 30,
            max_bpm: 200,
            default_bpm: 72,
        },
        clock_window_us: 45_000,
        texture: Texture::TwoVoiceArpeggio,
        required_actions: vec!["digit".into(), "F0".into(), "F1".into(), "cancel".into()],
        supported_hand_profiles: vec!["adult-medium".into(), "adult-small".into()],
        reference_compatible: true,
    }
}

pub fn r3_spec() -> ProfileSpec {
    ProfileSpec {
        schema_version: 1,
        id: ProfileId::new("R3-C-major-v1"),
        style_id: "reference-hamming74-v1".into(),
        key: Key::C,
        mode: Mode::Major,
        meter: Meter {
            beats: 3,
            beat_type: 4,
        },
        slots_per_cell: 6,
        beats_per_cell: 3,
        phase_count: 4,
        initial_phase: Phase(0),
        max_stroke_beats: 3,
        max_bridge_beats: 9,
        tempo: TempoBounds {
            min_bpm: 24,
            max_bpm: 160,
            default_bpm: 72,
        },
        clock_window_us: 45_000,
        texture: Texture::TwoVoiceHamming,
        required_actions: vec!["digit".into(), "F0".into(), "F1".into(), "cancel".into()],
        supported_hand_profiles: vec!["adult-medium".into(), "adult-small".into()],
        reference_compatible: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_profiles_validate() {
        p2_spec().validate().unwrap();
        r3_spec().validate().unwrap();
    }

    #[test]
    fn slot_duration_is_integer() {
        let s = r3_spec();
        // 3 beats / 6 slots at 72 bpm = one eighth = 416666.67us -> 416666
        assert_eq!(s.slot_us(72).unwrap(), 416_666);
    }

    #[test]
    fn bad_meter_is_rejected() {
        assert!(Meter::new(0, 4).is_err());
        assert!(Meter::new(2, 3).is_err());
    }
}

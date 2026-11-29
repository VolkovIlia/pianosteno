//! Tonal profile, chord specifications, and function-to-chord mapping.

use pianosteno_model::{HarmonicFunction, Key, Meter, Mode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarmonyProfile {
    pub key: Key,
    pub mode: Mode,
    pub meter: Meter,
    /// Conservative strict profile: all similar arrivals at perfect intervals
    /// in the outer voices are rejected, not only direct fifths/octaves after
    /// a leap.
    pub forbid_outer_direct_perfects: bool,
    /// Doubled leading tone is always rejected.
    pub forbid_doubled_leading_tone: bool,
    pub max_upper_interval: u8,
    pub levels: Vec<u8>,
}

impl HarmonyProfile {
    pub fn c_major_reference() -> Self {
        HarmonyProfile {
            key: Key::C,
            mode: Mode::Major,
            meter: Meter {
                beats: 4,
                beat_type: 4,
            },
            forbid_outer_direct_perfects: true,
            forbid_doubled_leading_tone: true,
            max_upper_interval: 12,
            levels: vec![0, 1, 2],
        }
    }
    pub fn tonic_pc(&self) -> u8 {
        self.key.tonic_pitch_class()
    }
    pub fn leading_tone_pc(&self) -> u8 {
        (self.tonic_pc() + 11) % 12
    }
    pub fn dominant_pc(&self) -> u8 {
        (self.tonic_pc() + 7) % 12
    }
    pub fn scale_pcs(&self) -> BTreeSet<u8> {
        let t = self.tonic_pc();
        [0u8, 2, 4, 5, 7, 9, 11]
            .iter()
            .map(|d| (t + d) % 12)
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChordSpec {
    pub function: HarmonicFunction,
    pub root_pc: u8,
    pub pcs: Vec<u8>,
    /// True for V7, which carries a seventh-resolution obligation.
    pub seventh: bool,
}

impl ChordSpec {
    pub fn triad(function: HarmonicFunction, root: u8) -> Self {
        let third = (root + 4) % 12;
        let fifth = (root + 7) % 12;
        ChordSpec {
            function,
            root_pc: root,
            pcs: vec![root, third, fifth],
            seventh: false,
        }
    }
    pub fn dominant7(root: u8) -> Self {
        let third = (root + 4) % 12;
        let fifth = (root + 7) % 12;
        let seventh = (root + 10) % 12;
        ChordSpec {
            function: HarmonicFunction::Dominant,
            root_pc: root,
            pcs: vec![root, third, fifth, seventh],
            seventh: true,
        }
    }
    pub fn has(&self, pc: u8) -> bool {
        self.pcs.contains(&pc)
    }
}

pub fn chord_for(function: HarmonicFunction, profile: &HarmonyProfile) -> ChordSpec {
    let t = profile.tonic_pc();
    match function {
        HarmonicFunction::Tonic | HarmonicFunction::TonicClose => ChordSpec::triad(function, t),
        HarmonicFunction::Subdominant => ChordSpec::triad(function, (t + 5) % 12),
        HarmonicFunction::Dominant => ChordSpec::triad(function, (t + 7) % 12),
    }
}

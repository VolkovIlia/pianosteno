//! Chord voicing validation: membership, order, range, spacing, completeness.

use crate::{ChordSpec, HarmonyProfile, RuleId, RuleReport};
use pianosteno_model::{HarmonicFunction, RuleSeverity};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Conservative per-voice ranges for bass, tenor, alto, and soprano.
const VOICE_RANGES: [(u8, u8); 4] = [(40, 64), (48, 72), (55, 79), (60, 84)];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SatbChord {
    /// Bass, tenor, alto, soprano; each is an absolute MIDI pitch.
    pub notes: [u8; 4],
    pub function: HarmonicFunction,
    /// Label such as "I" or "V7" for diagnostics.
    pub label: String,
    pub seventh: bool,
}

impl SatbChord {
    pub fn new(notes: [u8; 4], function: HarmonicFunction, label: impl Into<String>) -> Self {
        SatbChord {
            notes,
            function,
            label: label.into(),
            seventh: false,
        }
    }
    pub fn v7(notes: [u8; 4]) -> Self {
        SatbChord {
            notes,
            function: HarmonicFunction::Dominant,
            label: "V7".into(),
            seventh: true,
        }
    }
    pub fn pcs(&self) -> Vec<u8> {
        self.notes.iter().map(|p| p % 12).collect()
    }
}

/// Validate a chord's completeness, order, range, spacing, and chord/scale
/// membership. The four voices are assumed bass..soprano ascending.
pub fn validate_chord(
    chord: &SatbChord,
    spec: &ChordSpec,
    profile: &HarmonyProfile,
    location: &str,
) -> RuleReport {
    let mut r = RuleReport::default();
    r.absorb(membership(
        chord,
        spec,
        &profile.scale_pcs(),
        profile,
        location,
    ));
    r.absorb(voicing_order(chord, location));
    r.absorb(voice_ranges(chord, location));
    r.absorb(upper_spacing(chord, profile, location));
    r.absorb(completeness(chord, spec, location));
    r.absorb(doubled_leading_tone(chord, profile, location));
    r
}

fn membership(
    chord: &SatbChord,
    spec: &ChordSpec,
    scale: &BTreeSet<u8>,
    profile: &HarmonyProfile,
    location: &str,
) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H01ScaleAndChord);
    for (voice, p) in chord.notes.iter().enumerate() {
        let pc = p % 12;
        if !scale.contains(&pc) {
            r.push(
                RuleId::H01ScaleAndChord,
                RuleSeverity::Hard,
                format!("{location}.v{voice}"),
                format!("pitch {p} pc {pc} outside key {:?}", profile.key),
            );
        }
        if !spec.has(pc) {
            r.push(
                RuleId::H01ScaleAndChord,
                RuleSeverity::Hard,
                format!("{location}.v{voice}"),
                format!("pitch {p} pc {pc} not in chord {:?}", spec.pcs),
            );
        }
    }
    r
}

fn voicing_order(chord: &SatbChord, location: &str) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H03VoicingCompleteness);
    let [bass, tenor, alto, soprano] = chord.notes;
    if !(bass < tenor && tenor < alto && alto < soprano) {
        r.push(
            RuleId::H03VoicingCompleteness,
            RuleSeverity::Hard,
            location,
            "voices are not strictly bass < tenor < alto < soprano",
        );
    }
    r
}

fn voice_ranges(chord: &SatbChord, location: &str) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H03VoicingCompleteness);
    for (i, (lo, hi)) in VOICE_RANGES.iter().enumerate() {
        let pitch = chord.notes[i];
        if pitch < *lo || pitch > *hi {
            r.push(
                RuleId::H03VoicingCompleteness,
                RuleSeverity::Hard,
                format!("{location}.v{i}"),
                format!("pitch {pitch} outside conservative range {lo}..={hi}"),
            );
        }
    }
    r
}

fn upper_spacing(chord: &SatbChord, profile: &HarmonyProfile, location: &str) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H03VoicingCompleteness);
    for i in 1..3 {
        if chord.notes[i + 1].saturating_sub(chord.notes[i]) > profile.max_upper_interval {
            r.push(
                RuleId::H03VoicingCompleteness,
                RuleSeverity::Hard,
                format!("{location}.v{i}"),
                "upper voices exceed one octave",
            );
        }
    }
    r
}

fn completeness(chord: &SatbChord, spec: &ChordSpec, location: &str) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H03VoicingCompleteness);
    let pcs: BTreeSet<u8> = chord.pcs().into_iter().collect();
    for required in &spec.pcs {
        if !pcs.contains(required) {
            r.push(
                RuleId::H03VoicingCompleteness,
                RuleSeverity::Hard,
                location,
                format!("chord omits pc {required}"),
            );
        }
    }
    r
}

fn doubled_leading_tone(chord: &SatbChord, profile: &HarmonyProfile, location: &str) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H05ResolutionObligations);
    let leading = profile.leading_tone_pc();
    let count = chord.notes.iter().filter(|p| *p % 12 == leading).count();
    if profile.forbid_doubled_leading_tone && count > 1 {
        r.push(
            RuleId::H05ResolutionObligations,
            RuleSeverity::Hard,
            location,
            "leading tone is doubled",
        );
    }
    r
}

//! H-09 non-chord-tone validation for a single melodic line.

use crate::{chord_for, HarmonyProfile, RuleId, RuleReport};
use pianosteno_model::{HarmonicFunction, NoteRole, RuleSeverity};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MelodicNote {
    pub pitch: u8,
    pub function: HarmonicFunction,
    pub weak_beat: bool,
    /// Role declared by the author/compiler. `None` means not chord tone.
    pub role: Option<NoteRole>,
}

/// H-09: non-chord tones are allowed only on weak beats with stepwise approach
/// and stepwise resolution. Passing/neighbor roles must be declared.
pub fn validate_non_chord_tones(notes: &[MelodicNote], profile: &HarmonyProfile) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H09NonChordTones);
    for i in 0..notes.len() {
        if let Some(fault) = non_chord_tone_fault(notes, i, profile) {
            r.push(
                RuleId::H09NonChordTones,
                RuleSeverity::Hard,
                format!("melody[{i}]"),
                fault,
            );
        }
    }
    r
}

/// Return the first H-09 fault for `notes[i]`, or `None` when it is lawful.
fn non_chord_tone_fault(
    notes: &[MelodicNote],
    i: usize,
    profile: &HarmonyProfile,
) -> Option<&'static str> {
    let n = &notes[i];
    if chord_for(n.function, profile).has(n.pitch % 12) {
        return None;
    }
    if !n.weak_beat {
        return Some("non-chord tone on a strong beat");
    }
    if n.role.is_none() {
        return Some("non-chord tone without an explicit passing/neighbor role");
    }
    if !stepwise_approach_and_resolution(notes, i) {
        return Some("non-chord tone lacks stepwise approach and resolution");
    }
    None
}

fn stepwise_approach_and_resolution(notes: &[MelodicNote], i: usize) -> bool {
    let pitch = notes[i].pitch as i16;
    let before = i.checked_sub(1).map(|j| notes[j].pitch as i16 - pitch);
    let after = notes.get(i + 1).map(|n| n.pitch as i16 - pitch);
    match (before, after) {
        (Some(a), Some(b)) => a.abs() <= 2 && b.abs() <= 2 && (a.signum() == b.signum() || a == -b),
        _ => false,
    }
}

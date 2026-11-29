//! Chord-transition validation: parallel perfects, resolution, and leaps.

use crate::{HarmonyProfile, RuleId, RuleReport, SatbChord};
use pianosteno_model::RuleSeverity;

/// Check one chord transition. Parallel perfects are checked between every
/// pair of voices; outer-voice direct perfects follow the profile flag.
pub fn validate_transition(
    prev: &SatbChord,
    next: &SatbChord,
    profile: &HarmonyProfile,
    location: &str,
) -> RuleReport {
    let mut r = RuleReport::default();
    r.absorb(parallel_perfects(prev, next, location));
    r.absorb(outer_direct_perfects(prev, next, profile, location));
    r.absorb(leading_tone_resolution(prev, next, profile, location));
    r.absorb(melodic_leaps(prev, next, location));
    r.absorb(seventh_resolution(prev, next, profile, location));
    r
}

/// Interval class relative to the lower voice, reduced modulo an octave.
fn interval_class(low: u8, high: u8) -> i16 {
    (high as i16 - low as i16).rem_euclid(12)
}

fn is_perfect(interval: i16) -> bool {
    interval == 0 || interval == 7
}

fn similar_motion(first: (u8, u8), second: (u8, u8)) -> bool {
    (second.0 as i16 - first.0 as i16) * (second.1 as i16 - first.1 as i16) > 0
}

fn parallel_perfects(prev: &SatbChord, next: &SatbChord, location: &str) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H04ParallelPerfects);
    for i in 0..4 {
        for j in (i + 1)..4 {
            let before = interval_class(prev.notes[i], prev.notes[j]);
            let after = interval_class(next.notes[i], next.notes[j]);
            let moved = similar_motion(
                (prev.notes[i], prev.notes[j]),
                (next.notes[i], next.notes[j]),
            );
            if is_perfect(before) && is_perfect(after) && moved {
                r.push(
                    RuleId::H04ParallelPerfects,
                    RuleSeverity::Hard,
                    format!("{location}.pair{i}{j}"),
                    format!(
                        "similar motion into perfect interval: {:?}->{:?}",
                        (prev.notes[i], prev.notes[j]),
                        (next.notes[i], next.notes[j])
                    ),
                );
            }
        }
    }
    r
}

fn outer_direct_perfects(
    prev: &SatbChord,
    next: &SatbChord,
    profile: &HarmonyProfile,
    location: &str,
) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H04ParallelPerfects);
    if !profile.forbid_outer_direct_perfects {
        return r;
    }
    let interval = interval_class(next.notes[0], next.notes[3]);
    if is_perfect(interval)
        && similar_motion(
            (prev.notes[0], prev.notes[3]),
            (next.notes[0], next.notes[3]),
        )
    {
        r.push(
            RuleId::H04ParallelPerfects,
            RuleSeverity::Hard,
            location,
            "outer voices move similarly into a perfect interval",
        );
    }
    r
}

fn leading_tone_resolution(
    prev: &SatbChord,
    next: &SatbChord,
    profile: &HarmonyProfile,
    location: &str,
) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H05ResolutionObligations);
    for i in 0..4 {
        let p = prev.notes[i];
        let n = next.notes[i];
        if p % 12 == profile.leading_tone_pc() && n as i16 - p as i16 != 1 {
            r.push(
                RuleId::H05ResolutionObligations,
                RuleSeverity::Hard,
                format!("{location}.v{i}"),
                format!("leading tone {p} did not resolve up to tonic, got {n}"),
            );
        }
    }
    r
}

fn melodic_leaps(prev: &SatbChord, next: &SatbChord, location: &str) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H06MelodicLeaps);
    for i in 0..4 {
        let leap = (next.notes[i] as i16 - prev.notes[i] as i16).abs();
        if leap > 12 {
            r.push(
                RuleId::H06MelodicLeaps,
                RuleSeverity::Hard,
                format!("{location}.v{i}"),
                format!("leap of {leap} semitones exceeds conservative model"),
            );
        }
    }
    r
}

fn seventh_resolution(
    prev: &SatbChord,
    next: &SatbChord,
    profile: &HarmonyProfile,
    location: &str,
) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H05ResolutionObligations);
    if !prev.seventh {
        return r;
    }
    // V7 seventh resolves down by step in whichever voice holds it.
    let seventh_pc = (profile.dominant_pc() + 10) % 12;
    for i in 0..4 {
        if prev.notes[i] % 12 != seventh_pc {
            continue;
        }
        let delta = next.notes[i] as i16 - prev.notes[i] as i16;
        if !(-2..=-1).contains(&delta) {
            r.push(
                RuleId::H05ResolutionObligations,
                RuleSeverity::Hard,
                format!("{location}.v{i}"),
                format!(
                    "V7 seventh {:?} did not resolve down by step",
                    prev.notes[i]
                ),
            );
        }
    }
    r
}

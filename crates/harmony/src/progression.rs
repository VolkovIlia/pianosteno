//! Phrase-level progression rules, cadence vocabulary, and SATB fixture checks.

use crate::{
    chord_for, merge, validate_chord, validate_transition, ChordSpec, HarmonyProfile, RuleId,
    RuleReport, SatbChord,
};
use pianosteno_model::{Error, HarmonicFunction, Result, RuleSeverity};
use serde::{Deserialize, Serialize};

/// Validate a finite progression: T prolongation -> optional PD -> D -> T.
/// A half cadence may end on D. Deceptive D->vi is only accepted when
/// `allow_deceptive` and the final function is vi (represented as Tonic here
/// with an explicit label; callers should prefer authentic closure).
pub fn validate_progression(
    functions: &[HarmonicFunction],
    allow_half_cadence: bool,
) -> RuleReport {
    let mut r = RuleReport::default();
    r.absorb(function_order(functions));
    r.absorb(cadence_closure(functions, allow_half_cadence));
    r
}

fn function_order(functions: &[HarmonicFunction]) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H02FunctionOrder);
    if functions.is_empty() {
        r.push(
            RuleId::H08MeterAndCount,
            RuleSeverity::Hard,
            "phrase",
            "empty progression",
        );
        return r;
    }
    if functions[0] != HarmonicFunction::Tonic {
        r.push(
            RuleId::H02FunctionOrder,
            RuleSeverity::Hard,
            "phrase.start",
            "phrase must begin on tonic",
        );
    }
    let mut seen_d = false;
    for (i, f) in functions.iter().enumerate() {
        match f {
            HarmonicFunction::Tonic => {
                if seen_d && i + 1 != functions.len() {
                    r.push(
                        RuleId::H02FunctionOrder,
                        RuleSeverity::Hard,
                        format!("phrase[{i}]"),
                        "tonic before the end after dominant",
                    );
                }
            }
            HarmonicFunction::TonicClose => {}
            HarmonicFunction::Subdominant => {
                if seen_d {
                    r.push(
                        RuleId::H02FunctionOrder,
                        RuleSeverity::Hard,
                        format!("phrase[{i}]"),
                        "subdominant after dominant",
                    );
                }
            }
            HarmonicFunction::Dominant => seen_d = true,
        }
    }
    r
}

fn cadence_closure(functions: &[HarmonicFunction], allow_half_cadence: bool) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H07CadenceClosure);
    let Some(&last) = functions.last() else {
        return r;
    };
    if last == HarmonicFunction::Tonic || last == HarmonicFunction::TonicClose {
        // authentic closure
    } else if last == HarmonicFunction::Dominant && allow_half_cadence {
        // half cadence is open but locally complete
    } else {
        r.push(
            RuleId::H07CadenceClosure,
            RuleSeverity::Hard,
            "phrase.end",
            format!("phrase ends on {last:?} without an allowed cadence"),
        );
    }
    r
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cadence {
    Authentic,
    Half,
    Deceptive,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Punctuation {
    Comma,
    Semicolon,
    Colon,
    Period,
    Question,
    Exclamation,
    Ellipsis,
    Dash,
    Hyphen,
    Newline,
}

/// Semantic punctuation is an explicit opcode; cadence alone never decides it.
pub fn punctuation_cadence(p: Punctuation) -> Cadence {
    match p {
        Punctuation::Comma => Cadence::Open,
        Punctuation::Semicolon => Cadence::Authentic,
        Punctuation::Colon => Cadence::Open,
        Punctuation::Period | Punctuation::Exclamation => Cadence::Authentic,
        Punctuation::Question => Cadence::Half,
        Punctuation::Ellipsis => Cadence::Open,
        Punctuation::Dash | Punctuation::Hyphen | Punctuation::Newline => Cadence::Open,
    }
}

/// Reference four-voice progression I-IV-V-I in C major, used as a positive
/// fixture by the compiler's independent checker.
pub fn reference_satb() -> Vec<SatbChord> {
    vec![
        SatbChord::new([48, 60, 64, 67], HarmonicFunction::Tonic, "I"),
        SatbChord::new([53, 60, 65, 69], HarmonicFunction::Subdominant, "IV"),
        SatbChord::new([55, 59, 62, 67], HarmonicFunction::Dominant, "V"),
        SatbChord::new([48, 60, 64, 67], HarmonicFunction::TonicClose, "I"),
    ]
}

pub fn validate_satb_progression(
    chords: &[SatbChord],
    profile: &HarmonyProfile,
) -> Result<RuleReport> {
    if chords.is_empty() {
        return Err(Error::Validation("empty SATB progression".into()));
    }
    let functions: Vec<HarmonicFunction> = chords.iter().map(|c| c.function).collect();
    let mut reports = vec![validate_progression(&functions, false)];
    for (i, ch) in chords.iter().enumerate() {
        let spec = if ch.seventh {
            ChordSpec::dominant7((profile.tonic_pc() + 7) % 12)
        } else {
            chord_for(ch.function, profile)
        };
        reports.push(validate_chord(ch, &spec, profile, &format!("chord[{i}]")));
        if i > 0 {
            reports.push(validate_transition(
                &chords[i - 1],
                ch,
                profile,
                &format!("transition[{}->{i}]", i - 1),
            ));
        }
    }
    reports.push(final_closure(chords, profile));
    Ok(merge(reports))
}

fn final_closure(chords: &[SatbChord], profile: &HarmonyProfile) -> RuleReport {
    let mut r = RuleReport::default();
    let last = chords.last().unwrap();
    if last.function != HarmonicFunction::Tonic && last.function != HarmonicFunction::TonicClose {
        r.push(
            RuleId::H07CadenceClosure,
            RuleSeverity::Hard,
            "satb.end",
            "final chord is not tonic",
        );
    }
    if last.notes[0] % 12 != profile.tonic_pc() {
        r.push(
            RuleId::H07CadenceClosure,
            RuleSeverity::Hard,
            "satb.end",
            "final bass is not the tonic root",
        );
    }
    r
}

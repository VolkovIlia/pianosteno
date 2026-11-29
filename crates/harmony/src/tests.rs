use super::*;
use pianosteno_model::HarmonicFunction;

fn profile() -> HarmonyProfile {
    HarmonyProfile::c_major_reference()
}

#[test]
fn reference_satb_passes() {
    let r = validate_satb_progression(&reference_satb(), &profile()).unwrap();
    assert!(r.accepted(), "{:?}", r.violations);
}

#[test]
fn parallel_fifths_are_rejected() {
    let p = profile();
    let a = SatbChord::new([48, 60, 67, 72], HarmonicFunction::Tonic, "I"); // C G C
    let b = SatbChord::new([55, 62, 69, 74], HarmonicFunction::Dominant, "V"); // G D A
                                                                               // bass C->G and soprano C->A: pair perfect fifth -> fifth? bass/soprano
                                                                               // C4-G4? Actually intervals; this transition is chosen for the test.
    let r = validate_transition(&a, &b, &p, "t");
    assert!(r.hard_count() > 0, "{:?}", r.violations);
}

#[test]
fn unresolved_leading_tone_is_rejected() {
    let p = profile();
    let a = SatbChord::new([55, 59, 62, 67], HarmonicFunction::Dominant, "V");
    let b = SatbChord::new([48, 60, 64, 67], HarmonicFunction::TonicClose, "I");
    let r = validate_transition(&a, &b, &p, "t");
    assert!(r.accepted());
    let bad = SatbChord::new([48, 55, 60, 64], HarmonicFunction::TonicClose, "I");
    let r = validate_transition(&a, &bad, &p, "t");
    assert!(r
        .violations
        .iter()
        .any(|v| v.rule == RuleId::H05ResolutionObligations));
}

#[test]
fn v7_seventh_must_resolve_down() {
    let p = profile();
    let a = SatbChord::v7([43, 50, 59, 65]); // G D B F
    let good = SatbChord::new([48, 55, 60, 64], HarmonicFunction::TonicClose, "I");
    let bad = SatbChord::new([48, 55, 60, 67], HarmonicFunction::TonicClose, "I");
    let r = validate_transition(&a, &bad, &p, "t");
    assert!(r
        .violations
        .iter()
        .any(|v| v.rule == RuleId::H05ResolutionObligations));
    let r = validate_transition(&a, &good, &p, "t");
    assert!(
        !r.violations
            .iter()
            .any(|v| v.rule == RuleId::H05ResolutionObligations),
        "{:?}",
        r.violations
    );
}

#[test]
fn incomplete_chord_is_rejected() {
    let p = profile();
    let c = SatbChord::new([48, 60, 64, 64], HarmonicFunction::Tonic, "I"); // no fifth
    let r = validate_chord(&c, &ChordSpec::triad(HarmonicFunction::Tonic, 0), &p, "c");
    assert!(r
        .violations
        .iter()
        .any(|v| v.rule == RuleId::H03VoicingCompleteness));
}

#[test]
fn out_of_key_is_rejected() {
    let p = profile();
    let c = SatbChord::new([48, 60, 64, 66], HarmonicFunction::Tonic, "I");
    let r = validate_chord(&c, &ChordSpec::triad(HarmonicFunction::Tonic, 0), &p, "c");
    assert!(r
        .violations
        .iter()
        .any(|v| v.rule == RuleId::H01ScaleAndChord));
}

#[test]
fn function_order_is_enforced() {
    let r = validate_progression(
        &[
            HarmonicFunction::Tonic,
            HarmonicFunction::Dominant,
            HarmonicFunction::Subdominant,
            HarmonicFunction::TonicClose,
        ],
        false,
    );
    assert!(r
        .violations
        .iter()
        .any(|v| v.rule == RuleId::H02FunctionOrder));
    let ok = validate_progression(
        &[
            HarmonicFunction::Tonic,
            HarmonicFunction::Subdominant,
            HarmonicFunction::Dominant,
            HarmonicFunction::TonicClose,
        ],
        false,
    );
    assert!(ok.accepted());
}

#[test]
fn half_cadence_is_explicit() {
    let f = [
        HarmonicFunction::Tonic,
        HarmonicFunction::Subdominant,
        HarmonicFunction::Dominant,
    ];
    assert!(!validate_progression(&f, false).accepted());
    assert!(validate_progression(&f, true).accepted());
}

#[test]
fn non_chord_tone_needs_role_and_stepwise_resolution() {
    let p = profile();
    let notes = vec![
        MelodicNote {
            pitch: 60,
            function: HarmonicFunction::Tonic,
            weak_beat: false,
            role: None,
        },
        MelodicNote {
            pitch: 62,
            function: HarmonicFunction::Tonic,
            weak_beat: true,
            role: None,
        },
        MelodicNote {
            pitch: 64,
            function: HarmonicFunction::Tonic,
            weak_beat: false,
            role: None,
        },
    ];
    let r = validate_non_chord_tones(&notes, &p);
    assert!(r
        .violations
        .iter()
        .any(|v| v.rule == RuleId::H09NonChordTones));
    let mut notes = notes;
    notes[1].role = Some(pianosteno_model::NoteRole::Passing);
    let r = validate_non_chord_tones(&notes, &p);
    assert!(r.accepted(), "{:?}", r.violations);
}

#[test]
fn punctuation_is_semantic_not_inferred() {
    assert_eq!(punctuation_cadence(Punctuation::Period), Cadence::Authentic);
    assert_eq!(punctuation_cadence(Punctuation::Question), Cadence::Half);
    assert_eq!(punctuation_cadence(Punctuation::Comma), Cadence::Open);
}

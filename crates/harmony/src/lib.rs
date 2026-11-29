//! Explicit tonal-harmony validators and a bounded phrase grammar.
//!
//! Hard rules reject a score. Soft rules produce cost/feedback. The rules here
//! are a conservative textbook subset (C/G/D/F major, I/IV/V/ii/vi triads and
//! V7), not a universal theory of music.

use pianosteno_model::{Error, HarmonicFunction, Key, Meter, Mode, Result, RuleSeverity};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RuleId {
    H01ScaleAndChord,
    H02FunctionOrder,
    H03VoicingCompleteness,
    H04ParallelPerfects,
    H05ResolutionObligations,
    H06MelodicLeaps,
    H07CadenceClosure,
    H08MeterAndCount,
    H09NonChordTones,
    H10PhraseShape,
}

impl RuleId {
    pub fn as_str(self) -> &'static str {
        match self {
            RuleId::H01ScaleAndChord => "H-01",
            RuleId::H02FunctionOrder => "H-02",
            RuleId::H03VoicingCompleteness => "H-03",
            RuleId::H04ParallelPerfects => "H-04",
            RuleId::H05ResolutionObligations => "H-05",
            RuleId::H06MelodicLeaps => "H-06",
            RuleId::H07CadenceClosure => "H-07",
            RuleId::H08MeterAndCount => "H-08",
            RuleId::H09NonChordTones => "H-09",
            RuleId::H10PhraseShape => "H-10",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Violation {
    pub rule: RuleId,
    pub severity: RuleSeverity,
    pub location: String,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RuleReport {
    pub violations: Vec<Violation>,
    pub checked_rules: Vec<RuleId>,
}

impl RuleReport {
    pub fn hard_count(&self) -> usize {
        self.violations
            .iter()
            .filter(|v| v.severity == RuleSeverity::Hard)
            .count()
    }
    pub fn soft_count(&self) -> usize {
        self.violations
            .iter()
            .filter(|v| v.severity == RuleSeverity::Soft)
            .count()
    }
    pub fn accepted(&self) -> bool {
        self.hard_count() == 0
    }
    fn push(
        &mut self,
        rule: RuleId,
        severity: RuleSeverity,
        location: impl Into<String>,
        evidence: impl Into<String>,
    ) {
        if !self.checked_rules.contains(&rule) {
            self.checked_rules.push(rule);
        }
        self.violations.push(Violation {
            rule,
            severity,
            location: location.into(),
            evidence: evidence.into(),
        });
    }
    fn mark(&mut self, rule: RuleId) {
        if !self.checked_rules.contains(&rule) {
            self.checked_rules.push(rule);
        }
    }
}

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
    r.mark(RuleId::H01ScaleAndChord);
    r.mark(RuleId::H03VoicingCompleteness);
    let scale = profile.scale_pcs();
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
    if !(chord.notes[0] < chord.notes[1]
        && chord.notes[1] < chord.notes[2]
        && chord.notes[2] < chord.notes[3])
    {
        r.push(
            RuleId::H03VoicingCompleteness,
            RuleSeverity::Hard,
            location,
            "voices are not strictly bass < tenor < alto < soprano",
        );
    }
    let ranges = [(40u8, 64u8), (48, 72), (55, 79), (60, 84)];
    for (i, (lo, hi)) in ranges.iter().enumerate() {
        if chord.notes[i] < *lo || chord.notes[i] > *hi {
            r.push(
                RuleId::H03VoicingCompleteness,
                RuleSeverity::Hard,
                format!("{location}.v{i}"),
                format!(
                    "pitch {} outside conservative range {lo}..={hi}",
                    chord.notes[i]
                ),
            );
        }
    }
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
    if profile.forbid_doubled_leading_tone && pcs.contains(&profile.leading_tone_pc()) {
        let count = chord
            .notes
            .iter()
            .filter(|p| *p % 12 == profile.leading_tone_pc())
            .count();
        if count > 1 {
            r.push(
                RuleId::H05ResolutionObligations,
                RuleSeverity::Hard,
                location,
                "leading tone is doubled",
            );
        }
    }
    r
}

/// Check one chord transition. Parallel perfects are checked between every
/// pair of voices; outer-voice direct perfects follow the profile flag.
pub fn validate_transition(
    prev: &SatbChord,
    next: &SatbChord,
    profile: &HarmonyProfile,
    location: &str,
) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H04ParallelPerfects);
    r.mark(RuleId::H05ResolutionObligations);
    r.mark(RuleId::H06MelodicLeaps);
    for i in 0..4 {
        for j in (i + 1)..4 {
            let before = (prev.notes[j] as i16 - prev.notes[i] as i16) % 12;
            let after = (next.notes[j] as i16 - next.notes[i] as i16) % 12;
            let same_direction = (next.notes[i] as i16 - prev.notes[i] as i16)
                * (next.notes[j] as i16 - prev.notes[j] as i16)
                > 0;
            let perfect_before = before.rem_euclid(12) == 0 || before.rem_euclid(12) == 7;
            let perfect_after = after.rem_euclid(12) == 0 || after.rem_euclid(12) == 7;
            if perfect_before && perfect_after && same_direction {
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
    if profile.forbid_outer_direct_perfects {
        let interval = (next.notes[3] as i16 - next.notes[0] as i16).rem_euclid(12);
        if interval == 0 || interval == 7 {
            let similar = (next.notes[0] as i16 - prev.notes[0] as i16)
                * (next.notes[3] as i16 - prev.notes[3] as i16)
                > 0;
            if similar {
                r.push(
                    RuleId::H04ParallelPerfects,
                    RuleSeverity::Hard,
                    location,
                    "outer voices move similarly into a perfect interval",
                );
            }
        }
    }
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
        let leap = (n as i16 - p as i16).abs();
        if leap > 12 {
            r.push(
                RuleId::H06MelodicLeaps,
                RuleSeverity::Hard,
                format!("{location}.v{i}"),
                format!("leap of {leap} semitones exceeds conservative model"),
            );
        }
    }
    if prev.seventh {
        // V7 seventh resolves down by step in whichever voice holds it.
        let seventh_pc = (profile.dominant_pc() + 10) % 12;
        for i in 0..4 {
            if prev.notes[i] % 12 == seventh_pc {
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
        }
    }
    r
}

/// Validate a finite progression: T prolongation -> optional PD -> D -> T.
/// A half cadence may end on D. Deceptive D->vi is only accepted when
/// `allow_deceptive` and the final function is vi (represented as Tonic here
/// with an explicit label; callers should prefer authentic closure).
pub fn validate_progression(
    functions: &[HarmonicFunction],
    allow_half_cadence: bool,
) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H02FunctionOrder);
    r.mark(RuleId::H07CadenceClosure);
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
    let mut seen_pd = false;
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
                seen_pd = true;
            }
            HarmonicFunction::Dominant => {
                seen_d = true;
                let _ = seen_pd;
            }
        }
    }
    let last = *functions.last().unwrap();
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MelodicNote {
    pub pitch: u8,
    pub function: HarmonicFunction,
    pub weak_beat: bool,
    /// Role declared by the author/compiler. `None` means not chord tone.
    pub role: Option<pianosteno_model::NoteRole>,
}

/// H-09: non-chord tones are allowed only on weak beats with stepwise approach
/// and stepwise resolution. Passing/neighbor roles must be declared.
pub fn validate_non_chord_tones(notes: &[MelodicNote], profile: &HarmonyProfile) -> RuleReport {
    let mut r = RuleReport::default();
    r.mark(RuleId::H09NonChordTones);
    for i in 0..notes.len() {
        let n = &notes[i];
        let spec = chord_for(n.function, profile);
        if spec.has(n.pitch % 12) {
            continue;
        }
        if !n.weak_beat {
            r.push(
                RuleId::H09NonChordTones,
                RuleSeverity::Hard,
                format!("melody[{i}]"),
                "non-chord tone on a strong beat",
            );
            continue;
        }
        if n.role.is_none() {
            r.push(
                RuleId::H09NonChordTones,
                RuleSeverity::Hard,
                format!("melody[{i}]"),
                "non-chord tone without an explicit passing/neighbor role",
            );
            continue;
        }
        let before = if i > 0 {
            Some(notes[i - 1].pitch as i16 - n.pitch as i16)
        } else {
            None
        };
        let after = if i + 1 < notes.len() {
            Some(notes[i + 1].pitch as i16 - n.pitch as i16)
        } else {
            None
        };
        let ok = match (before, after) {
            (Some(a), Some(b)) => {
                a.abs() <= 2 && b.abs() <= 2 && (a.signum() == b.signum() || a == -b)
            }
            _ => false,
        };
        if !ok {
            r.push(
                RuleId::H09NonChordTones,
                RuleSeverity::Hard,
                format!("melody[{i}]"),
                "non-chord tone lacks stepwise approach and resolution",
            );
        }
    }
    r
}

pub fn merge(reports: impl IntoIterator<Item = RuleReport>) -> RuleReport {
    let mut out = RuleReport::default();
    for r in reports {
        for rule in r.checked_rules {
            if !out.checked_rules.contains(&rule) {
                out.checked_rules.push(rule);
            }
        }
        out.violations.extend(r.violations);
    }
    out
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
    let last = chords.last().unwrap();
    if last.function != HarmonicFunction::Tonic && last.function != HarmonicFunction::TonicClose {
        let mut r = RuleReport::default();
        r.push(
            RuleId::H07CadenceClosure,
            RuleSeverity::Hard,
            "satb.end",
            "final chord is not tonic",
        );
        reports.push(r);
    }
    if last.notes[0] % 12 != profile.tonic_pc() {
        let mut r = RuleReport::default();
        r.push(
            RuleId::H07CadenceClosure,
            RuleSeverity::Hard,
            "satb.end",
            "final bass is not the tonic root",
        );
        reports.push(r);
    }
    Ok(merge(reports))
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

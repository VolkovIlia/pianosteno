//! Explicit tonal-harmony validators and a bounded phrase grammar.
//!
//! Hard rules reject a score. Soft rules produce cost/feedback. The rules here
//! are a conservative textbook subset (C/G/D/F major, I/IV/V/ii/vi triads and
//! V7), not a universal theory of music.

mod chord;
mod non_chord;
mod profile;
mod progression;
mod transition;

pub use chord::{validate_chord, SatbChord};
pub use non_chord::{validate_non_chord_tones, MelodicNote};
pub use profile::{chord_for, ChordSpec, HarmonyProfile};
pub use progression::{
    punctuation_cadence, reference_satb, validate_progression, validate_satb_progression, Cadence,
    Punctuation,
};
pub use transition::validate_transition;

use pianosteno_model::RuleSeverity;
use serde::{Deserialize, Serialize};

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
    pub(crate) fn push(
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
    pub(crate) fn mark(&mut self, rule: RuleId) {
        if !self.checked_rules.contains(&rule) {
            self.checked_rules.push(rule);
        }
    }
    pub(crate) fn absorb(&mut self, other: RuleReport) {
        for rule in other.checked_rules {
            self.mark(rule);
        }
        self.violations.extend(other.violations);
    }
}

pub fn merge(reports: impl IntoIterator<Item = RuleReport>) -> RuleReport {
    let mut out = RuleReport::default();
    for r in reports {
        out.absorb(r);
    }
    out
}

#[cfg(test)]
mod tests;

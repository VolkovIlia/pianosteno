//! Independent bundle verifier. It recomputes structural facts from serialized
//! cells and codes instead of trusting the builder's stored report.

use crate::benchmark::validate_metrics;
use crate::bundle::DictionaryBundle;
use serde::{Deserialize, Serialize};

#[path = "checker_cells.rs"]
mod cells;
#[path = "checker_codes.rs"]
mod codes;
#[path = "checker_fingering.rs"]
mod fingering;
#[path = "checker_mutations.rs"]
mod mutations;
#[path = "checker_voice.rs"]
mod voice;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckViolation {
    pub check: String,
    pub severity: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckCounts {
    pub entries: usize,
    pub word_entries: usize,
    pub cells: usize,
    pub unique_cells: usize,
    pub internal_steps: u64,
    pub adjacent_pairs: u64,
    pub rejected_deletions: u64,
    pub rejected_insertions: u64,
    pub rejected_substitutions: u64,
    pub rejected_shifts: u64,
    pub undetected_shifts: u64,
    pub fingerprint_steps: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckReport {
    pub valid: bool,
    pub bundle_hash: String,
    pub checks: Vec<String>,
    pub violations: Vec<CheckViolation>,
    pub counts: CheckCounts,
}

impl CheckReport {
    fn add(&mut self, check: &str, detail: impl Into<String>) {
        self.violations.push(CheckViolation {
            check: check.into(),
            severity: "hard".into(),
            detail: detail.into(),
        });
    }
    fn mark(&mut self, check: &str) {
        if !self.checks.iter().any(|c| c == check) {
            self.checks.push(check.into());
        }
    }
}

pub fn verify_bundle(bundle: &DictionaryBundle) -> CheckReport {
    let mut r = CheckReport {
        valid: false,
        bundle_hash: bundle.hash.to_hex(),
        checks: Vec::new(),
        violations: Vec::new(),
        counts: CheckCounts::default(),
    };
    if let Err(e) = bundle.validate_hash() {
        r.add("hash", e.to_string());
    } else {
        r.mark("hash");
    }
    if let Err(e) = bundle.lexicon.validate() {
        r.add("lexicon_validate", e.to_string());
    } else {
        r.mark("lexicon_validate");
    }
    codes::verify_codes(bundle, &mut r);
    codes::verify_mandatory(bundle, &mut r);
    cells::verify_cells(bundle, &mut r);
    fingering::verify_fingering(bundle, &mut r);
    if let Err(e) = validate_metrics(&bundle.metrics) {
        r.add("metrics", e.to_string());
    } else {
        r.mark("metrics");
    }
    r.valid = r.violations.is_empty();
    r
}

#[cfg(test)]
#[path = "checker_tests.rs"]
mod tests;

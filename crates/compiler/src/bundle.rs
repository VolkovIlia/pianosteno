//! Versioned compiled dictionary bundle and deterministic assembly.

use crate::benchmark::MetricsReport;
use crate::corpus::Corpus;
use crate::dictionary::{BuildStats, Policy};
use pianosteno_carrier::{CarrierKind, CarrierVerification, Cell, MutationAudit};
use pianosteno_fingering::FingeringCertificate;
use pianosteno_model::{ContentHash, Error, Result};
use pianosteno_stenocode::Lexicon;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[path = "bundle_build.rs"]
mod build;

/// Bundle schema. 2 adds the full hand model, the certified tempo and all 1024
/// carrier edges to the fingering certificate.
pub const BUNDLE_SCHEMA_VERSION: u32 = 2;

/// Hard import bound. Larger files are rejected before they are read.
pub const IMPORT_LIMIT: u64 = 100 * 1024 * 1024;

pub const BUNDLE_NOTE: &str = "Symbolic C-major R3 carrier, CC BY-SA data, public-domain held-out fiction. Not a claim of hardware validation or pedagogical efficacy.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellSnapshot {
    pub phase: u8,
    pub digit: u8,
    pub right: Vec<u8>,
    pub left_attacks: Vec<u8>,
    pub bass: u8,
}

impl CellSnapshot {
    pub fn from_cell(c: &Cell) -> Self {
        CellSnapshot {
            phase: c.phase,
            digit: c.digit,
            right: c.right.clone(),
            left_attacks: c.left_attacks.clone(),
            bass: c.bass,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DictionaryBundle {
    pub schema_version: u32,
    pub bundle_id: String,
    pub profile_id: String,
    pub carrier: CarrierKind,
    pub seed: u64,
    pub policy: String,
    pub lexicon: Lexicon,
    pub cells: Vec<CellSnapshot>,
    pub carrier_verification: CarrierVerification,
    pub mutation_audit: MutationAudit,
    pub fingering: FingeringCertificate,
    pub stats: BuildStats,
    pub metrics: MetricsReport,
    pub manifest_hash: ContentHash,
    pub note: String,
    pub hash: ContentHash,
}

impl DictionaryBundle {
    pub fn build(
        corpus: &Corpus,
        policy: Policy,
        seed: u64,
        iterations: usize,
        bpm: u16,
    ) -> Result<Self> {
        let source = build::build_source(corpus, policy, seed, iterations)?;
        let cert = build::certify(&source.carrier, &source.built.lexicon, bpm)?;
        let metrics = build::measure(corpus, &source.built.lexicon, &source.carrier, bpm)?;
        let manifest_hash = corpus.manifest_hash()?;
        build::finalize(build::BundleParts {
            seed,
            policy,
            built: source.built,
            cert,
            metrics,
            manifest_hash,
        })
    }

    /// Recompute the canonical hash from the payload. Used by independent
    /// verification before trusting a bundle file.
    pub fn recompute_hash(&self) -> Result<ContentHash> {
        let core = (
            self.schema_version,
            &self.profile_id,
            self.carrier,
            self.seed,
            &self.policy,
            &self.lexicon,
            &self.cells,
            &self.carrier_verification,
            &self.mutation_audit,
            &self.fingering,
            &self.stats,
            &self.metrics,
            self.manifest_hash,
            &self.note,
        );
        pianosteno_model::canonical_json_hash(&core)
    }

    pub fn validate_hash(&self) -> Result<()> {
        let h = self.recompute_hash()?;
        if h != self.hash {
            return Err(Error::Validation(format!(
                "bundle hash mismatch: stored {}, recomputed {}",
                self.hash, h
            )));
        }
        Ok(())
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        self.validate_hash()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| Error::Serialization(format!("bundle JSON: {e}")))?;
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn read(path: &Path) -> Result<Self> {
        // Bound the read before allocating: a sparse or corrupt file must not be
        // pulled into memory first.
        let len = std::fs::metadata(path)?.len();
        if len > IMPORT_LIMIT {
            return Err(Error::Validation(format!(
                "bundle {} exceeds the {IMPORT_LIMIT} byte import limit",
                path.display()
            )));
        }
        let bytes = std::fs::read(path)?;
        if bytes.len() as u64 > IMPORT_LIMIT {
            return Err(Error::Validation(format!(
                "bundle {} exceeds the {IMPORT_LIMIT} byte import limit",
                path.display()
            )));
        }
        let b: DictionaryBundle = serde_json::from_slice(&bytes)
            .map_err(|e| Error::Validation(format!("bundle JSON: {e}")))?;
        match b.schema_version {
            BUNDLE_SCHEMA_VERSION => {}
            1 => {
                return Err(Error::Validation(
                    "bundle schema 1 is obsolete; recompile profiles".into(),
                ))
            }
            other => return Err(Error::Validation(format!("unknown bundle schema {other}"))),
        }
        b.validate_hash()?;
        Ok(b)
    }

    /// `read` plus the profile/carrier consistency a caller relies on.
    pub fn read_checked(path: &Path) -> Result<Self> {
        let b = Self::read(path)?;
        let expected = b.carrier.profile_id();
        if b.profile_id != expected {
            return Err(Error::Validation(format!(
                "bundle {} ({}) declares profile {} but its carrier is {}",
                path.display(),
                b.bundle_id,
                b.profile_id,
                expected
            )));
        }
        Ok(b)
    }

    pub fn summary(&self) -> BundleSummary {
        BundleSummary {
            bundle_id: self.bundle_id.clone(),
            policy: self.policy.clone(),
            hash: self.hash.to_hex(),
            entries: self.lexicon.entries.len(),
            words: self
                .lexicon
                .entries
                .iter()
                .filter(|e| e.kind == pianosteno_model::TokenKind::Word)
                .count(),
            heldout_coverage: self.metrics.aggregate_heldout.coverage,
            heldout_cells_per_word: self.metrics.aggregate_heldout.cells_per_word,
            heldout_payload_reduction_pct: self.metrics.aggregate_heldout.payload_reduction_pct,
            heldout_chars_per_min_theoretical: self
                .metrics
                .aggregate_heldout
                .chars_per_min_theoretical,
            transition_cost_before: self.stats.transition_cost_before,
            transition_cost_after: self.stats.transition_cost_after,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleSummary {
    pub bundle_id: String,
    pub policy: String,
    pub hash: String,
    pub entries: usize,
    pub words: usize,
    pub heldout_coverage: f64,
    pub heldout_cells_per_word: f64,
    pub heldout_payload_reduction_pct: f64,
    pub heldout_chars_per_min_theoretical: f64,
    pub transition_cost_before: f64,
    pub transition_cost_after: f64,
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;

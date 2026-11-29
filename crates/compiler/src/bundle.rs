//! Versioned compiled dictionary bundle and deterministic assembly.

use crate::benchmark::{evaluate, validate_metrics, MetricsReport};
use crate::corpus::Corpus;
use crate::dictionary::{self, BuildStats, Policy};
use pianosteno_carrier::{Carrier, CarrierKind, CarrierVerification, Cell, MutationAudit};
use pianosteno_engine::{Engine, EngineConfig};
use pianosteno_fingering::{witness, FingeringCertificate, HandProfile};
use pianosteno_model::{ContentHash, Error, Phase, Result};
use pianosteno_stenocode::Lexicon;
use serde::{Deserialize, Serialize};
use std::path::Path;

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
        let words = corpus.combined_word_counts();
        let bigrams = corpus.bigrams();
        let built = dictionary::build(dictionary::BuildRequest {
            words: &words,
            bigrams: &bigrams,
            policy,
            seed,
            version: "v1-production",
            source_id: "frequencywords+wikisource",
            iterations,
        })?;
        let carrier = Carrier::new(CarrierKind::R3);
        let carrier_verification = carrier.verify()?;
        let mutation_audit = carrier.mutation_audit()?;
        let cells: Vec<CellSnapshot> = carrier
            .cells()
            .iter()
            .flat_map(|row| row.iter().map(CellSnapshot::from_cell))
            .collect();
        let engine = Engine::new(
            EngineConfig::strict(CarrierKind::R3, bpm),
            built.lexicon.clone(),
        )?;
        let mut materialized = Vec::with_capacity(64);
        for p in 0..4u8 {
            for d in 0..16u8 {
                materialized.push(
                    carrier
                        .cell(Phase(p), pianosteno_model::Digit::new(d)?)?
                        .clone(),
                );
            }
        }
        let score = engine.score_from_cells(&materialized)?;
        let fingering = witness(&score, &HandProfile::adult_medium())?;
        let metrics = evaluate(
            &built.lexicon,
            &corpus.train_docs(),
            &corpus.heldout_docs(),
            bpm,
            carrier.beats_per_cell(),
            2000,
        )?;
        validate_metrics(&metrics)?;
        let manifest_hash = corpus.manifest_hash()?;
        let core = (
            1u32,
            "R3-C-major-v1",
            CarrierKind::R3,
            seed,
            policy.label(),
            &built.lexicon,
            &cells,
            &carrier_verification,
            &mutation_audit,
            &fingering,
            &built.stats,
            &metrics,
            manifest_hash,
            BUNDLE_NOTE,
        );
        let hash = pianosteno_model::canonical_json_hash(&core)?;
        let bundle_id = format!("{}-{}", policy.label(), &hash.to_hex()[..12]);
        Ok(DictionaryBundle {
            schema_version: 1,
            bundle_id,
            profile_id: "R3-C-major-v1".into(),
            carrier: CarrierKind::R3,
            seed,
            policy: policy.label().into(),
            lexicon: built.lexicon,
            cells,
            carrier_verification,
            mutation_audit,
            fingering,
            stats: built.stats,
            metrics,
            manifest_hash,
            note: BUNDLE_NOTE.into(),
            hash,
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
        let bytes = std::fs::read(path)?;
        if bytes.len() > 100 * 1024 * 1024 {
            return Err(Error::Validation(
                "bundle exceeds 100 MB import limit".into(),
            ));
        }
        let b: DictionaryBundle = serde_json::from_slice(&bytes)
            .map_err(|e| Error::Validation(format!("bundle JSON: {e}")))?;
        if b.schema_version != 1 {
            return Err(Error::Validation(format!(
                "unknown bundle schema {}",
                b.schema_version
            )));
        }
        b.validate_hash()?;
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
mod tests {
    use super::*;
    use crate::corpus::{Document, Manifest};
    use pianosteno_stenocode::FrequencyRow;
    use std::collections::BTreeMap;

    fn tiny_corpus() -> Corpus {
        let manifest = Manifest {
            schema_version: 1,
            sources: vec![],
            frequency_file: String::new(),
            text_manifest: String::new(),
            train_documents: vec!["t1".into()],
            heldout_documents: vec!["h1".into()],
            note: "test".into(),
        };
        let mut docs = BTreeMap::new();
        for (id, text) in [
            ("t1", "я не знаю что это привет мир"),
            ("h1", "привет мир я знаю"),
        ] {
            docs.insert(
                id.into(),
                Document {
                    id: id.into(),
                    title: id.into(),
                    text: text.into(),
                    source_id: "test".into(),
                    sha256: String::new(),
                },
            );
        }
        let freq = vec![
            FrequencyRow {
                word: "я".into(),
                count: 10,
            },
            FrequencyRow {
                word: "не".into(),
                count: 9,
            },
            FrequencyRow {
                word: "знаю".into(),
                count: 8,
            },
        ];
        Corpus::from_parts(manifest, freq, docs).unwrap()
    }

    #[test]
    fn bundle_is_deterministic_and_hashed() {
        let c = tiny_corpus();
        let a = DictionaryBundle::build(&c, Policy::Benefit, 42, 0, 72).unwrap();
        let b = DictionaryBundle::build(&c, Policy::Benefit, 42, 0, 72).unwrap();
        assert_eq!(a.hash, b.hash);
        a.validate_hash().unwrap();
        let bytes = serde_json::to_vec(&a).unwrap();
        let back: DictionaryBundle = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(a.schema_version, back.schema_version);
        assert_eq!(a.profile_id, back.profile_id);
        assert_eq!(a.carrier, back.carrier);
        assert_eq!(a.seed, back.seed);
        assert_eq!(a.policy, back.policy);
        assert_eq!(a.lexicon, back.lexicon);
        assert_eq!(a.cells, back.cells);
        assert_eq!(a.mutation_audit, back.mutation_audit);
        // Exact f64 equality after JSON round-trip is not guaranteed at the
        // last ulp; the canonical hash rounds measured floats to 1e-6.
        assert_eq!(a.manifest_hash, back.manifest_hash);
        assert_eq!(a.note, back.note);
        assert_eq!(a.hash, back.hash);
        back.validate_hash().unwrap();
        assert!(!a.fingering.steps.is_empty());
        assert!(a.mutation_audit.undetected_single_note_slot_shifts == 0);
    }
}

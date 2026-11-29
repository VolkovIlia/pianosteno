//! Deterministic bundle assembly phases: dictionary source build, carrier
//! certification with fingering, held-out metrics, and canonical hashing.

use super::{CellSnapshot, DictionaryBundle, BUNDLE_NOTE};
use crate::benchmark::{evaluate, validate_metrics, MetricsReport};
use crate::corpus::Corpus;
use crate::dictionary::{self, BuildRequest, BuiltLexicon, Policy};
use pianosteno_carrier::{Carrier, CarrierKind, CarrierVerification, MutationAudit};
use pianosteno_engine::{Engine, EngineConfig};
use pianosteno_fingering::{witness, FingeringCertificate, HandProfile};
use pianosteno_model::{ContentHash, Digit, Phase, Result};
use pianosteno_stenocode::Lexicon;

pub(super) struct SourceBuild {
    pub built: BuiltLexicon,
    pub carrier: Carrier,
}

pub(super) fn build_source(
    corpus: &Corpus,
    policy: Policy,
    seed: u64,
    iterations: usize,
) -> Result<SourceBuild> {
    let words = corpus.combined_word_counts();
    let bigrams = corpus.bigrams();
    let built = dictionary::build(BuildRequest {
        words: &words,
        bigrams: &bigrams,
        policy,
        seed,
        version: "v1-production",
        source_id: "frequencywords+wikisource",
        iterations,
    })?;
    Ok(SourceBuild {
        built,
        carrier: Carrier::new(CarrierKind::R3),
    })
}

pub(super) struct Certification {
    pub cells: Vec<CellSnapshot>,
    pub carrier_verification: CarrierVerification,
    pub mutation_audit: MutationAudit,
    pub fingering: FingeringCertificate,
}

pub(super) fn certify(carrier: &Carrier, lexicon: &Lexicon, bpm: u16) -> Result<Certification> {
    let carrier_verification = carrier.verify()?;
    let mutation_audit = carrier.mutation_audit()?;
    let cells = snapshot_cells(carrier);
    let fingering = fingerprint(carrier, lexicon, bpm)?;
    Ok(Certification {
        cells,
        carrier_verification,
        mutation_audit,
        fingering,
    })
}

fn snapshot_cells(carrier: &Carrier) -> Vec<CellSnapshot> {
    carrier
        .cells()
        .iter()
        .flat_map(|row| row.iter().map(CellSnapshot::from_cell))
        .collect()
}

fn fingerprint(carrier: &Carrier, lexicon: &Lexicon, bpm: u16) -> Result<FingeringCertificate> {
    let engine = Engine::new(EngineConfig::strict(CarrierKind::R3, bpm), lexicon.clone())?;
    let mut materialized = Vec::with_capacity(64);
    for p in 0..4u8 {
        for d in 0..16u8 {
            materialized.push(carrier.cell(Phase(p), Digit::new(d)?)?.clone());
        }
    }
    let score = engine.score_from_cells(&materialized)?;
    witness(&score, &HandProfile::adult_medium())
}

pub(super) fn measure(
    corpus: &Corpus,
    lexicon: &Lexicon,
    carrier: &Carrier,
    bpm: u16,
) -> Result<MetricsReport> {
    let metrics = evaluate(
        lexicon,
        &corpus.train_docs(),
        &corpus.heldout_docs(),
        bpm,
        carrier.beats_per_cell(),
        2000,
    )?;
    validate_metrics(&metrics)?;
    Ok(metrics)
}

pub(super) struct BundleParts {
    pub seed: u64,
    pub policy: Policy,
    pub built: BuiltLexicon,
    pub cert: Certification,
    pub metrics: MetricsReport,
    pub manifest_hash: ContentHash,
}

pub(super) fn finalize(parts: BundleParts) -> Result<DictionaryBundle> {
    let BundleParts {
        seed,
        policy,
        built,
        cert,
        metrics,
        manifest_hash,
    } = parts;
    let core = (
        1u32,
        "R3-C-major-v1",
        CarrierKind::R3,
        seed,
        policy.label(),
        &built.lexicon,
        &cert.cells,
        &cert.carrier_verification,
        &cert.mutation_audit,
        &cert.fingering,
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
        cells: cert.cells,
        carrier_verification: cert.carrier_verification,
        mutation_audit: cert.mutation_audit,
        fingering: cert.fingering,
        stats: built.stats,
        metrics,
        manifest_hash,
        note: BUNDLE_NOTE.into(),
        hash,
    })
}

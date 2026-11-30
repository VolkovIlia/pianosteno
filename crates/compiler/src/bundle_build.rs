//! Deterministic bundle assembly phases: dictionary source build, carrier
//! certification with fingering, held-out metrics, and canonical hashing.

use super::{CellSnapshot, DictionaryBundle, BUNDLE_NOTE, BUNDLE_SCHEMA_VERSION};
use crate::benchmark::{evaluate, validate_metrics, MetricsReport};
use crate::corpus::Corpus;
use crate::dictionary::{self, BuildRequest, BuiltLexicon, Policy};
use pianosteno_carrier::{Carrier, CarrierKind, CarrierVerification, MutationAudit};
use pianosteno_engine::{Engine, EngineConfig};
use pianosteno_fingering::{
    edge_witness, witness, CellKey, EdgeWitness, FingeringCertificate, HandProfile,
};
use pianosteno_model::{ContentHash, Digit, Error, Phase, Result};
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

/// Lowest tempo the certificate may fall back to when an edge is infeasible.
const MIN_CERTIFIED_BPM: u16 = 30;

fn fingerprint(carrier: &Carrier, lexicon: &Lexicon, bpm: u16) -> Result<FingeringCertificate> {
    let profile = HandProfile::adult_medium();
    let mut materialized = Vec::with_capacity(64);
    for p in 0..4u8 {
        for d in 0..16u8 {
            materialized.push(carrier.cell(Phase(p), Digit::new(d)?)?.clone());
        }
    }
    // Certify at the requested tempo if every edge is feasible there, otherwise
    // step down and record the tempo actually certified. Never hide an edge.
    let mut last_error = None;
    for candidate in (MIN_CERTIFIED_BPM..=bpm).rev() {
        let engine = Engine::new(
            EngineConfig::strict(CarrierKind::R3, candidate),
            lexicon.clone(),
        )?;
        let score = match engine.score_from_cells(&materialized) {
            Ok(s) => s,
            Err(e) => {
                last_error = Some(e);
                continue;
            }
        };
        let mut cert = match witness(&score, &profile) {
            Ok(c) => c,
            Err(e) => {
                last_error = Some(e);
                continue;
            }
        };
        match all_edges(&engine, carrier, &profile) {
            Ok(edges) => {
                cert.edges = edges;
                cert.certified_bpm = candidate;
                return Ok(cert);
            }
            Err(e) => last_error = Some(e),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        Error::Validation("no tempo between 30 and the requested bpm certifies every edge".into())
    }))
}

/// Every `(phase, digit) -> ((phase+1) % 4, digit)` edge of the carrier graph.
fn all_edges(
    engine: &Engine,
    carrier: &Carrier,
    profile: &HandProfile,
) -> Result<Vec<EdgeWitness>> {
    let slot_us = engine.slot_us();
    let mut edges = Vec::with_capacity(1024);
    for phase in 0..4u8 {
        for digit in 0..16u8 {
            let from_key = CellKey { phase, digit };
            let from = carrier.cell(Phase(phase), Digit::new(digit)?)?.clone();
            for next_digit in 0..16u8 {
                let next_phase = (phase + 1) % 4;
                let to_key = CellKey {
                    phase: next_phase,
                    digit: next_digit,
                };
                let to = carrier
                    .cell(Phase(next_phase), Digit::new(next_digit)?)?
                    .clone();
                let score = engine.score_from_cells(&[from.clone(), to])?;
                let edge =
                    edge_witness(from_key, to_key, &score, profile, slot_us).map_err(|e| {
                        Error::Validation(format!("edge {from_key:?} -> {to_key:?}: {e}"))
                    })?;
                edges.push(edge);
            }
        }
    }
    Ok(edges)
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
        "document",
        &corpus.manifest.note,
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
        BUNDLE_SCHEMA_VERSION,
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
        schema_version: BUNDLE_SCHEMA_VERSION,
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

//! Offline corpus ETL, dictionary construction, transition-aware optimization,
//! held-out evaluation, and independent bundle verification.

pub mod benchmark;
pub mod bundle;
pub mod checker;
pub mod corpus;
pub mod dictionary;
pub mod music;

pub use benchmark::{evaluate, MetricsReport};
pub use bundle::{BundleSummary, CellSnapshot, DictionaryBundle};
pub use checker::{verify_bundle, CheckReport};
pub use corpus::{Corpus, Document, Manifest, SourceRecord};
pub use dictionary::{build, literal_only_lexicon, BuildStats, Policy};
pub use music::{MusicCorpus, MusicStats};

use pianosteno_model::{ContentHash, Error, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparisonRow {
    pub policy: String,
    pub bundle_id: String,
    pub hash: String,
    pub entries: usize,
    pub words: usize,
    pub coverage: f64,
    pub cells_per_word: f64,
    pub payload_reduction_pct: f64,
    pub chars_per_min_theoretical: f64,
    pub transition_cost_before: f64,
    pub transition_cost_after: f64,
    pub valid: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompilationReport {
    pub schema_version: u32,
    pub seed: u64,
    pub iterations: usize,
    pub bpm: u16,
    pub manifest_hash: ContentHash,
    pub train_documents: Vec<String>,
    pub heldout_documents: Vec<String>,
    pub literal_baseline: benchmark::Aggregate,
    pub rows: Vec<ComparisonRow>,
    pub checks: Vec<CheckReport>,
    pub note: String,
}

const COMPILE_NOTE: &str = "Theoretical chars/min assumes continuous execution without thinking pauses or errors. Coverage and beats are measured on held-out public-domain fiction; FrequencyWords is conversational subtitles. Not a human-speed or learning claim.";

/// Build the three compared policies. Every bundle must pass the independent
/// checker; a failed bundle is returned as an error, not silently dropped.
pub fn compile(
    root: &Path,
    seed: u64,
    iterations: usize,
    bpm: u16,
) -> Result<(CompilationReport, Vec<DictionaryBundle>)> {
    let corpus = Corpus::load(root)?;
    let manifest_hash = corpus.manifest_hash()?;
    let literal_baseline = literal_baseline(&corpus, bpm)?;
    let (rows, checks, bundles) = run_policies(&corpus, seed, iterations, bpm)?;
    let report = CompilationReport {
        schema_version: 1,
        seed,
        iterations,
        bpm,
        manifest_hash,
        train_documents: corpus.manifest.train_documents.clone(),
        heldout_documents: corpus.manifest.heldout_documents.clone(),
        literal_baseline,
        rows,
        checks,
        note: COMPILE_NOTE.into(),
    };
    Ok((report, bundles))
}

fn literal_baseline(corpus: &Corpus, bpm: u16) -> Result<benchmark::Aggregate> {
    let literal = literal_only_lexicon("universal-literal-v1")?;
    let metrics = evaluate(
        &literal,
        &corpus.train_docs(),
        &corpus.heldout_docs(),
        bpm,
        3,
        2000,
    )?;
    Ok(metrics.aggregate_heldout)
}

fn run_policies(
    corpus: &Corpus,
    seed: u64,
    iterations: usize,
    bpm: u16,
) -> Result<(Vec<ComparisonRow>, Vec<CheckReport>, Vec<DictionaryBundle>)> {
    let mut bundles = Vec::new();
    let mut rows = Vec::new();
    let mut checks = Vec::new();
    for policy in [Policy::Frequency, Policy::Benefit, Policy::TransitionAware] {
        let b = DictionaryBundle::build(corpus, policy, seed, iterations, bpm)?;
        let r = verify_bundle(&b);
        if !r.valid {
            return Err(Error::Validation(format!(
                "bundle {} failed independent checker: {:?}",
                b.bundle_id, r.violations
            )));
        }
        rows.push(comparison_row(&b, &r));
        checks.push(r);
        bundles.push(b);
    }
    Ok((rows, checks, bundles))
}

fn comparison_row(b: &DictionaryBundle, r: &CheckReport) -> ComparisonRow {
    let s = b.summary();
    ComparisonRow {
        policy: s.policy.clone(),
        bundle_id: s.bundle_id.clone(),
        hash: s.hash.clone(),
        entries: s.entries,
        words: s.words,
        coverage: s.heldout_coverage,
        cells_per_word: s.heldout_cells_per_word,
        payload_reduction_pct: s.heldout_payload_reduction_pct,
        chars_per_min_theoretical: s.heldout_chars_per_min_theoretical,
        transition_cost_before: s.transition_cost_before,
        transition_cost_after: s.transition_cost_after,
        valid: r.valid,
    }
}

/// Compile and atomically write report and bundles under `out_dir`.
pub fn compile_and_write(
    root: &Path,
    out_dir: &Path,
    seed: u64,
    iterations: usize,
    bpm: u16,
) -> Result<CompilationReport> {
    let (report, bundles) = compile(root, seed, iterations, bpm)?;
    std::fs::create_dir_all(out_dir)?;
    for b in &bundles {
        b.write(&out_dir.join(format!("{}.json", b.bundle_id)))?;
    }
    let tmp = out_dir.join("compilation.json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(&report)
            .map_err(|e| Error::Serialization(format!("report: {e}")))?,
    )?;
    std::fs::rename(tmp, out_dir.join("compilation.json"))?;
    Ok(report)
}

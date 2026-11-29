//! Offline evaluation. Metrics are measured on held-out documents and are not
//! claims about human typing speed.

use crate::corpus::Document;
use pianosteno_model::TokenKind;
use pianosteno_model::{Error, Result};
use pianosteno_stenocode::{base_chars, Codec, Lexicon};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[path = "benchmark_scan.rs"]
mod scan;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocMetrics {
    pub doc_id: String,
    pub title: String,
    pub chars: usize,
    pub words: usize,
    pub dictionary_coverage: f64,
    pub dictionary_cells: u64,
    pub literal_cells: u64,
    pub beats: f64,
    pub seconds_at_bpm: f64,
    pub cells_per_word: f64,
    pub chars_per_min_theoretical: f64,
    pub wpm_standard_theoretical: f64,
    pub exact_prefix_cells: Option<u64>,
    pub exact_prefix_chars: usize,
    pub exact_prefix_matches_estimate: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricsReport {
    pub bpm: u16,
    pub beats_per_cell: u8,
    pub evaluation_method: String,
    pub dictionary_entries: usize,
    pub dictionary_word_entries: usize,
    pub train: Vec<DocMetrics>,
    pub heldout: Vec<DocMetrics>,
    pub aggregate_heldout: Aggregate,
    pub aggregate_train: Aggregate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Aggregate {
    pub chars: usize,
    pub words: usize,
    pub coverage: f64,
    pub dictionary_cells: u64,
    pub literal_cells: u64,
    pub beats: f64,
    pub cells_per_word: f64,
    pub payload_reduction_pct: f64,
    pub chars_per_min_theoretical: f64,
}

pub fn evaluate(
    lexicon: &Lexicon,
    train: &[&Document],
    heldout: &[&Document],
    bpm: u16,
    beats_per_cell: u8,
    exact_prefix_chars: usize,
) -> Result<MetricsReport> {
    let codec = Codec::new(lexicon.clone())?;
    let base: HashSet<char> = base_chars().into_iter().collect();
    let lookup = build_lookup(lexicon);
    let train_m = scan_docs(
        train,
        &codec,
        &lookup,
        &base,
        bpm,
        beats_per_cell,
        exact_prefix_chars,
    )?;
    let held_m = scan_docs(
        heldout,
        &codec,
        &lookup,
        &base,
        bpm,
        beats_per_cell,
        exact_prefix_chars,
    )?;
    let agg_train = aggregate(&train_m, bpm, beats_per_cell);
    let agg_held = aggregate(&held_m, bpm, beats_per_cell);
    Ok(MetricsReport {
        bpm,
        beats_per_cell,
        evaluation_method: "whole-word token cost with exact encoder check on a prefix; not a human timing measurement".into(),
        dictionary_entries: lexicon.entries.len(),
        dictionary_word_entries: lexicon
            .entries
            .iter()
            .filter(|e| e.kind == TokenKind::Word)
            .count(),
        train: train_m,
        heldout: held_m,
        aggregate_heldout: agg_held,
        aggregate_train: agg_train,
    })
}

fn build_lookup(lexicon: &Lexicon) -> BTreeMap<String, usize> {
    let mut lookup: BTreeMap<String, usize> = BTreeMap::new();
    for e in &lexicon.entries {
        if e.kind == TokenKind::Control || e.kind == TokenKind::Space {
            continue;
        }
        let l = e.literal.to_lowercase();
        lookup
            .entry(l)
            .and_modify(|v| *v = (*v).min(e.code.len()))
            .or_insert(e.code.len());
    }
    lookup
}

fn scan_docs(
    docs: &[&Document],
    codec: &Codec,
    lookup: &BTreeMap<String, usize>,
    base: &HashSet<char>,
    bpm: u16,
    beats_per_cell: u8,
    exact_prefix_chars: usize,
) -> Result<Vec<DocMetrics>> {
    docs.iter()
        .map(|d| {
            scan::doc_metrics(
                d,
                codec,
                lookup,
                base,
                bpm,
                beats_per_cell,
                exact_prefix_chars,
            )
        })
        .collect()
}

fn aggregate(docs: &[DocMetrics], _bpm: u16, _beats_per_cell: u8) -> Aggregate {
    let chars: usize = docs.iter().map(|d| d.chars).sum();
    let words: usize = docs.iter().map(|d| d.words).sum();
    let dict: u64 = docs.iter().map(|d| d.dictionary_cells).sum();
    let lit: u64 = docs.iter().map(|d| d.literal_cells).sum();
    let beats: f64 = docs.iter().map(|d| d.beats).sum();
    let seconds: f64 = docs.iter().map(|d| d.seconds_at_bpm).sum();
    let minutes = (seconds / 60.0).max(1e-9);
    let covered: f64 = docs
        .iter()
        .map(|d| d.dictionary_coverage * d.words as f64)
        .sum();
    Aggregate {
        chars,
        words,
        coverage: if words == 0 {
            0.0
        } else {
            covered / words as f64
        },
        dictionary_cells: dict,
        literal_cells: lit,
        beats,
        cells_per_word: if words == 0 {
            0.0
        } else {
            dict as f64 / words as f64
        },
        payload_reduction_pct: if lit == 0 {
            0.0
        } else {
            100.0 * (1.0 - dict as f64 / lit as f64)
        },
        chars_per_min_theoretical: chars as f64 / minutes,
    }
}

/// Reject a bundle whose metrics claim impossible coverage.
pub fn validate_metrics(m: &MetricsReport) -> Result<()> {
    if m.bpm == 0 || m.bpm > 400 {
        return Err(Error::Validation("metric bpm out of range".into()));
    }
    for d in m.train.iter().chain(m.heldout.iter()) {
        if !(0.0..=1.0).contains(&d.dictionary_coverage) {
            return Err(Error::Validation("coverage outside [0,1]".into()));
        }
        if d.dictionary_cells == 0 && d.chars > 0 {
            return Err(Error::Validation("zero cells for nonempty document".into()));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "benchmark_tests.rs"]
mod tests;

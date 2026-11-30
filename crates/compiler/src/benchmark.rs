//! Offline evaluation. Every number is a measured full-document property of the
//! real encoder and the production decoder; nothing is a prefix estimate.

use crate::corpus::Document;
use pianosteno_model::TokenKind;
use pianosteno_model::{Error, Result};
use pianosteno_stenocode::{Codec, Lexicon};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[path = "benchmark_scan.rs"]
mod scan;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocMetrics {
    pub doc_id: String,
    pub source_id: String,
    pub title: String,
    pub chars: usize,
    pub words: usize,
    /// Cells of the encoded body of the whole document.
    pub payload_cells: u64,
    /// Cells of the explicit `F0` terminator, including its phase bridge.
    pub end_cells: u64,
    /// `payload_cells + end_cells`, the complete outline length.
    pub exact_cells: u64,
    /// Cells the same text costs with literal-only outlines.
    pub literal_payload_cells: u64,
    /// The document was encoded and decoded back to identical text.
    pub roundtrip_ok: bool,
    /// Why the round trip failed, when it did.
    pub error: Option<String>,
    /// Words absent from the lexicon, counted after lowercasing for lookup.
    pub oov_words: usize,
    pub uppercase_chars: usize,
    pub whitespace_chars: usize,
    pub punctuation_chars: usize,
    /// `F1` escape cells used by the encoded body.
    pub escape_cells: u64,
    pub beats: f64,
    pub seconds_at_bpm: f64,
    pub cells_per_word: f64,
    pub chars_per_min_theoretical: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricsReport {
    pub bpm: u16,
    pub beats_per_cell: u8,
    pub evaluation_method: String,
    pub dictionary_entries: usize,
    pub dictionary_word_entries: usize,
    /// `"document"`: the split is by document, not by disjoint genre/author.
    pub split_kind: String,
    pub train_authors: BTreeSet<String>,
    pub heldout_authors: BTreeSet<String>,
    pub data_provenance: String,
    /// Explicitly not achieved with this corpus; never silently claimed.
    pub disjoint_genre_author_split: String,
    pub train: Vec<DocMetrics>,
    pub heldout: Vec<DocMetrics>,
    pub aggregate_heldout: Aggregate,
    pub aggregate_train: Aggregate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Aggregate {
    pub chars: usize,
    pub words: usize,
    /// Fraction of words present in the lexicon (`1 - oov_words / words`).
    pub coverage: f64,
    pub exact_cells: u64,
    pub payload_cells: u64,
    pub end_cells: u64,
    pub literal_payload_cells: u64,
    pub payload_reduction_pct: f64,
    pub oov_words: usize,
    pub escape_cells: u64,
    pub roundtrip_ok: bool,
    pub beats: f64,
    pub seconds_at_bpm: f64,
    pub cells_per_word: f64,
    pub chars_per_min_theoretical: f64,
}

pub fn evaluate(
    lexicon: &Lexicon,
    train: &[&Document],
    heldout: &[&Document],
    bpm: u16,
    beats_per_cell: u8,
    split_kind: &str,
    data_provenance: &str,
) -> Result<MetricsReport> {
    let codec = Codec::new(lexicon.clone())?;
    let lookup = build_lookup(lexicon);
    let train_m = scan_docs(train, &codec, &lookup, bpm, beats_per_cell)?;
    let held_m = scan_docs(heldout, &codec, &lookup, bpm, beats_per_cell)?;
    let agg_train = aggregate(&train_m);
    let agg_held = aggregate(&held_m);
    Ok(MetricsReport {
        bpm,
        beats_per_cell,
        evaluation_method: "exact full-document encode + production decode round-trip; theoretical tempo only; not human timing".into(),
        dictionary_entries: lexicon.entries.len(),
        dictionary_word_entries: lexicon
            .entries
            .iter()
            .filter(|e| e.kind == TokenKind::Word)
            .count(),
        split_kind: split_kind.into(),
        train_authors: authors(train),
        heldout_authors: authors(heldout),
        data_provenance: data_provenance.into(),
        disjoint_genre_author_split: "NOT_RUN (requires the licensed repertoire in #10)".into(),
        train: train_m,
        heldout: held_m,
        aggregate_heldout: agg_held,
        aggregate_train: agg_train,
    })
}

fn authors(docs: &[&Document]) -> BTreeSet<String> {
    docs.iter()
        .map(|d| d.source_id.clone())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Literal literals by lowercase form. Only exact lexicon literals (and their
/// aliases) count as covered; nothing is stemmed or guessed.
fn build_lookup(lexicon: &Lexicon) -> BTreeMap<String, ()> {
    let mut lookup = BTreeMap::new();
    for e in &lexicon.entries {
        if e.kind == TokenKind::Control || e.kind == TokenKind::Space {
            continue;
        }
        for literal in std::iter::once(&e.literal).chain(e.aliases.iter()) {
            lookup.insert(literal.to_lowercase(), ());
        }
    }
    lookup
}

fn scan_docs(
    docs: &[&Document],
    codec: &Codec,
    lookup: &BTreeMap<String, ()>,
    bpm: u16,
    beats_per_cell: u8,
) -> Result<Vec<DocMetrics>> {
    docs.iter()
        .map(|d| scan::doc_metrics(d, codec, lookup, bpm, beats_per_cell))
        .collect()
}

fn aggregate(docs: &[DocMetrics]) -> Aggregate {
    let mut out = Aggregate {
        roundtrip_ok: !docs.is_empty(),
        ..Aggregate::default()
    };
    for d in docs {
        out.chars += d.chars;
        out.words += d.words;
        out.exact_cells += d.exact_cells;
        out.payload_cells += d.payload_cells;
        out.end_cells += d.end_cells;
        out.literal_payload_cells += d.literal_payload_cells;
        out.oov_words += d.oov_words;
        out.escape_cells += d.escape_cells;
        out.beats += d.beats;
        out.seconds_at_bpm += d.seconds_at_bpm;
        out.roundtrip_ok &= d.roundtrip_ok;
    }
    out.coverage = if out.words == 0 {
        0.0
    } else {
        1.0 - out.oov_words as f64 / out.words as f64
    };
    out.payload_reduction_pct = if out.literal_payload_cells == 0 {
        0.0
    } else {
        100.0 * (1.0 - out.payload_cells as f64 / out.literal_payload_cells as f64)
    };
    out.cells_per_word = if out.words == 0 {
        0.0
    } else {
        out.exact_cells as f64 / out.words as f64
    };
    let minutes = (out.seconds_at_bpm / 60.0).max(1e-9);
    out.chars_per_min_theoretical = out.chars as f64 / minutes;
    out
}

/// Reject a report whose numbers cannot be true.
pub fn validate_metrics(m: &MetricsReport) -> Result<()> {
    if m.bpm == 0 || m.bpm > 400 {
        return Err(Error::Validation("metric bpm out of range".into()));
    }
    for d in m.train.iter().chain(m.heldout.iter()) {
        if d.chars == 0 {
            continue;
        }
        if !d.roundtrip_ok {
            return Err(Error::Validation(format!(
                "document {} does not round-trip: {}",
                d.doc_id,
                d.error.as_deref().unwrap_or("unknown")
            )));
        }
        if d.exact_cells == 0 || d.payload_cells + d.end_cells != d.exact_cells {
            return Err(Error::Validation(format!(
                "document {} has inconsistent cell counts",
                d.doc_id
            )));
        }
        if d.payload_cells > d.literal_payload_cells {
            return Err(Error::Validation(format!(
                "document {} costs more than the literal baseline",
                d.doc_id
            )));
        }
        if d.oov_words > d.words {
            return Err(Error::Validation(format!(
                "document {} claims more OOV words than words",
                d.doc_id
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "benchmark_tests.rs"]
mod tests;

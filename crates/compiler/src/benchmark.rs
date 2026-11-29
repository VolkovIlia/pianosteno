//! Offline evaluation. Metrics are measured on held-out documents and are not
//! claims about human typing speed.

use crate::corpus::{tokenize_words, Document};
use pianosteno_model::TokenKind;
use pianosteno_model::{Error, Result};
use pianosteno_stenocode::{base_chars, Codec, Lexicon};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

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
    let train_m: Vec<DocMetrics> = train
        .iter()
        .map(|d| {
            doc_metrics(
                d,
                &codec,
                &lookup,
                &base,
                bpm,
                beats_per_cell,
                exact_prefix_chars,
            )
        })
        .collect::<Result<_>>()?;
    let held_m: Vec<DocMetrics> = heldout
        .iter()
        .map(|d| {
            doc_metrics(
                d,
                &codec,
                &lookup,
                &base,
                bpm,
                beats_per_cell,
                exact_prefix_chars,
            )
        })
        .collect::<Result<_>>()?;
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

fn doc_metrics(
    doc: &Document,
    codec: &Codec,
    lookup: &BTreeMap<String, usize>,
    base: &HashSet<char>,
    bpm: u16,
    beats_per_cell: u8,
    exact_prefix_chars: usize,
) -> Result<DocMetrics> {
    let words = tokenize_words(&doc.text);
    let word_count = words.len();
    let mut matched = 0usize;
    let mut dict_cells = 0u64;
    let mut lit_cells = 0u64;
    let mut prev_word = false;
    // Approximate punctuation by scanning characters between words. This is a
    // deliberate whole-token estimate; the exact prefix check below catches
    // gross disagreement with the real encoder.
    for w in &words {
        let lower = w.to_lowercase();
        let lit = literal_word_cost(&lower, base);
        lit_cells += lit;
        if let Some(c) = lookup.get(&lower) {
            matched += 1;
            dict_cells += *c as u64;
        } else {
            dict_cells += lit;
        }
        if prev_word {
            dict_cells += 1; // explicit space
            lit_cells += 1;
        }
        prev_word = true;
    }
    // Add punctuation/space characters not covered by word tokens.
    let nonword_chars = doc
        .text
        .chars()
        .filter(|c| !c.is_alphabetic() && *c != '-' && *c != '\u{0301}' && !c.is_whitespace())
        .count();
    dict_cells += nonword_chars as u64 * 2;
    lit_cells += nonword_chars as u64 * 2;
    let chars = doc.text.chars().count();
    let beats = dict_cells as f64 * beats_per_cell as f64;
    let seconds = beats * 60.0 / bpm as f64;
    let minutes = (seconds / 60.0).max(1e-9);
    let exact_prefix_chars = exact_prefix_chars.min(chars);
    let prefix: String = doc.text.chars().take(exact_prefix_chars).collect();
    let exact_prefix_cells = if prefix.is_empty() {
        None
    } else {
        Some(codec.encode(&prefix)?.chars().count() as u64)
    };
    let prefix_words = tokenize_words(&prefix);
    let mut est_prefix = 0u64;
    let mut prev = false;
    for w in &prefix_words {
        let lower = w.to_lowercase();
        est_prefix += lookup
            .get(&lower)
            .copied()
            .unwrap_or_else(|| literal_word_cost(&lower, base) as usize)
            as u64;
        if prev {
            est_prefix += 1;
        }
        prev = true;
    }
    let exact_prefix_matches_estimate = exact_prefix_cells
        .map(|c| c.abs_diff(est_prefix) <= (est_prefix / 4).max(4))
        .unwrap_or(true);
    let coverage = if word_count == 0 {
        0.0
    } else {
        matched as f64 / word_count as f64
    };
    Ok(DocMetrics {
        doc_id: doc.id.clone(),
        title: doc.title.clone(),
        chars,
        words: word_count,
        dictionary_coverage: coverage,
        dictionary_cells: dict_cells,
        literal_cells: lit_cells,
        beats,
        seconds_at_bpm: seconds,
        cells_per_word: if word_count == 0 {
            0.0
        } else {
            dict_cells as f64 / word_count as f64
        },
        chars_per_min_theoretical: chars as f64 / minutes,
        wpm_standard_theoretical: (chars as f64 / 5.0) / minutes,
        exact_prefix_cells,
        exact_prefix_chars,
        exact_prefix_matches_estimate,
    })
}

fn literal_word_cost(word: &str, base: &HashSet<char>) -> u64 {
    word.chars()
        .map(|c| if base.contains(&c) { 3 } else { 8 })
        .sum()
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
mod tests {
    use super::*;
    use crate::dictionary::{build, Policy};
    use std::collections::BTreeMap;

    fn doc(id: &str, text: &str) -> Document {
        Document {
            id: id.into(),
            title: id.into(),
            text: text.into(),
            source_id: "test".into(),
            sha256: String::new(),
        }
    }

    #[test]
    fn evaluation_is_deterministic_and_coverage_bounded() {
        let mut words = BTreeMap::new();
        for (i, w) in ["я", "не", "знаю", "привет", "мир"].iter().enumerate() {
            words.insert((*w).into(), 100 - i as u64);
        }
        let b = build(crate::dictionary::BuildRequest {
            words: &words,
            bigrams: &BTreeMap::new(),
            policy: Policy::Benefit,
            seed: 1,
            version: "test",
            source_id: "test",
            iterations: 0,
        })
        .unwrap();
        let d = doc("d1", "я не знаю привет мир");
        let a = evaluate(&b.lexicon, &[&d], &[&d], 72, 3, 10).unwrap();
        let c = evaluate(&b.lexicon, &[&d], &[&d], 72, 3, 10).unwrap();
        assert_eq!(a, c);
        assert!(a.aggregate_heldout.coverage > 0.9);
    }

    #[test]
    fn literal_baseline_is_larger_than_optimized() {
        let mut words = BTreeMap::new();
        for (i, w) in ["я", "не", "знаю", "привет", "мир"].iter().enumerate() {
            words.insert((*w).into(), 100 - i as u64);
        }
        let b = build(crate::dictionary::BuildRequest {
            words: &words,
            bigrams: &BTreeMap::new(),
            policy: Policy::Benefit,
            seed: 1,
            version: "test",
            source_id: "test",
            iterations: 0,
        })
        .unwrap();
        let lit = crate::dictionary::literal_only_lexicon("lit").unwrap();
        let d = doc("d1", "привет мир ".repeat(20).as_str());
        let opt = evaluate(&b.lexicon, &[&d], &[&d], 72, 3, 10).unwrap();
        let base = evaluate(&lit, &[&d], &[&d], 72, 3, 10).unwrap();
        assert!(opt.aggregate_heldout.dictionary_cells < base.aggregate_heldout.dictionary_cells);
    }
}

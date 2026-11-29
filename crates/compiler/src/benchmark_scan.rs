//! Per-document metric scanning: token costs, literals and the exact-prefix
//! cross-check. Pure computation over already-loaded documents.

use super::DocMetrics;
use crate::corpus::{tokenize_words, Document};
use pianosteno_model::Result;
use pianosteno_stenocode::Codec;
use std::collections::{BTreeMap, HashSet};

pub(super) fn doc_metrics(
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
    let (matched, mut dict_cells, mut lit_cells) = word_cells(&words, lookup, base);
    let nonword_chars = nonword_chars(&doc.text);
    dict_cells += nonword_chars as u64 * 2;
    lit_cells += nonword_chars as u64 * 2;
    let chars = doc.text.chars().count();
    let beats = dict_cells as f64 * beats_per_cell as f64;
    let seconds = beats * 60.0 / bpm as f64;
    let minutes = (seconds / 60.0).max(1e-9);
    let (exact_prefix_cells, exact_prefix_chars, exact_prefix_matches_estimate) =
        prefix_check(codec, &doc.text, chars, exact_prefix_chars, lookup, base)?;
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

/// Return (matched words, dictionary cells, literal cells) for one document.
fn word_cells(
    words: &[String],
    lookup: &BTreeMap<String, usize>,
    base: &HashSet<char>,
) -> (usize, u64, u64) {
    let mut matched = 0usize;
    let mut dict_cells = 0u64;
    let mut lit_cells = 0u64;
    let mut prev_word = false;
    for w in words {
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
    (matched, dict_cells, lit_cells)
}

/// Approximate punctuation by scanning characters between words. This is a
/// deliberate whole-token estimate; the exact prefix check catches gross
/// disagreement with the real encoder.
fn nonword_chars(text: &str) -> usize {
    text.chars()
        .filter(|c| !c.is_alphabetic() && *c != '-' && *c != '\u{0301}' && !c.is_whitespace())
        .count()
}

fn encode_prefix(codec: &Codec, prefix: &str) -> Result<Option<u64>> {
    if prefix.is_empty() {
        Ok(None)
    } else {
        Ok(Some(codec.encode(prefix)?.chars().count() as u64))
    }
}

fn prefix_check(
    codec: &Codec,
    text: &str,
    chars: usize,
    limit: usize,
    lookup: &BTreeMap<String, usize>,
    base: &HashSet<char>,
) -> Result<(Option<u64>, usize, bool)> {
    let limit = limit.min(chars);
    let prefix: String = text.chars().take(limit).collect();
    let cells = encode_prefix(codec, &prefix)?;
    let est = prefix_estimate(&prefix, lookup, base);
    let matches = cells
        .map(|c| c.abs_diff(est) <= (est / 4).max(4))
        .unwrap_or(true);
    Ok((cells, limit, matches))
}

fn prefix_estimate(prefix: &str, lookup: &BTreeMap<String, usize>, base: &HashSet<char>) -> u64 {
    let prefix_words = tokenize_words(prefix);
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
    est_prefix
}

fn literal_word_cost(word: &str, base: &HashSet<char>) -> u64 {
    word.chars()
        .map(|c| if base.contains(&c) { 3 } else { 8 })
        .sum()
}

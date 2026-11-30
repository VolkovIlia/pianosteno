//! Per-document metrics: one real encode, one real production decode, exact
//! character classes. No estimates and no prefix sampling.

use super::DocMetrics;
use crate::corpus::{tokenize_words, Document};
use pianosteno_model::Result;
use pianosteno_stenocode::Codec;
use std::collections::BTreeMap;

pub(super) fn doc_metrics(
    doc: &Document,
    codec: &Codec,
    lookup: &BTreeMap<String, ()>,
    bpm: u16,
    beats_per_cell: u8,
) -> Result<DocMetrics> {
    let text = &doc.text;
    let chars = text.chars().count();
    let words = tokenize_words(text);

    let (payload_cells, end_cells, roundtrip_ok, error, escape_cells) =
        match codec.encode_parts(text) {
            Ok((body, end)) => {
                let payload_cells = body.chars().count() as u64;
                let end_cells = end.chars().count() as u64;
                let mut digits = body.clone();
                digits.push_str(&end);
                let decoded = codec.decode_production_text(&digits);
                let roundtrip_ok = matches!(&decoded, Ok(d) if d == text);
                let error = match &decoded {
                    Ok(_) if roundtrip_ok => None,
                    Ok(_) => Some("production decode produced different text".to_string()),
                    Err(e) => Some(e.to_string()),
                };
                let escape_cells = match codec.decode_v1(&digits) {
                    Ok(events) => events
                        .iter()
                        .filter(|e| match e {
                            pianosteno_stenocode::DecodeEvent::Text { code, .. } => {
                                code.starts_with("F1")
                            }
                            _ => false,
                        })
                        .count() as u64,
                    Err(_) => 0,
                };
                (payload_cells, end_cells, roundtrip_ok, error, escape_cells)
            }
            Err(e) => (0, 0, false, Some(e.to_string()), 0),
        };
    let exact_cells = payload_cells + end_cells;
    let literal_payload_cells = codec.literal_payload_cells(text).unwrap_or(0);

    let oov_words = words
        .iter()
        .filter(|w| !lookup.contains_key(&w.to_lowercase()))
        .count();
    let uppercase_chars = text.chars().filter(|c| c.is_uppercase()).count();
    let whitespace_chars = text.chars().filter(|c| c.is_whitespace()).count();
    let punctuation_chars = text
        .chars()
        .filter(|c| !c.is_alphanumeric() && !c.is_whitespace())
        .count();

    let beats = exact_cells as f64 * beats_per_cell as f64;
    let seconds = beats * 60.0 / bpm as f64;
    let minutes = (seconds / 60.0).max(1e-9);
    Ok(DocMetrics {
        doc_id: doc.id.clone(),
        source_id: doc.source_id.clone(),
        title: doc.title.clone(),
        chars,
        words: words.len(),
        payload_cells,
        end_cells,
        exact_cells,
        literal_payload_cells,
        roundtrip_ok,
        error,
        oov_words,
        uppercase_chars,
        whitespace_chars,
        punctuation_chars,
        escape_cells,
        beats,
        seconds_at_bpm: seconds,
        cells_per_word: if words.is_empty() {
            0.0
        } else {
            exact_cells as f64 / words.len() as f64
        },
        chars_per_min_theoretical: chars as f64 / minutes,
    })
}

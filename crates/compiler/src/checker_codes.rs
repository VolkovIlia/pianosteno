//! Lexicon code checks: prefix freedom, fixed-length families, literals and
//! the mandatory fallback table.

use super::CheckReport;
use crate::bundle::DictionaryBundle;
use pianosteno_model::TokenKind;
use pianosteno_stenocode::{base_chars, LexiconEntry, CADENCE, HEX, PUNCT};
use std::collections::BTreeMap;

pub(super) fn verify_codes(b: &DictionaryBundle, r: &mut CheckReport) {
    r.mark("prefix_free");
    let codes = sorted_codes(b);
    r.counts.entries = b.lexicon.entries.len();
    r.counts.word_entries = b
        .lexicon
        .entries
        .iter()
        .filter(|e| e.kind == TokenKind::Word)
        .count();
    for w in codes.windows(2) {
        if w[1].starts_with(w[0]) {
            r.add("prefix_free", format!("{} is a prefix of {}", w[0], w[1]));
        }
    }
    for e in &b.lexicon.entries {
        check_entry(e, r);
    }
}

fn sorted_codes(b: &DictionaryBundle) -> Vec<&str> {
    let mut codes: Vec<&str> = b.lexicon.entries.iter().map(|e| e.code.as_str()).collect();
    codes.sort_unstable();
    codes.dedup();
    codes
}

fn expected_len(code: &str) -> Option<usize> {
    match code.chars().next().unwrap() {
        '0'..='7' => Some(1),
        '8'..='B' => Some(2),
        'C'..='D' => Some(3),
        'E' => Some(3),
        'F' => match code.chars().nth(1) {
            Some('2'..='7') => Some(2),
            Some('8'..='D') => Some(5),
            _ => None,
        },
        _ => None,
    }
}

fn check_entry(e: &LexiconEntry, r: &mut CheckReport) {
    if e.code.is_empty() || !e.code.chars().all(|c| HEX.contains(c)) {
        r.add("code_alphabet", format!("bad code {:?}", e.code));
        return;
    }
    if expected_len(&e.code) != Some(e.code.len()) {
        r.add(
            "code_length",
            format!(
                "code {} length {} has no valid fixed-length family",
                e.code,
                e.code.len()
            ),
        );
    }
    if e.kind == TokenKind::Control {
        if !matches!(e.code.as_str(), "F2" | "F3" | "F4" | "F5" | "F6" | "F7") {
            r.add("controls", format!("unknown control {}", e.code));
        }
    } else if e.literal.is_empty() {
        r.add("literal", format!("empty literal for {}", e.code));
    } else if e.literal.chars().count() > 1 && e.literal.chars().any(|c| CADENCE.contains(c)) {
        r.add(
            "cadence_literal",
            format!("multi-char literal embeds cadence in {}", e.code),
        );
    }
}

pub(super) fn verify_mandatory(b: &DictionaryBundle, r: &mut CheckReport) {
    r.mark("mandatory_fallback");
    let by_code: BTreeMap<&str, &LexiconEntry> = b
        .lexicon
        .entries
        .iter()
        .map(|e| (e.code.as_str(), e))
        .collect();
    if by_code.get("0").map(|e| e.literal.as_str()) != Some(" ") {
        r.add(
            "mandatory_fallback",
            "space code 0 is missing or not a space",
        );
    }
    let base = base_chars();
    for (i, c) in base.iter().enumerate() {
        let code = format!("E{i:02X}");
        if by_code.get(code.as_str()).map(|e| e.literal.as_str()) != Some(c.to_string().as_str()) {
            r.add(
                "mandatory_fallback",
                format!("base literal {c:?} missing at {code}"),
            );
        }
    }
    for (i, c) in PUNCT.iter().enumerate() {
        let code = format!("{:02X}", 0x80 + i);
        if by_code.get(code.as_str()).map(|e| e.literal.as_str()) != Some(c.to_string().as_str()) {
            r.add(
                "mandatory_fallback",
                format!("punctuation {c:?} missing at {code}"),
            );
        }
    }
    for code in ["F2", "F3", "F4", "F5", "F6", "F7"] {
        if !by_code.contains_key(code) {
            r.add("mandatory_fallback", format!("control {code} missing"));
        }
    }
    // F0/F1 are decoder opcodes and must not be regular entries.
    for code in ["F0", "F1"] {
        if by_code.contains_key(code) {
            r.add("mandatory_fallback", format!("{code} must remain reserved"));
        }
    }
}

//! Independent bundle verifier. It recomputes structural facts from serialized
//! cells and codes instead of trusting the builder's stored report.

use crate::benchmark::validate_metrics;
use crate::bundle::{CellSnapshot, DictionaryBundle};
use pianosteno_model::RuleSeverity;
use pianosteno_model::TokenKind;
use pianosteno_stenocode::{base_chars, CADENCE, HEX, PUNCT};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckViolation {
    pub check: String,
    pub severity: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckCounts {
    pub entries: usize,
    pub word_entries: usize,
    pub cells: usize,
    pub unique_cells: usize,
    pub internal_steps: u64,
    pub adjacent_pairs: u64,
    pub rejected_deletions: u64,
    pub rejected_insertions: u64,
    pub rejected_substitutions: u64,
    pub rejected_shifts: u64,
    pub undetected_shifts: u64,
    pub fingerprint_steps: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckReport {
    pub valid: bool,
    pub bundle_hash: String,
    pub checks: Vec<String>,
    pub violations: Vec<CheckViolation>,
    pub counts: CheckCounts,
}

impl CheckReport {
    fn add(&mut self, check: &str, detail: impl Into<String>) {
        self.violations.push(CheckViolation {
            check: check.into(),
            severity: "hard".into(),
            detail: detail.into(),
        });
    }
    fn mark(&mut self, check: &str) {
        if !self.checks.iter().any(|c| c == check) {
            self.checks.push(check.into());
        }
    }
}

pub fn verify_bundle(bundle: &DictionaryBundle) -> CheckReport {
    let mut r = CheckReport {
        valid: false,
        bundle_hash: bundle.hash.to_hex(),
        checks: Vec::new(),
        violations: Vec::new(),
        counts: CheckCounts::default(),
    };
    if let Err(e) = bundle.validate_hash() {
        r.add("hash", e.to_string());
    } else {
        r.mark("hash");
    }
    if let Err(e) = bundle.lexicon.validate() {
        r.add("lexicon_validate", e.to_string());
    } else {
        r.mark("lexicon_validate");
    }
    verify_codes(bundle, &mut r);
    verify_mandatory(bundle, &mut r);
    verify_cells(bundle, &mut r);
    verify_fingering(bundle, &mut r);
    if let Err(e) = validate_metrics(&bundle.metrics) {
        r.add("metrics", e.to_string());
    } else {
        r.mark("metrics");
    }
    r.valid = r.violations.is_empty();
    r
}

fn verify_codes(b: &DictionaryBundle, r: &mut CheckReport) {
    r.mark("prefix_free");
    let mut codes: Vec<&str> = b.lexicon.entries.iter().map(|e| e.code.as_str()).collect();
    codes.sort_unstable();
    codes.dedup();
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
        if e.code.is_empty() || !e.code.chars().all(|c| HEX.contains(c)) {
            r.add("code_alphabet", format!("bad code {:?}", e.code));
            continue;
        }
        let first = e.code.chars().next().unwrap();
        let expected = match first {
            '0'..='7' => Some(1),
            '8'..='B' => Some(2),
            'C'..='D' => Some(3),
            'E' => Some(3),
            'F' => match e.code.chars().nth(1) {
                Some('2'..='7') => Some(2),
                Some('8'..='D') => Some(5),
                _ => None,
            },
            _ => None,
        };
        if expected != Some(e.code.len()) {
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
}

fn verify_mandatory(b: &DictionaryBundle, r: &mut CheckReport) {
    r.mark("mandatory_fallback");
    let by_code: BTreeMap<&str, &pianosteno_stenocode::LexiconEntry> = b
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

fn onsets(c: &CellSnapshot) -> Vec<(u32, u8)> {
    let mut v: Vec<(u32, u8)> = c
        .right
        .iter()
        .enumerate()
        .map(|(i, p)| (i as u32, *p))
        .collect();
    v.extend(c.left_attacks.iter().map(|s| (*s as u32, c.bass)));
    v.sort_unstable();
    v
}

fn check_step(a: (u8, u8), b: (u8, u8)) -> std::result::Result<(), String> {
    let (l, rr) = a;
    let (l2, r2) = b;
    if !(l < rr && l2 < r2) {
        return Err(format!("voice order {a:?}->{b:?}"));
    }
    if (r2 as i16 - rr as i16).abs() > 8 || (l2 as i16 - l as i16).abs() > 7 {
        return Err(format!("leap {a:?}->{b:?}"));
    }
    let similar = (l2 as i16 - l as i16) * (r2 as i16 - rr as i16) > 0;
    let perfect = matches!((r2 as i16 - l2 as i16).rem_euclid(12), 0 | 7);
    if similar && perfect {
        return Err(format!("similar motion into perfect {a:?}->{b:?}"));
    }
    if rr % 12 == 11 && r2 as i16 - rr as i16 != 1 {
        return Err(format!("leading tone {a:?}->{b:?}"));
    }
    Ok(())
}

fn verify_cells(b: &DictionaryBundle, r: &mut CheckReport) {
    r.mark("cell_graph");
    r.mark("voice_leading");
    r.mark("mutations");
    if b.cells.len() != 64 {
        r.add(
            "cell_graph",
            format!("expected 64 cells, got {}", b.cells.len()),
        );
    }
    r.counts.cells = b.cells.len();
    let chord_pcs: [&[u8]; 4] = [&[0, 4, 7], &[5, 9, 0], &[7, 11, 2], &[0, 4, 7]];
    let mut per_phase: Vec<HashSet<Vec<(u32, u8)>>> = vec![HashSet::new(); 4];
    let mut book: Vec<Vec<&CellSnapshot>> = vec![Vec::new(); 4];
    for c in &b.cells {
        if c.phase >= 4 || c.digit >= 16 {
            r.add(
                "cell_graph",
                format!("cell identity out of range {}/{}", c.phase, c.digit),
            );
            continue;
        }
        book[c.phase as usize].push(c);
        let on = onsets(c);
        if !per_phase[c.phase as usize].insert(on) {
            r.add(
                "cell_graph",
                format!("duplicate observable signature in phase {}", c.phase),
            );
        }
        if c.left_attacks.first() != Some(&0) {
            r.add(
                "cell_graph",
                format!("cell {}/{} lacks bass at slot 0", c.phase, c.digit),
            );
        }
        if c.left_attacks.windows(2).any(|w| w[0] >= w[1]) {
            r.add(
                "cell_graph",
                format!("cell {}/{} bass attacks not increasing", c.phase, c.digit),
            );
        }
        if c.right.is_empty() {
            r.add(
                "cell_graph",
                format!("cell {}/{} has no RH notes", c.phase, c.digit),
            );
            continue;
        }
        let min = *c.right.iter().min().unwrap();
        let max = *c.right.iter().max().unwrap();
        if c.bass >= min || max > 108 {
            r.add(
                "cell_graph",
                format!("cell {}/{} hand order/range", c.phase, c.digit),
            );
        }
        if max.saturating_sub(min) > 9 {
            r.add(
                "cell_graph",
                format!("cell {}/{} RH span > 9", c.phase, c.digit),
            );
        }
        for p in c.right.iter().chain(std::iter::once(&c.bass)) {
            if !chord_pcs[c.phase as usize].contains(&(p % 12)) {
                r.add(
                    "cell_graph",
                    format!("cell {}/{} pitch {p} outside phase chord", c.phase, c.digit),
                );
            }
        }
    }
    for (p, row) in book.iter().enumerate() {
        if row.len() != 16 {
            r.add("cell_graph", format!("phase {p} has {} cells", row.len()));
        }
        if per_phase[p].len() != 16 {
            r.add(
                "cell_graph",
                format!("phase {p} has {} unique signatures", per_phase[p].len()),
            );
        }
    }
    // Recompute internal and adjacent voice-leading counts.
    let mut internal = 0u64;
    let mut adjacent = 0u64;
    for p in 0..4usize {
        for c in &book[p] {
            for w in c.right.windows(2) {
                if let Err(e) = check_step((c.bass, w[0]), (c.bass, w[1])) {
                    r.add("voice_leading", format!("cell {p}/{}: {e}", c.digit));
                }
                internal += 1;
            }
            for q in &book[(p + 1) % 4] {
                if let Err(e) = check_step((c.bass, *c.right.last().unwrap()), (q.bass, q.right[0]))
                {
                    r.add(
                        "voice_leading",
                        format!("edge {p}/{}->{}: {e}", c.digit, q.digit),
                    );
                }
                adjacent += 1;
            }
        }
    }
    r.counts.internal_steps = internal;
    r.counts.adjacent_pairs = adjacent;
    if internal != 320 {
        r.add(
            "voice_leading",
            format!("internal steps {internal}, expected 320 for R3"),
        );
    }
    if adjacent != 1024 {
        r.add(
            "voice_leading",
            format!("adjacent pairs {adjacent}, expected 1024"),
        );
    }
    // Hamming distance from the digit bits.
    let bits = |d: u8| {
        let a = (d >> 3) & 1;
        let bb = (d >> 2) & 1;
        let c = (d >> 1) & 1;
        let e = d & 1;
        [a, bb, c, e, a ^ bb ^ e, a ^ c ^ e, bb ^ c ^ e]
    };
    let mut min = 7u8;
    for i in 0..16u8 {
        for j in (i + 1)..16u8 {
            let a = bits(i);
            let bb = bits(j);
            min = min.min(a.iter().zip(bb.iter()).filter(|(x, y)| x != y).count() as u8);
        }
    }
    if min != 3 {
        r.add(
            "cell_graph",
            format!("R3 Hamming distance {min}, expected 3"),
        );
    }
    // Mutation audit.
    let mut del = 0u64;
    let mut ins = 0u64;
    let mut sub = 0u64;
    let mut shift = 0u64;
    let mut undet = 0u64;
    let slots = 6u32;
    let lookup: Vec<HashSet<Vec<(u32, u8)>>> = per_phase.clone();
    for p in 0..4usize {
        for c in &book[p] {
            let on = onsets(c);
            for (i, &(slot, pitch)) in on.iter().enumerate() {
                let rem: Vec<(u32, u8)> = on
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, v)| *v)
                    .collect();
                let mut sig = rem.clone();
                sig.sort_unstable();
                if !lookup[p].contains(&sig) {
                    del += 1;
                }
                for rep in 21u8..=108 {
                    if rep == pitch {
                        continue;
                    }
                    let mut v = rem.clone();
                    v.push((slot, rep));
                    v.sort_unstable();
                    if !lookup[p].contains(&v) {
                        sub += 1;
                    }
                }
                for other in 0..slots {
                    if other == slot {
                        continue;
                    }
                    let mut v = rem.clone();
                    v.push((other, pitch));
                    v.sort_unstable();
                    if lookup[p].contains(&v) {
                        undet += 1;
                    } else {
                        shift += 1;
                    }
                }
            }
            for slot in 0..slots {
                for pitch in 21u8..=108 {
                    let mut v = on.clone();
                    v.push((slot, pitch));
                    v.sort_unstable();
                    if !lookup[p].contains(&v) {
                        ins += 1;
                    }
                }
            }
        }
    }
    r.counts.rejected_deletions = del;
    r.counts.rejected_insertions = ins;
    r.counts.rejected_substitutions = sub;
    r.counts.rejected_shifts = shift;
    r.counts.undetected_shifts = undet;
    let m = &b.mutation_audit;
    if m.rejected_single_note_deletions != del
        || m.rejected_single_note_insertions != ins
        || m.rejected_same_slot_pitch_substitutions != sub
        || m.rejected_single_note_slot_shifts != shift
        || m.undetected_single_note_slot_shifts != undet
    {
        r.add(
            "mutations",
            format!(
                "stored audit {:?} disagrees with independent recompute del={del} ins={ins} sub={sub} shift={shift} undet={undet}",
                m
            ),
        );
    }
    r.counts.unique_cells = per_phase.iter().map(|s| s.len()).sum();
}

fn verify_fingering(b: &DictionaryBundle, r: &mut CheckReport) {
    r.mark("fingering");
    if b.fingering.steps.is_empty() {
        r.add("fingering", "empty fingering certificate");
        return;
    }
    if !b.fingering.unknown_finger_observation {
        r.add(
            "fingering",
            "certificate claims actual finger observation; MIDI cannot provide it",
        );
    }
    r.counts.fingerprint_steps = b.fingering.steps.len();
    for (i, s) in b.fingering.steps.iter().enumerate() {
        if s.fingers.len() != s.pitches.len() || s.pitches.is_empty() {
            r.add("fingering", format!("step {i} finger/pitch cardinality"));
            continue;
        }
        let set: BTreeSet<u8> = s.fingers.iter().copied().collect();
        if set.len() != s.fingers.len() || s.fingers.iter().any(|f| !(1..=5).contains(f)) {
            r.add(
                "fingering",
                format!("step {i} fingers not injective in 1..=5"),
            );
        }
        let ordered = match s.hand {
            pianosteno_model::Hand::Right => s.fingers.windows(2).all(|w| w[0] < w[1]),
            pianosteno_model::Hand::Left => s.fingers.windows(2).all(|w| w[0] > w[1]),
        };
        if !ordered {
            r.add(
                "fingering",
                format!("step {i} violates monotone hand order"),
            );
        }
    }
    if b.fingering.profile_id != b.profile_id {
        r.add(
            "fingering",
            format!(
                "fingerprint profile {} does not match {}",
                b.fingering.profile_id, b.profile_id
            ),
        );
    }
    let _ = RuleSeverity::Hard; // keep the shared severity vocabulary linked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::DictionaryBundle;
    use crate::corpus::{Corpus, Document, Manifest};
    use crate::dictionary::Policy;
    use pianosteno_stenocode::FrequencyRow;
    use std::collections::BTreeMap;

    fn corpus() -> Corpus {
        let manifest = Manifest {
            schema_version: 1,
            sources: vec![],
            frequency_file: String::new(),
            text_manifest: String::new(),
            train_documents: vec!["t".into()],
            heldout_documents: vec!["h".into()],
            note: "test".into(),
        };
        let mut docs = BTreeMap::new();
        for (id, text) in [("t", "я не знаю привет мир"), ("h", "привет мир")]
        {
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
        Corpus::from_parts(
            manifest,
            vec![FrequencyRow {
                word: "я".into(),
                count: 5,
            }],
            docs,
        )
        .unwrap()
    }

    #[test]
    fn independent_checker_accepts_valid_bundle() {
        let b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
        let r = verify_bundle(&b);
        assert!(r.valid, "{:?}", r.violations);
        assert_eq!(r.counts.rejected_deletions, 544);
        assert_eq!(r.counts.undetected_shifts, 0);
    }

    #[test]
    fn checker_rejects_tampered_cell() {
        let mut b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
        b.cells[0].right[0] = 61;
        let r = verify_bundle(&b);
        assert!(!r.valid);
    }

    #[test]
    fn checker_rejects_code_with_wrong_length() {
        let mut b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
        b.lexicon.entries.push(pianosteno_stenocode::LexiconEntry {
            outline_id: "bad".into(),
            code: "8123".into(),
            literal: "x".into(),
            kind: TokenKind::Word,
            level: 0,
            source_id: "t".into(),
            locked: false,
            aliases: vec![],
        });
        let r = verify_bundle(&b);
        assert!(!r.valid);
    }
}

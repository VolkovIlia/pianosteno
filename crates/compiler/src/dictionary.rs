//! Deterministic dictionary construction and optimizer comparison.
//!
//! Mandatory fallback (space, E table, F1 escape, controls) is allocated first.
//! Word slots then receive candidates; transition-aware optimization only swaps
//! assignments inside a fixed-length namespace, so prefix safety is preserved.

use pianosteno_carrier::{Carrier, CarrierKind};
use pianosteno_model::{Digit, Error, Phase, Result, TokenKind};
use pianosteno_stenocode::{base_chars, FrequencyRow, Lexicon, LexiconEntry, CADENCE, HEX, PUNCT};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const EXTENSION_CAPACITY: usize = 6 * 4096; // F8..FD + 3 hex digits

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    /// Fill every tier by raw frequency.
    Frequency,
    /// Fill short tiers by frequency, long tiers by expected saved cells.
    Benefit,
    /// Benefit assignment plus same-length swaps against training bigrams.
    TransitionAware,
}

impl Policy {
    pub fn label(self) -> &'static str {
        match self {
            Policy::Frequency => "frequency",
            Policy::Benefit => "benefit_greedy",
            Policy::TransitionAware => "transition_aware_swap",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildStats {
    pub policy: String,
    pub words_assigned: usize,
    pub direct: usize,
    pub short: usize,
    pub long: usize,
    pub extension: usize,
    pub base_literals: usize,
    pub punctuation: usize,
    pub controls: usize,
    pub capacity_words: usize,
    pub transition_cost_before: f64,
    pub transition_cost_after: f64,
    pub swap_iterations: usize,
    pub seed: u64,
}

#[derive(Debug, Clone)]
pub struct BuiltLexicon {
    pub lexicon: Lexicon,
    pub stats: BuildStats,
    pub word_code_len: BTreeMap<String, usize>,
}

fn literal_cells(word: &str, base: &HashSet<char>) -> u64 {
    word.chars()
        .map(|c| if base.contains(&c) { 3 } else { 8 })
        .sum()
}

fn tier_benefit(word: &str, count: u64, code_len: usize, base: &HashSet<char>) -> i64 {
    let lit = literal_cells(word, base) as i64;
    (count as i64) * (lit - code_len as i64)
}

#[derive(Debug, Clone, Copy)]
pub struct BuildRequest<'a> {
    pub words: &'a BTreeMap<String, u64>,
    pub bigrams: &'a BTreeMap<(String, String), u64>,
    pub policy: Policy,
    pub seed: u64,
    pub version: &'a str,
    pub source_id: &'a str,
    pub iterations: usize,
}

/// Build a production dictionary. `words` is a surface-form frequency map; it
/// is lowercased here because a dictionary code inserts a known lowercase
/// form. Uppercase is a separate explicit CapNext/literal operation.
pub fn build(req: BuildRequest<'_>) -> Result<BuiltLexicon> {
    let BuildRequest {
        words,
        bigrams,
        policy,
        seed,
        version,
        source_id,
        iterations,
    } = req;
    let base_list = base_chars();
    if base_list.len() > 256 {
        return Err(Error::Lexicon("base char table exceeds 256".into()));
    }
    let base: HashSet<char> = base_list.iter().copied().collect();
    let mut word_counts: BTreeMap<String, u64> = BTreeMap::new();
    for (w, c) in words {
        if w.is_empty() || *c == 0 {
            continue;
        }
        let lower = w.to_lowercase();
        if lower.chars().any(|c| CADENCE.contains(c)) {
            continue;
        }
        if lower.chars().all(|c| c.is_whitespace() || c.is_control()) {
            continue;
        }
        *word_counts.entry(lower).or_insert(0) += *c;
    }
    let mut entries: Vec<LexiconEntry> = Vec::new();
    let mut assigned: BTreeSet<String> = BTreeSet::new();
    let mut word_code_len = BTreeMap::new();

    // 0: space.
    entries.push(entry("0", " ", TokenKind::Space, 0, source_id, "ref:0"));
    // E namespace: exact base characters.
    for (i, c) in base_list.iter().enumerate() {
        let code = format!("E{i:02X}");
        entries.push(entry(
            &code,
            &c.to_string(),
            TokenKind::Literal,
            0,
            source_id,
            &format!("base:{i:02X}"),
        ));
    }
    // Punctuation uses the first 17 two-hex slots; these are explicit semantic
    // opcodes, not inferred from cadence.
    for (i, c) in PUNCT.iter().enumerate() {
        let code = format!("{:02X}", 0x80 + i);
        entries.push(entry(
            &code,
            &c.to_string(),
            TokenKind::Punct,
            0,
            source_id,
            &format!("punct:{i}"),
        ));
        assigned.insert(c.to_string());
    }
    // Controls F2..F7.
    for c in Lexicon::control_entries() {
        entries.push(c);
    }

    let mut sorted_by_freq: Vec<(String, u64)> = word_counts.into_iter().collect();
    sorted_by_freq.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut direct = 0usize;
    let mut short = 0usize;
    let mut long = 0usize;
    let mut extension = 0usize;

    // This private allocator helper is clearer with explicit slices than with
    // a fake builder object; the call sites are three fixed tiers.
    #[allow(clippy::too_many_arguments)]
    fn take_word(
        entries: &mut Vec<LexiconEntry>,
        assigned: &mut BTreeSet<String>,
        word_code_len: &mut BTreeMap<String, usize>,
        cand: &(String, u64),
        code: &str,
        level: u8,
        kind: TokenKind,
        source_id: &str,
    ) -> bool {
        if assigned.contains(&cand.0) {
            return false;
        }
        assigned.insert(cand.0.clone());
        word_code_len.insert(cand.0.clone(), code.len());
        entries.push(entry(
            code,
            &cand.0,
            kind,
            level,
            source_id,
            &format!("word:{code}"),
        ));
        true
    }

    // 1-cell direct codes 1..=7.
    for cand in &sorted_by_freq {
        if direct >= 7 {
            break;
        }
        let code = ((direct + 1) as u8).to_string();
        if take_word(
            &mut entries,
            &mut assigned,
            &mut word_code_len,
            cand,
            &code,
            1,
            TokenKind::Word,
            source_id,
        ) {
            direct += 1;
        }
    }
    // 2-cell codes 91..=BF (47 slots after punctuation).
    let short_codes: Vec<String> = ((0x80 + PUNCT.len() as u16)..=0xBF)
        .map(|v| format!("{v:02X}"))
        .filter(|c| c.chars().all(|x| HEX.contains(x)))
        .collect();
    let mut si = 0usize;
    for cand in &sorted_by_freq {
        if si >= short_codes.len() || short >= short_codes.len() {
            break;
        }
        if assigned.contains(&cand.0) {
            continue;
        }
        if tier_benefit(&cand.0, cand.1, 2, &base) <= 0 {
            continue;
        }
        if take_word(
            &mut entries,
            &mut assigned,
            &mut word_code_len,
            cand,
            &short_codes[si],
            2,
            TokenKind::Word,
            source_id,
        ) {
            si += 1;
            short += 1;
        }
    }

    // Remaining words, ranked per policy.
    let remaining: Vec<(String, u64)> = sorted_by_freq
        .iter()
        .filter(|(w, _)| !assigned.contains(w))
        .cloned()
        .collect();
    let rank = |code_len: usize, list: &[(String, u64)]| -> Vec<(String, u64)> {
        let mut v = list.to_vec();
        match policy {
            Policy::Frequency => v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0))),
            Policy::Benefit | Policy::TransitionAware => v.sort_by(|a, b| {
                let ba = tier_benefit(&a.0, a.1, code_len, &base);
                let bb = tier_benefit(&b.0, b.1, code_len, &base);
                bb.cmp(&ba)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| a.0.cmp(&b.0))
            }),
        }
        v.retain(|(w, c)| {
            if policy == Policy::Frequency {
                *c > 0
            } else {
                tier_benefit(w, *c, code_len, &base) > 0
            }
        });
        v
    };
    let long_codes: Vec<String> = {
        let mut v = Vec::with_capacity(512);
        for a in ['C', 'D'] {
            for b in HEX.chars() {
                for c in HEX.chars() {
                    v.push(format!("{a}{b}{c}"));
                }
            }
        }
        v
    };
    let long_candidates = rank(3, &remaining);
    for (cand, code) in long_candidates.iter().zip(long_codes.iter()) {
        if long >= long_codes.len() {
            break;
        }
        if take_word(
            &mut entries,
            &mut assigned,
            &mut word_code_len,
            cand,
            code,
            3,
            TokenKind::Word,
            source_id,
        ) {
            long += 1;
        }
    }
    let remaining2: Vec<(String, u64)> = sorted_by_freq
        .iter()
        .filter(|(w, _)| !assigned.contains(w))
        .cloned()
        .collect();
    let ext_candidates = rank(5, &remaining2);
    let mut ext_codes: Vec<String> = Vec::with_capacity(EXTENSION_CAPACITY);
    for fam in 8u16..=13u16 {
        for n in 0u16..4096 {
            ext_codes.push(format!("F{fam:X}{n:03X}"));
        }
    }
    for (cand, code) in ext_candidates.iter().zip(ext_codes.iter()) {
        if extension >= EXTENSION_CAPACITY {
            break;
        }
        if take_word(
            &mut entries,
            &mut assigned,
            &mut word_code_len,
            cand,
            code,
            3,
            TokenKind::Word,
            source_id,
        ) {
            extension += 1;
        }
    }

    let mut lexicon = Lexicon::new(version, source_id, entries);
    lexicon.validate()?;

    let (cost_before, cost_after, swap_iterations) = if policy == Policy::TransitionAware {
        optimize_swaps(&mut lexicon, bigrams, seed, iterations)?
    } else {
        let c = boundary_cost(&lexicon, bigrams)?;
        (c, c, 0)
    };

    Ok(BuiltLexicon {
        lexicon,
        stats: BuildStats {
            policy: policy.label().into(),
            words_assigned: direct + short + long + extension,
            direct,
            short,
            long,
            extension,
            base_literals: base_list.len(),
            punctuation: PUNCT.len(),
            controls: 6,
            capacity_words: 7 + (64 - PUNCT.len()) + 512 + EXTENSION_CAPACITY,
            transition_cost_before: cost_before,
            transition_cost_after: cost_after,
            swap_iterations,
            seed,
        },
        word_code_len,
    })
}

fn entry(
    code: &str,
    literal: &str,
    kind: TokenKind,
    level: u8,
    source: &str,
    id: &str,
) -> LexiconEntry {
    LexiconEntry {
        outline_id: id.into(),
        code: code.into(),
        literal: literal.into(),
        kind,
        level,
        source_id: source.into(),
        locked: true,
        aliases: vec![],
    }
}

/// Average right-hand center and span of a code over all four starting phases.
/// This is an offline ergonomic proxy derived from actual cell pitches; it is
/// not a measurement of human motor cost. R3's outer anchors are fixed, so
/// using first/last pitches alone would make every assignment look identical.
fn code_boundary(carrier: &Carrier, code: &str) -> Result<(f64, f64)> {
    let mut center = 0.0;
    let mut span = 0.0;
    let n = code.chars().count();
    for start in 0..4u8 {
        let first = Digit::from_hex(code.chars().next().unwrap())
            .ok_or_else(|| Error::Optimizer(format!("bad code {code}")))?;
        let last = Digit::from_hex(code.chars().last().unwrap())
            .ok_or_else(|| Error::Optimizer(format!("bad code {code}")))?;
        let _ = (first, last);
        let mut notes = Vec::new();
        for (i, ch) in code.chars().enumerate() {
            let d =
                Digit::from_hex(ch).ok_or_else(|| Error::Optimizer(format!("bad code {code}")))?;
            let cell = carrier.cell(Phase((start as usize + i) as u8 % 4), d)?;
            notes.extend(cell.right.iter().map(|p| *p as f64));
        }
        if !notes.is_empty() {
            center += notes.iter().sum::<f64>() / notes.len() as f64;
            let lo = notes.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = notes.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            span += hi - lo;
        }
        let _ = n;
    }
    Ok((center / 4.0, span / 4.0))
}

/// Boundary cost between two word codes inside the R3 carrier. Lower is better.
pub fn boundary_cost(lexicon: &Lexicon, bigrams: &BTreeMap<(String, String), u64>) -> Result<f64> {
    let carrier = Carrier::new(CarrierKind::R3);
    let mut code_of: BTreeMap<&str, (&str, f64, f64)> = BTreeMap::new();
    for e in &lexicon.entries {
        if e.kind != TokenKind::Word {
            continue;
        }
        let (en, ex) = code_boundary(&carrier, &e.code)?;
        code_of.insert(e.literal.as_str(), (e.code.as_str(), en, ex));
    }
    let mut cost = 0.0;
    for ((a, b), f) in bigrams {
        if let (Some((_, ca, sa)), Some((_, cb, sb))) =
            (code_of.get(a.as_str()), code_of.get(b.as_str()))
        {
            cost += *f as f64 * ((ca - cb).abs() + sa + sb + 12.0);
        }
    }
    Ok(cost)
}

fn optimize_swaps(
    lexicon: &mut Lexicon,
    bigrams: &BTreeMap<(String, String), u64>,
    seed: u64,
    iterations: usize,
) -> Result<(f64, f64, usize)> {
    let before = boundary_cost(lexicon, bigrams)?;
    // Focus swaps on words that actually occur in training bigrams. Random
    // swaps across all 25k slots almost never touch a useful pair.
    let mut weight: BTreeMap<&str, u64> = BTreeMap::new();
    for ((a, b), f) in bigrams {
        *weight.entry(a.as_str()).or_insert(0) += *f;
        *weight.entry(b.as_str()).or_insert(0) += *f;
    }
    let mut idx: Vec<usize> = lexicon
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind == TokenKind::Word && (e.code.len() == 3 || e.code.len() == 5))
        .map(|(i, _)| i)
        .collect();
    // Only the long and extension tiers participate; direct/short semantics are
    // frequency-first by product policy.
    idx.sort_by_key(|i| {
        let e = &lexicon.entries[*i];
        (
            std::cmp::Reverse(*weight.get(e.literal.as_str()).unwrap_or(&0)),
            e.code.clone(),
        )
    });
    idx.truncate(600);
    let mut rng = pianosteno_midi_io::replay::XorShift64(seed | 1);
    let mut best = before;
    let mut accepted = 0usize;
    for _ in 0..iterations {
        if idx.len() < 2 {
            break;
        }
        let a = idx[rng.bounded(idx.len() as u64) as usize];
        let b = idx[rng.bounded(idx.len() as u64) as usize];
        if a == b || lexicon.entries[a].code.len() != lexicon.entries[b].code.len() {
            continue;
        }
        let wa = lexicon.entries[a].literal.clone();
        let wb = lexicon.entries[b].literal.clone();
        lexicon.entries[a].literal = wb;
        lexicon.entries[b].literal = wa;
        let cost = boundary_cost(lexicon, bigrams)?;
        if cost + 1e-9 < best {
            best = cost;
            accepted += 1;
        } else {
            let wa = lexicon.entries[a].literal.clone();
            let wb = lexicon.entries[b].literal.clone();
            lexicon.entries[a].literal = wb;
            lexicon.entries[b].literal = wa;
        }
    }
    lexicon.entries.sort_by(|a, b| a.code.cmp(&b.code));
    lexicon.validate()?;
    Ok((before, best, accepted))
}

/// Baseline with only the universal literal path: space plus E/base table.
pub fn literal_only_lexicon(version: &str) -> Result<Lexicon> {
    let base = base_chars();
    let mut entries = Vec::new();
    entries.push(entry(
        "0",
        " ",
        TokenKind::Space,
        0,
        "universal-literal",
        "lit:space",
    ));
    for (i, c) in base.iter().enumerate() {
        entries.push(entry(
            &format!("E{i:02X}"),
            &c.to_string(),
            TokenKind::Literal,
            0,
            "universal-literal",
            &format!("lit:{i:02X}"),
        ));
    }
    let l = Lexicon::new(version, "universal-literal", entries);
    l.validate()?;
    Ok(l)
}

/// Exact frequency-list words for comparison; no documentation aliases.
pub fn from_rows(rows: &[FrequencyRow], version: &str) -> Result<Lexicon> {
    let mut words = BTreeMap::new();
    for r in rows {
        words.insert(r.word.clone(), r.count);
    }
    build(BuildRequest {
        words: &words,
        bigrams: &BTreeMap::new(),
        policy: Policy::Benefit,
        seed: 1,
        version,
        source_id: "frequency-only",
        iterations: 0,
    })
    .map(|b| b.lexicon)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_build(
        words: &BTreeMap<String, u64>,
        bigrams: &BTreeMap<(String, String), u64>,
        policy: Policy,
        seed: u64,
        version: &str,
        source: &str,
        iterations: usize,
    ) -> Result<BuiltLexicon> {
        build(BuildRequest {
            words,
            bigrams,
            policy,
            seed,
            version,
            source_id: source,
            iterations,
        })
    }

    fn words() -> BTreeMap<String, u64> {
        let mut m = BTreeMap::new();
        for (i, w) in [
            "я",
            "не",
            "что",
            "в",
            "и",
            "ты",
            "это",
            "на",
            "с",
            "он",
            "привет",
            "мир",
            "слово",
            "друг",
        ]
        .iter()
        .enumerate()
        {
            m.insert((*w).to_string(), 10_000 - i as u64 * 100);
        }
        m
    }

    #[test]
    fn production_dictionary_is_prefix_free_and_deterministic() {
        let a = test_build(
            &words(),
            &BTreeMap::new(),
            Policy::Benefit,
            42,
            "test-v1",
            "test",
            0,
        )
        .unwrap();
        let b = test_build(
            &words(),
            &BTreeMap::new(),
            Policy::Benefit,
            42,
            "test-v1",
            "test",
            0,
        )
        .unwrap();
        assert_eq!(a.lexicon.entries.len(), b.lexicon.entries.len());
        a.lexicon.validate().unwrap();
        assert!(a.stats.direct >= 1);
    }

    #[test]
    fn extension_codes_are_five_hex_digits() {
        let mut m = BTreeMap::new();
        for i in 0..1000 {
            m.insert(format!("слово{i}"), (1000 - i) as u64);
        }
        let b = test_build(
            &m,
            &BTreeMap::new(),
            Policy::Benefit,
            7,
            "test-v1",
            "test",
            0,
        )
        .unwrap();
        for e in &b.lexicon.entries {
            if e.code.starts_with('F') && e.kind == TokenKind::Word {
                assert_eq!(e.code.len(), 5, "{}", e.code);
            }
        }
    }

    #[test]
    fn transition_swaps_preserve_prefix_safety() {
        let mut m = BTreeMap::new();
        for i in 0..200 {
            m.insert(format!("слово{i}"), (1000 - i) as u64);
        }
        let mut bg = BTreeMap::new();
        for i in 0..199 {
            bg.insert((format!("слово{i}"), format!("слово{}", i + 1)), 100);
        }
        let b = build(BuildRequest {
            words: &m,
            bigrams: &bg,
            policy: Policy::TransitionAware,
            seed: 9,
            version: "test-v1",
            source_id: "test",
            iterations: 50,
        })
        .unwrap();
        b.lexicon.validate().unwrap();
    }

    #[test]
    fn literal_only_has_no_word_codes() {
        let l = literal_only_lexicon("literal-v1").unwrap();
        assert!(l.entries.iter().all(|e| e.kind != TokenKind::Word));
        l.validate().unwrap();
    }
}

//! Tier assignment for dictionary construction. Fixed fallback entries are
//! allocated first, then word slots fill direct, short, long and extension
//! namespaces under the selected policy.

use super::{entry, Policy, EXTENSION_CAPACITY};
use pianosteno_model::{Result, TokenKind};
use pianosteno_stenocode::{LexiconEntry, HEX, PUNCT};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub(super) struct TierCounts {
    pub direct: usize,
    pub short: usize,
    pub long: usize,
    pub extension: usize,
}

pub(super) struct Allocated {
    pub entries: Vec<LexiconEntry>,
    pub word_code_len: BTreeMap<String, usize>,
    pub tiers: TierCounts,
}

pub(super) fn allocate(
    base_list: &[char],
    base: &HashSet<char>,
    word_counts: BTreeMap<String, u64>,
    policy: Policy,
    source_id: &str,
) -> Result<Allocated> {
    let mut entries: Vec<LexiconEntry> = Vec::new();
    let mut assigned: BTreeSet<String> = BTreeSet::new();
    let mut word_code_len = BTreeMap::new();
    push_fixed(&mut entries, &mut assigned, base_list, source_id);
    let sorted = sorted_words(word_counts);
    let direct = assign_direct(
        &mut entries,
        &mut assigned,
        &mut word_code_len,
        &sorted,
        source_id,
    );
    let short = assign_short(
        &mut entries,
        &mut assigned,
        &mut word_code_len,
        &sorted,
        base,
        source_id,
    );
    let (long, extension) = assign_remaining(
        &mut entries,
        &mut assigned,
        &mut word_code_len,
        &sorted,
        policy,
        base,
        source_id,
    );
    Ok(Allocated {
        entries,
        word_code_len,
        tiers: TierCounts {
            direct,
            short,
            long,
            extension,
        },
    })
}

fn assign_remaining(
    entries: &mut Vec<LexiconEntry>,
    assigned: &mut BTreeSet<String>,
    word_code_len: &mut BTreeMap<String, usize>,
    sorted: &[(String, u64)],
    policy: Policy,
    base: &HashSet<char>,
    source_id: &str,
) -> (usize, usize) {
    let remaining = unassigned(sorted, assigned);
    let long = assign_long(
        entries,
        assigned,
        word_code_len,
        &remaining,
        policy,
        base,
        source_id,
    );
    let remaining = unassigned(sorted, assigned);
    let extension = assign_extension(
        entries,
        assigned,
        word_code_len,
        &remaining,
        policy,
        base,
        source_id,
    );
    (long, extension)
}

fn push_fixed(
    entries: &mut Vec<LexiconEntry>,
    assigned: &mut BTreeSet<String>,
    base_list: &[char],
    source_id: &str,
) {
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
    for c in pianosteno_stenocode::Lexicon::control_entries() {
        entries.push(c);
    }
}

fn sorted_words(word_counts: BTreeMap<String, u64>) -> Vec<(String, u64)> {
    let mut sorted_by_freq: Vec<(String, u64)> = word_counts.into_iter().collect();
    sorted_by_freq.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    sorted_by_freq
}

fn unassigned(sorted: &[(String, u64)], assigned: &BTreeSet<String>) -> Vec<(String, u64)> {
    sorted
        .iter()
        .filter(|(w, _)| !assigned.contains(w))
        .cloned()
        .collect()
}

fn take_word(
    entries: &mut Vec<LexiconEntry>,
    assigned: &mut BTreeSet<String>,
    word_code_len: &mut BTreeMap<String, usize>,
    cand: &(String, u64),
    code: &str,
    level: u8,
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
        TokenKind::Word,
        level,
        source_id,
        &format!("word:{code}"),
    ));
    true
}

// 1-cell direct codes 1..=7.
fn assign_direct(
    entries: &mut Vec<LexiconEntry>,
    assigned: &mut BTreeSet<String>,
    word_code_len: &mut BTreeMap<String, usize>,
    sorted: &[(String, u64)],
    source_id: &str,
) -> usize {
    let mut direct = 0usize;
    for cand in sorted {
        if direct >= 7 {
            break;
        }
        let code = ((direct + 1) as u8).to_string();
        if take_word(entries, assigned, word_code_len, cand, &code, 1, source_id) {
            direct += 1;
        }
    }
    direct
}

// 2-cell codes 91..=BF (47 slots after punctuation).
fn assign_short(
    entries: &mut Vec<LexiconEntry>,
    assigned: &mut BTreeSet<String>,
    word_code_len: &mut BTreeMap<String, usize>,
    sorted: &[(String, u64)],
    base: &HashSet<char>,
    source_id: &str,
) -> usize {
    let short_codes: Vec<String> = ((0x80 + PUNCT.len() as u16)..=0xBF)
        .map(|v| format!("{v:02X}"))
        .filter(|c| c.chars().all(|x| HEX.contains(x)))
        .collect();
    let mut si = 0usize;
    let mut short = 0usize;
    for cand in sorted {
        if si >= short_codes.len() || short >= short_codes.len() {
            break;
        }
        if assigned.contains(&cand.0) {
            continue;
        }
        if tier_benefit(&cand.0, cand.1, 2, base) <= 0 {
            continue;
        }
        if take_word(
            entries,
            assigned,
            word_code_len,
            cand,
            &short_codes[si],
            2,
            source_id,
        ) {
            si += 1;
            short += 1;
        }
    }
    short
}

fn assign_long(
    entries: &mut Vec<LexiconEntry>,
    assigned: &mut BTreeSet<String>,
    word_code_len: &mut BTreeMap<String, usize>,
    remaining: &[(String, u64)],
    policy: Policy,
    base: &HashSet<char>,
    source_id: &str,
) -> usize {
    let long_codes = long_codes();
    let mut long = 0usize;
    for (cand, code) in rank(3, remaining, policy, base)
        .iter()
        .zip(long_codes.iter())
    {
        if long >= long_codes.len() {
            break;
        }
        if take_word(entries, assigned, word_code_len, cand, code, 3, source_id) {
            long += 1;
        }
    }
    long
}

fn assign_extension(
    entries: &mut Vec<LexiconEntry>,
    assigned: &mut BTreeSet<String>,
    word_code_len: &mut BTreeMap<String, usize>,
    remaining: &[(String, u64)],
    policy: Policy,
    base: &HashSet<char>,
    source_id: &str,
) -> usize {
    let ext_codes = ext_codes();
    let mut extension = 0usize;
    for (cand, code) in rank(5, remaining, policy, base)
        .iter()
        .zip(ext_codes.iter())
    {
        if extension >= EXTENSION_CAPACITY {
            break;
        }
        if take_word(entries, assigned, word_code_len, cand, code, 3, source_id) {
            extension += 1;
        }
    }
    extension
}

fn rank(
    code_len: usize,
    list: &[(String, u64)],
    policy: Policy,
    base: &HashSet<char>,
) -> Vec<(String, u64)> {
    let mut v = list.to_vec();
    match policy {
        Policy::Frequency => v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0))),
        Policy::Benefit | Policy::TransitionAware => v.sort_by(|a, b| {
            let ba = tier_benefit(&a.0, a.1, code_len, base);
            let bb = tier_benefit(&b.0, b.1, code_len, base);
            bb.cmp(&ba)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.0.cmp(&b.0))
        }),
    }
    v.retain(|(w, c)| {
        if policy == Policy::Frequency {
            *c > 0
        } else {
            tier_benefit(w, *c, code_len, base) > 0
        }
    });
    v
}

fn long_codes() -> Vec<String> {
    let mut v = Vec::with_capacity(512);
    for a in ['C', 'D'] {
        for b in HEX.chars() {
            for c in HEX.chars() {
                v.push(format!("{a}{b}{c}"));
            }
        }
    }
    v
}

fn ext_codes() -> Vec<String> {
    let mut v: Vec<String> = Vec::with_capacity(EXTENSION_CAPACITY);
    for fam in 8u16..=13u16 {
        for n in 0u16..4096 {
            v.push(format!("F{fam:X}{n:03X}"));
        }
    }
    v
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

//! Deterministic dictionary construction and optimizer comparison.
//!
//! Mandatory fallback (space, E table, F1 escape, controls) is allocated first.
//! Word slots then receive candidates; transition-aware optimization only swaps
//! assignments inside a fixed-length namespace, so prefix safety is preserved.

use pianosteno_model::{Error, Result, TokenKind};
use pianosteno_stenocode::{base_chars, FrequencyRow, Lexicon, LexiconEntry, CADENCE, PUNCT};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[path = "dictionary_assign.rs"]
mod assign;
#[path = "dictionary_optimize.rs"]
mod optimize;

pub use optimize::boundary_cost;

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
    let word_counts = collect_words(words);
    let alloc = assign::allocate(&base_list, &base, word_counts, policy, source_id)?;
    let mut lexicon = Lexicon::new(version, source_id, alloc.entries);
    lexicon.validate()?;
    let (cost_before, cost_after, swap_iterations) = if policy == Policy::TransitionAware {
        optimize::optimize_swaps(&mut lexicon, bigrams, seed, iterations)?
    } else {
        let c = boundary_cost(&lexicon, bigrams)?;
        (c, c, 0)
    };
    let stats = build_stats(
        policy,
        &alloc.tiers,
        base_list.len(),
        (cost_before, cost_after, swap_iterations),
        seed,
    );
    Ok(BuiltLexicon {
        lexicon,
        stats,
        word_code_len: alloc.word_code_len,
    })
}

fn collect_words(words: &BTreeMap<String, u64>) -> BTreeMap<String, u64> {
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
    word_counts
}

fn build_stats(
    policy: Policy,
    tiers: &assign::TierCounts,
    base_literals: usize,
    costs: (f64, f64, usize),
    seed: u64,
) -> BuildStats {
    BuildStats {
        policy: policy.label().into(),
        words_assigned: tiers.direct + tiers.short + tiers.long + tiers.extension,
        direct: tiers.direct,
        short: tiers.short,
        long: tiers.long,
        extension: tiers.extension,
        base_literals,
        punctuation: PUNCT.len(),
        controls: 6,
        capacity_words: 7 + (64 - PUNCT.len()) + 512 + EXTENSION_CAPACITY,
        transition_cost_before: costs.0,
        transition_cost_after: costs.1,
        swap_iterations: costs.2,
        seed,
    }
}

pub(super) fn entry(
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
#[path = "dictionary_tests.rs"]
mod tests;

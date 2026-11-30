//! Searchable catalog over the loaded lexicon. Search renders candidates only;
//! it never commits text and never re-encodes a literal through another code.

use pianosteno_model::TokenKind;
use pianosteno_stenocode::{Lexicon, LexiconEntry};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    pub code: String,
    pub literal: String,
    pub kind: TokenKind,
    pub level: u8,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    entries: Vec<CatalogEntry>,
}

impl Catalog {
    pub fn from_lexicon(lexicon: &Lexicon) -> Self {
        let mut entries: Vec<CatalogEntry> = Vec::new();
        let mut push = |e: &LexiconEntry| {
            if entries.iter().any(|x| x.code == e.code) {
                return;
            }
            entries.push(CatalogEntry {
                code: e.code.clone(),
                literal: e.literal.clone(),
                kind: e.kind,
                level: e.level,
            });
        };
        for e in &lexicon.entries {
            push(e);
        }
        for e in Lexicon::control_entries() {
            push(&e);
        }
        entries.sort_by(|a, b| (a.level, &a.code).cmp(&(b.level, &b.code)));
        Self { entries }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &CatalogEntry> {
        self.entries.iter()
    }

    #[cfg(test)]
    pub fn by_code(&self, code: &str) -> Option<&CatalogEntry> {
        self.entries
            .iter()
            .find(|e| e.code.eq_ignore_ascii_case(code))
    }

    #[cfg(test)]
    pub fn by_literal(&self, literal: &str) -> Option<&CatalogEntry> {
        let needle = normalize(literal);
        self.entries
            .iter()
            .find(|e| normalize(&e.literal) == needle)
    }

    /// Deterministic ranking: exact code, exact literal, literal prefix,
    /// literal substring, code prefix. Ties keep `(level, code)` order.
    pub fn rank_of(&self, entry: &CatalogEntry, query: &str) -> Option<u8> {
        let q = query.trim();
        let needle = normalize(q);
        let code_needle = q.to_ascii_uppercase();
        let literal = normalize(&entry.literal);
        if entry.code.eq_ignore_ascii_case(q) {
            Some(0)
        } else if literal == needle {
            Some(1)
        } else if literal.starts_with(&needle) {
            Some(2)
        } else if literal.contains(&needle) {
            Some(3)
        } else if entry.code.starts_with(&code_needle) {
            Some(4)
        } else {
            None
        }
    }

    /// Baseline implementation: collect every match, sort all of them, then
    /// truncate. Kept as the paired benchmark reference and correctness oracle.
    pub fn search_full_sort(&self, query: &str, limit: usize) -> Vec<&CatalogEntry> {
        let q = query.trim();
        if q.is_empty() {
            return self.entries.iter().take(limit).collect();
        }
        let mut scored: Vec<(u8, &CatalogEntry)> = Vec::new();
        for e in &self.entries {
            if let Some(rank) = self.rank_of(e, q) {
                scored.push((rank, e));
            }
        }
        scored.sort_by_key(|(rank, e)| (*rank, e.level, e.code.clone()));
        scored.into_iter().take(limit).map(|(_, e)| e).collect()
    }

    /// Candidate: one scan with a bounded top-k insertion, so memory and
    /// sorting work are bounded by `limit` rather than by the match count.
    pub fn search(&self, query: &str, limit: usize) -> Vec<&CatalogEntry> {
        let q = query.trim();
        if q.is_empty() {
            return self.entries.iter().take(limit).collect();
        }
        if limit == 0 {
            return Vec::new();
        }
        let mut best: Vec<(u8, &CatalogEntry)> = Vec::with_capacity(limit);
        for e in &self.entries {
            let Some(rank) = self.rank_of(e, q) else {
                continue;
            };
            if best.len() == limit
                && key(rank, e) >= key(best[best.len() - 1].0, best[best.len() - 1].1)
            {
                continue;
            }
            let at = best.partition_point(|(r, b)| key(*r, b) < key(rank, e));
            best.insert(at, (rank, e));
            if best.len() > limit {
                best.pop();
            }
        }
        best.into_iter().map(|(_, e)| e).collect()
    }
}

fn key(rank: u8, entry: &CatalogEntry) -> (u8, u8, &str) {
    (rank, entry.level, entry.code.as_str())
}

/// Case- and `ё`-folding for the search needle only. Committed text keeps its
/// exact scalars; nothing here rewrites a literal.
fn normalize(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| if c == 'ё' { 'е' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianosteno_stenocode::{parse_frequency_tsv, Lexicon};

    fn lexicon() -> Lexicon {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/frequency_sample.tsv"
        ))
        .unwrap();
        Lexicon::reference_from_rows(&parse_frequency_tsv(&text)).unwrap()
    }

    #[test]
    fn exact_code_beats_literal_prefix() {
        let cat = Catalog::from_lexicon(&lexicon());
        let hits = cat.search("0", 40);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].code, "0");
    }

    #[test]
    fn literal_search_is_case_and_yo_insensitive_but_returns_exact_literal() {
        let cat = Catalog::from_lexicon(&lexicon());
        let found = cat
            .iter()
            .find(|e| e.literal.contains('ё'))
            .map(|e| (e.code.clone(), e.literal.clone()));
        if let Some((code, literal)) = found {
            let hits = cat.search(&literal.replace('ё', "е"), 40);
            assert!(hits.iter().any(|h| h.code == code));
            assert_eq!(
                hits.iter().find(|h| h.code == code).unwrap().literal,
                literal,
                "the catalog keeps the exact literal"
            );
        }
    }

    #[test]
    fn control_entries_are_present_and_searchable() {
        let cat = Catalog::from_lexicon(&lexicon());
        let space = cat.by_code("F0").or_else(|| cat.by_literal(" "));
        assert!(space.is_some(), "space must be selectable explicitly");
    }

    #[test]
    fn empty_query_is_bounded_and_ordered() {
        let cat = Catalog::from_lexicon(&lexicon());
        let hits = cat.search("", 12);
        assert_eq!(hits.len(), 12.min(cat.len()));
        assert!(hits
            .windows(2)
            .all(|w| (w[0].level, &w[0].code) <= (w[1].level, &w[1].code)));
    }

    #[test]
    fn bounded_top_k_matches_the_full_sort_exactly() {
        let cat = Catalog::from_lexicon(&lexicon());
        let queries = [
            "",
            "0",
            "F",
            "я",
            "не",
            "Пробел",
            "привет",
            "zzzz",
            "ё",
            " ",
            ".",
        ];
        for q in queries {
            let mut seen = std::collections::BTreeSet::new();
            for e in cat.iter() {
                seen.insert(e.literal.clone());
            }
            for limit in [0usize, 1, 5, 12, 40, cat.len() + 10] {
                let full: Vec<&str> = cat
                    .search_full_sort(q, limit)
                    .into_iter()
                    .map(|e| e.code.as_str())
                    .collect();
                let bounded: Vec<&str> = cat
                    .search(q, limit)
                    .into_iter()
                    .map(|e| e.code.as_str())
                    .collect();
                assert_eq!(full, bounded, "query {q:?} limit {limit}");
            }
        }
    }

    #[test]
    fn unknown_query_returns_nothing() {
        let cat = Catalog::from_lexicon(&lexicon());
        assert!(cat.search("щъыьэюя-нет-такого", 12).is_empty());
    }
}

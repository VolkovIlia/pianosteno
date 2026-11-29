//! Reference lexicon construction and versioned dictionary assets.
//!
//! The 404-entry reference dictionary is reproduced exactly from
//! `reference/pianosteno.py` so that parity can be tested against the Python
//! oracle. Production extensions live in separate fixed-length namespaces and
//! never reassign a legacy code.

use pianosteno_model::{Action, EntryMode, Error, NewlineKind, Result, TokenKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const HEX: &str = "0123456789ABCDEF";
pub const CADENCE: &str = ".!?…\n";
pub const PUNCT: &[char] = &[
    '.', ',', '!', '?', ';', ':', '…', '—', '-', '«', '»', '(', ')', '[', ']', '\n', '\t', '"',
];
pub const RU: &str = "абвгдеёжзийклмнопрстуфхцчшщъыьэюя";

pub fn is_cadence_literal(s: &str) -> bool {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => CADENCE.contains(c),
        _ => false,
    }
}

/// Unique scalar sequence used by the oracle's `E` namespace.
pub fn base_chars() -> Vec<char> {
    let mut out = Vec::with_capacity(256);
    let mut seen = BTreeSet::new();
    let mut push = |c: char| {
        if seen.insert(c) {
            out.push(c);
        }
    };
    for c in RU.chars() {
        push(c);
    }
    for c in RU.to_uppercase().chars() {
        push(c);
    }
    for v in 32u32..=126 {
        push(char::from_u32(v).unwrap());
    }
    for c in [
        '\n', '\r', '\t', '…', '—', '–', '«', '»', '„', '“', '”', '‘', '’', '№', '₽', '€', '£',
        '©', '®', '×', '÷', '±', '°', '\u{a0}',
    ] {
        push(c);
    }
    out
}

/// One frequency row, already filtered to allowed surface forms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrequencyRow {
    pub word: String,
    pub count: u64,
}

/// Parse the pinned FrequencyWords TSV sample/full file. Invalid rows are
/// skipped exactly as the oracle does; counts must be positive integers.
pub fn parse_frequency_tsv(text: &str) -> Vec<FrequencyRow> {
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() != 2 {
            continue;
        }
        let (w, n) = (fields[0], fields[1]);
        if !valid_russian_word(w) || seen.contains(w) {
            continue;
        }
        let Ok(count) = n.parse::<u64>() else {
            continue;
        };
        if count == 0 {
            continue;
        }
        seen.insert(w.to_owned());
        rows.push(FrequencyRow {
            word: w.to_owned(),
            count,
        });
    }
    rows.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.word.cmp(&b.word)));
    rows
}

fn valid_russian_word(w: &str) -> bool {
    if w.is_empty() {
        return false;
    }
    let mut prev_hyphen = true; // reject leading hyphen
    for c in w.chars() {
        if c == '-' {
            if prev_hyphen {
                return false;
            }
            prev_hyphen = true;
        } else {
            if !('а'..='я').contains(&c) && c != 'ё' {
                return false;
            }
            prev_hyphen = false;
        }
    }
    !prev_hyphen
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LexiconEntry {
    pub outline_id: String,
    pub code: String,
    pub literal: String,
    pub kind: TokenKind,
    /// Learning level: 0 mandatory, 1 direct, 2 short, 3 extended.
    pub level: u8,
    pub source_id: String,
    pub locked: bool,
    #[serde(default)]
    pub aliases: Vec<String>,
}

impl LexiconEntry {
    pub fn action(&self) -> Action {
        match self.kind {
            TokenKind::Control => match self.code.as_str() {
                "F2" => Action::UndoToken,
                "F3" => Action::DeleteGrapheme,
                "F4" => Action::CancelPrefix,
                "F5" => Action::CapNext,
                "F6" => Action::SetMode {
                    mode: EntryMode::Exact,
                },
                "F7" => Action::FinishParagraph {
                    newline: NewlineKind::Lf,
                },
                _ => Action::InsertLiteral {
                    text: self.literal.clone(),
                    kind: Some(self.kind),
                    outline_id: Some(self.outline_id.clone()),
                },
            },
            _ => Action::InsertLiteral {
                text: self.literal.clone(),
                kind: Some(self.kind),
                outline_id: Some(self.outline_id.clone()),
            },
        }
    }
}

/// Versioned dictionary. Entries are canonicalized by code for hashing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lexicon {
    pub schema_version: u32,
    pub version: String,
    pub source: String,
    pub entries: Vec<LexiconEntry>,
}

impl Lexicon {
    pub fn new(
        version: impl Into<String>,
        source: impl Into<String>,
        mut entries: Vec<LexiconEntry>,
    ) -> Self {
        entries.sort_by(|a, b| a.code.cmp(&b.code));
        Lexicon {
            schema_version: 1,
            version: version.into(),
            source: source.into(),
            entries,
        }
    }

    /// Exact reproduction of the Python oracle's `dictionary(rows)`.
    pub fn reference_from_rows(rows: &[FrequencyRow]) -> Result<Self> {
        let chars = base_chars();
        if chars.len() > 256 {
            return Err(Error::Lexicon(format!(
                "base char table has {} entries, namespace E holds 256",
                chars.len()
            )));
        }
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        map.insert("0".into(), " ".into());
        let words: Vec<&str> = rows.iter().map(|r| r.word.as_str()).collect();
        for (i, w) in words.iter().take(7).enumerate() {
            map.insert(((i + 1) as u8).to_string(), (*w).to_owned());
        }
        let short: Vec<String> = ['8', '9', 'A', 'B']
            .iter()
            .flat_map(|a| HEX.chars().map(move |b| format!("{a}{b}")))
            .collect();
        let mut seq: Vec<String> = PUNCT.iter().map(|c| c.to_string()).collect();
        seq.extend(words.iter().skip(7).map(|w| (*w).to_owned()));
        for (k, v) in short.iter().zip(seq.iter()) {
            map.insert(k.clone(), v.clone());
        }
        let used: HashSet<String> = map.values().cloned().collect();
        let long: Vec<String> = ['C', 'D']
            .iter()
            .flat_map(|a| {
                HEX.chars()
                    .flat_map(move |b| HEX.chars().map(move |c| format!("{a}{b}{c}")))
            })
            .collect();
        let mut seq2: Vec<String> = Vec::new();
        for w in &words {
            if !used.contains(*w) {
                seq2.push((*w).to_owned());
            }
        }
        for w in &words {
            seq2.push(format!(" {w}"));
        }
        let mut seen = HashSet::new();
        seq2.retain(|v| seen.insert(v.clone()));
        for (k, v) in long.iter().zip(seq2.iter()) {
            map.insert(k.clone(), v.clone());
        }
        for (i, c) in chars.iter().enumerate() {
            map.insert(format!("E{i:02X}"), c.to_string());
        }
        let mut entries = Vec::with_capacity(map.len());
        for (code, literal) in map {
            let first = code.chars().next().unwrap();
            let kind = if code == "0" {
                TokenKind::Space
            } else if first == 'E' {
                TokenKind::Literal
            } else if literal.chars().count() == 1
                && PUNCT.contains(&literal.chars().next().unwrap())
            {
                TokenKind::Punct
            } else {
                TokenKind::Word
            };
            let level = match first {
                '0' => 0,
                '1'..='7' => 1,
                '8'..='B' => 2,
                _ => 3,
            };
            entries.push(LexiconEntry {
                outline_id: format!("ref:{code}"),
                code,
                literal,
                kind,
                level,
                source_id: "frequency-sample".into(),
                locked: true,
                aliases: Vec::new(),
            });
        }
        Ok(Lexicon::new("reference-404-v1", "reference.py", entries))
    }

    pub fn by_code(&self) -> BTreeMap<&str, &LexiconEntry> {
        self.entries.iter().map(|e| (e.code.as_str(), e)).collect()
    }

    pub fn find_code(&self, code: &str) -> Option<&LexiconEntry> {
        self.entries.iter().find(|e| e.code == code)
    }

    pub fn find_literal(&self, literal: &str) -> Option<&LexiconEntry> {
        self.entries.iter().find(|e| e.literal == literal)
    }

    pub fn control_entries() -> Vec<LexiconEntry> {
        let defs = [
            ("F2", "undo", Action::UndoToken),
            ("F3", "delete", Action::DeleteGrapheme),
            ("F4", "cancel", Action::CancelPrefix),
            ("F5", "cap_next", Action::CapNext),
            ("F6", "literal_mode", Action::ToggleLiteralMode),
            (
                "F7",
                "paragraph",
                Action::FinishParagraph {
                    newline: NewlineKind::Lf,
                },
            ),
        ];
        let mut v = Vec::new();
        for (code, name, _) in defs {
            v.push(LexiconEntry {
                outline_id: format!("ctl:{name}"),
                code: code.into(),
                literal: String::new(),
                kind: TokenKind::Control,
                level: 0,
                source_id: "protocol-v1".into(),
                locked: true,
                aliases: Vec::new(),
            });
        }
        v
    }

    /// Add production controls and a fixed-length F8-FD extension namespace.
    /// `words` are assigned in the given order; duplicate literals are skipped.
    pub fn with_extensions(mut self, version: &str, words: &[String]) -> Result<Self> {
        let capacity = 6 * 4096; // F8..FD + three hex digits
        if words.len() > capacity {
            return Err(Error::Lexicon(format!(
                "extension capacity {capacity} exceeded by {}",
                words.len()
            )));
        }
        let mut existing: HashSet<String> =
            self.entries.iter().map(|e| e.literal.clone()).collect();
        let mut n = 0usize;
        for w in words {
            if existing.contains(w) || w.is_empty() {
                continue;
            }
            let first = 8 + (n / 4096) as u8; // 8..=13 -> F8..FD
            let rem = n % 4096;
            let code = format!("F{first:X}{rem:03X}");
            existing.insert(w.clone());
            self.entries.push(LexiconEntry {
                outline_id: format!("ext:{version}:{code}"),
                code,
                literal: w.clone(),
                kind: TokenKind::Word,
                level: 3,
                source_id: version.into(),
                locked: false,
                aliases: Vec::new(),
            });
            n += 1;
        }
        for e in Lexicon::control_entries() {
            if !self.entries.iter().any(|x| x.code == e.code) {
                self.entries.push(e);
            }
        }
        self.version = version.into();
        self.entries.sort_by(|a, b| a.code.cmp(&b.code));
        Ok(self)
    }

    pub fn validate(&self) -> Result<()> {
        if self.entries.is_empty() {
            return Err(Error::Lexicon("empty lexicon".into()));
        }
        let mut codes: Vec<&str> = self.entries.iter().map(|e| e.code.as_str()).collect();
        codes.sort_unstable();
        for w in codes.windows(2) {
            if w[1].starts_with(w[0]) {
                return Err(Error::Lexicon(format!(
                    "prefix conflict: {:?} is a prefix of {:?}",
                    w[0], w[1]
                )));
            }
        }
        for e in &self.entries {
            if e.code.is_empty() || !e.code.chars().all(|c| HEX.contains(c)) {
                return Err(Error::Lexicon(format!("invalid code {:?}", e.code)));
            }
            if e.kind == TokenKind::Control {
                if !matches!(e.code.as_str(), "F2" | "F3" | "F4" | "F5" | "F6" | "F7") {
                    return Err(Error::Lexicon(format!("unknown control code {:?}", e.code)));
                }
                if e.literal.is_empty() {
                    continue;
                }
            }
            if e.literal.is_empty() {
                return Err(Error::Lexicon(format!(
                    "empty literal for code {:?}",
                    e.code
                )));
            }
            if is_cadence_literal(&e.literal) {
                continue;
            }
            if e.literal.chars().any(|c| CADENCE.contains(c)) {
                return Err(Error::Lexicon(format!(
                    "code {:?} embeds a cadence character in a multi-char literal",
                    e.code
                )));
            }
            if e.code.starts_with('F')
                && e.code != "F1"
                && !(e.code.len() == 5
                    && matches!(&e.code[1..2], "8" | "9" | "A" | "B" | "C" | "D"))
            {
                return Err(Error::Lexicon(format!(
                    "reserved or malformed F code {:?}",
                    e.code
                )));
            }
        }
        Ok(())
    }

    pub fn content_hash(&self) -> Result<pianosteno_model::ContentHash> {
        let mut json_entries: Vec<_> = self.entries.clone();
        json_entries.sort_by(|a, b| a.code.cmp(&b.code));
        let bytes = serde_json::to_vec(&(self.schema_version, &self.version, &json_entries))
            .map_err(|e| Error::Serialization(e.to_string()))?;
        Ok(pianosteno_model::ContentHash::of(&bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_char_table_matches_oracle_size_and_uniqueness() {
        let c = base_chars();
        assert!(c.len() <= 256);
        let set: BTreeSet<char> = c.iter().copied().collect();
        assert_eq!(set.len(), c.len());
    }

    #[test]
    fn frequency_parser_rejects_noise() {
        let text = "я 100\nне 90\nПлохо 10\nx1 3\nаб-вг 2\n-аб 1\nаб- 1\nаб--вг 1\n";
        let rows = parse_frequency_tsv(text);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].word, "я");
        assert_eq!(rows[1].word, "не");
        assert_eq!(rows[2].word, "аб-вг");
    }

    #[test]
    fn reference_lexicon_is_prefix_free() {
        let rows = vec![FrequencyRow {
            word: "я".into(),
            count: 1,
        }];
        let lex = Lexicon::reference_from_rows(&rows).unwrap();
        lex.validate().unwrap();
        assert!(lex.entries.len() > 150);
    }
}

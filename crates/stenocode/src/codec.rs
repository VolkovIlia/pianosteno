//! Prefix codec over hex outlines, with the exact reference encoder DP.
//!
//! The code is a prefix code: family is selected by the first digit, and length
//! is fixed inside the family. `F1` is the universal Unicode scalar escape;
//! `F0` is the explicit END. `F8..FD` are production word extensions with a
//! fixed five-digit length. Reserved `FE/FF` are never text.

use crate::decoder::{DecodeMode, Decoder};
use crate::lexicon::{Lexicon, LexiconEntry, HEX, PUNCT};
use pianosteno_model::{
    Action, ContentHash, Digit, EntryMode, Error, NewlineKind, Result, TokenKind,
};
use std::collections::BTreeMap;

/// Canonical phase bridge length required after a token whose phase is `p`.
pub fn close_padding(p: u8) -> usize {
    (4 - (p as usize % 4)) % 4
}

/// One node of the literal trie: children by scalar, and the lexicon entries
/// that end exactly here (ordered by code, matching the tie-break).
#[derive(Debug, Clone, Default)]
struct TrieNode {
    children: BTreeMap<char, usize>,
    entries: Vec<usize>,
}

pub use crate::encoder::EncodedSegment;

/// A validated lexicon plus precomputed indexes. `Codec` is immutable; session
/// state lives in `engine`.
#[derive(Debug, Clone)]
pub struct Codec {
    pub lexicon: Lexicon,
    by_first: BTreeMap<char, Vec<usize>>,
    by_code: BTreeMap<String, usize>,
    trie: Vec<TrieNode>,
}

fn index_entries(
    lexicon: &Lexicon,
    by_first: &mut BTreeMap<char, Vec<usize>>,
    by_code: &mut BTreeMap<String, usize>,
) -> Result<()> {
    for (i, e) in lexicon.entries.iter().enumerate() {
        by_code.insert(e.code.clone(), i);
        if e.kind == TokenKind::Control {
            continue;
        }
        let first = e
            .literal
            .chars()
            .next()
            .ok_or_else(|| Error::Lexicon(format!("empty literal in {}", e.code)))?;
        by_first.entry(first).or_default().push(i);
    }
    for v in by_first.values_mut() {
        v.sort_by(|a, b| lexicon.entries[*a].code.cmp(&lexicon.entries[*b].code));
    }
    Ok(())
}

// Literal trie: a walk from a text position yields exactly the entries that can
// start there, in code order.
fn build_trie(lexicon: &Lexicon) -> Vec<TrieNode> {
    let mut trie = vec![TrieNode::default()];
    for (i, e) in lexicon.entries.iter().enumerate() {
        if e.kind == TokenKind::Control {
            continue;
        }
        let mut node = 0usize;
        for ch in e.literal.chars() {
            node = match trie[node].children.get(&ch) {
                Some(next) => *next,
                None => {
                    let next = trie.len();
                    trie.push(TrieNode::default());
                    trie[node].children.insert(ch, next);
                    next
                }
            };
        }
        trie[node].entries.push(i);
    }
    for node in &mut trie {
        node.entries
            .sort_by(|a, b| lexicon.entries[*a].code.cmp(&lexicon.entries[*b].code));
    }
    trie
}

impl Codec {
    pub fn new(lexicon: Lexicon) -> Result<Self> {
        lexicon.validate()?;
        let mut by_first: BTreeMap<char, Vec<usize>> = BTreeMap::new();
        let mut by_code = BTreeMap::new();
        index_entries(&lexicon, &mut by_first, &mut by_code)?;
        let trie = build_trie(&lexicon);
        Ok(Codec {
            lexicon,
            by_first,
            by_code,
            trie,
        })
    }

    /// Entries whose literal matches `chars[start..]`, in code order. Appends to
    /// `out` and returns nothing; the caller owns the buffer.
    pub(crate) fn matching_entries(&self, chars: &[char], start: usize, out: &mut Vec<u32>) {
        out.clear();
        let mut node = 0usize;
        for ch in &chars[start..] {
            match self.trie[node].children.get(ch) {
                Some(&next) => {
                    node = next;
                    for i in &self.trie[node].entries {
                        out.push(*i as u32);
                    }
                }
                None => break,
            }
        }
    }

    pub fn reference_from_rows(rows: &[crate::lexicon::FrequencyRow]) -> Result<Self> {
        Codec::new(Lexicon::reference_from_rows(rows)?)
    }

    pub fn empty_reference() -> Result<Self> {
        Codec::reference_from_rows(&[])
    }

    pub fn content_hash(&self) -> Result<ContentHash> {
        self.lexicon.content_hash()
    }

    pub fn entry_by_code(&self, code: &str) -> Option<&LexiconEntry> {
        self.by_code.get(code).map(|i| &self.lexicon.entries[*i])
    }

    pub fn codes_for_first(&self, c: char) -> impl Iterator<Item = &LexiconEntry> {
        self.by_first
            .get(&c)
            .into_iter()
            .flatten()
            .map(|i| &self.lexicon.entries[*i])
    }

    /// Encode a sequence of semantic actions, inserting explicit controls in
    /// the same musical stream. Unsupported combinations are errors, never
    /// silent substitutions.
    pub fn encode_actions(&self, actions: &[Action]) -> Result<String> {
        let mut out = String::new();
        let mut phase = 0u8;
        let mut finished = false;
        for action in actions {
            match action {
                Action::InsertLiteral { text, .. } => {
                    let (body, p) = self.encode_body(text, phase)?;
                    out.push_str(&body);
                    phase = p;
                }
                Action::SetDocument { .. } => {
                    return Err(Error::Unsupported(
                        "SetDocument is an editor action, not a musical outline".into(),
                    ))
                }
                Action::UndoToken => {
                    out.push_str("F2");
                    phase = (phase + 2) % 4;
                }
                Action::DeleteGrapheme => {
                    out.push_str("F3");
                    phase = (phase + 2) % 4;
                }
                Action::CancelPrefix => {
                    out.push_str("F4");
                    phase = (phase + 2) % 4;
                }
                Action::CapNext => {
                    out.push_str("F5");
                    phase = (phase + 2) % 4;
                }
                Action::ToggleLiteralMode => {
                    out.push_str("F6");
                    phase = (phase + 2) % 4;
                }
                Action::SetMode { .. } => {
                    return Err(Error::Unsupported(
                        "exact/formatted mode is a session setting, not a hex opcode".into(),
                    ))
                }
                Action::FinishParagraph { newline } => {
                    if *newline != NewlineKind::Lf {
                        return Err(Error::Unsupported(
                            "F7 is defined as LF in protocol v1; use an explicit literal for CRLF"
                                .into(),
                        ));
                    }
                    out.push_str("F7");
                    phase = (phase + 2) % 4;
                }
                Action::Finish => {
                    out.push_str("F0");
                    for _ in 0..close_padding((phase + 2) % 4) {
                        out.push('0');
                    }
                    finished = true;
                    phase = 0;
                    break;
                }
            }
        }
        if !finished {
            out.push_str("F0");
            for _ in 0..close_padding((phase + 2) % 4) {
                out.push('0');
            }
        }
        Ok(out)
    }

    /// Reference decoder: the exact Python-oracle behavior. Controls and
    /// extension words are errors here by design.
    pub fn decode_reference(&self, digits: &str) -> Result<String> {
        let mut d = Decoder::new_borrowed(self, DecodeMode::Reference);
        let mut out = String::new();
        for c in digits.chars() {
            for ev in d.push(c)? {
                match ev {
                    crate::decoder::DecodeEvent::Text { text, .. } => out.push_str(&text),
                    crate::decoder::DecodeEvent::End => {}
                    crate::decoder::DecodeEvent::Action { .. } => {
                        return Err(Error::Codec("control in reference mode".into()))
                    }
                }
            }
        }
        d.finish_input()?;
        Ok(out)
    }

    /// Production text decode: protocol v1, `Text` and `End` only. A control
    /// outline in a text-only stream is an explicit error, never dropped.
    pub fn decode_production_text(&self, digits: &str) -> Result<String> {
        let mut d = Decoder::new_borrowed(self, DecodeMode::V1);
        let mut out = String::new();
        for c in digits.chars() {
            for ev in d.push(c)? {
                match ev {
                    crate::decoder::DecodeEvent::Text { text, .. } => out.push_str(&text),
                    crate::decoder::DecodeEvent::End => {}
                    crate::decoder::DecodeEvent::Action { .. } => {
                        return Err(Error::Codec(
                            "control in text-only production decode".into(),
                        ))
                    }
                }
            }
        }
        d.finish_input()?;
        Ok(out)
    }

    pub fn decode_v1(&self, digits: &str) -> Result<Vec<crate::decoder::DecodeEvent>> {
        let mut d = Decoder::new_borrowed(self, DecodeMode::V1);
        let mut out = Vec::new();
        for c in digits.chars() {
            out.extend(d.push(c)?);
        }
        d.finish_input()?;
        Ok(out)
    }

    /// Payload cost in cells, excluding END and cadence overhead. Used only by
    /// offline evaluation; not a production encoder.
    pub fn payload_cells(
        &self,
        text: &str,
        restrict_to: Option<&dyn Fn(&LexiconEntry) -> bool>,
    ) -> Result<u64> {
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len();
        let offsets: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let mut dp = vec![u64::MAX; n + 1];
        dp[0] = 0;
        for i in 0..n {
            if dp[i] == u64::MAX {
                continue;
            }
            let byte = offsets[i];
            for e in self.codes_for_first(chars[i]) {
                if let Some(f) = restrict_to {
                    if !f(e) {
                        continue;
                    }
                }
                if text[byte..].starts_with(&e.literal) {
                    let j = i + e.literal.chars().count();
                    dp[j] = dp[j].min(dp[i] + e.code.len() as u64);
                }
            }
            dp[i + 1] = dp[i + 1].min(dp[i] + 8);
        }
        Ok(dp[n])
    }

    /// Literal-only payload cost: space and `E` character codes, fallback F1.
    pub fn literal_payload_cells(&self, text: &str) -> Result<u64> {
        self.payload_cells(
            text,
            Some(&|e: &LexiconEntry| e.code == "0" || e.code.starts_with('E')),
        )
    }

    /// All dictionary literals, for UI hint lists. Controls have empty literal
    /// and are excluded.
    pub fn literals(&self) -> impl Iterator<Item = (&str, &str)> {
        self.lexicon
            .entries
            .iter()
            .filter(|e| e.kind != TokenKind::Control)
            .map(|e| (e.code.as_str(), e.literal.as_str()))
    }
}

/// Parse a hex outline into digits, rejecting non-hex characters.
pub fn parse_outline(s: &str) -> Result<Vec<Digit>> {
    s.chars()
        .enumerate()
        .map(|(i, c)| {
            Digit::from_hex(c)
                .ok_or_else(|| Error::Codec(format!("non-hex character {c:?} at index {i}")))
        })
        .collect()
}

/// Validate that a code uses a known fixed length. `F` codes are checked by the
/// decoder, which needs the second digit.
pub fn legacy_length(first: char) -> Option<usize> {
    match first {
        '0'..='7' => Some(1),
        '8'..='B' => Some(2),
        'C'..='E' => Some(3),
        _ => None,
    }
}

pub fn code_is_word_family(code: &str) -> bool {
    matches!(code.chars().next(), Some('0'..='E'))
}

pub fn punct_set() -> &'static [char] {
    PUNCT
}

pub fn hex_alphabet() -> &'static str {
    HEX
}

pub fn entry_actions(e: &LexiconEntry) -> Vec<Action> {
    match e.kind {
        TokenKind::Control => vec![e.action()],
        _ => vec![Action::InsertLiteral {
            text: e.literal.clone(),
            kind: Some(e.kind),
            outline_id: Some(e.outline_id.clone()),
        }],
    }
}

pub fn mode_action(mode: EntryMode) -> Action {
    Action::SetMode { mode }
}

#[cfg(test)]
#[path = "codec_tests.rs"]
mod tests;

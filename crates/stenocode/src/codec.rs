//! Prefix codec over hex outlines, with the exact reference encoder DP.
//!
//! The code is a prefix code: family is selected by the first digit, and length
//! is fixed inside the family. `F1` is the universal Unicode scalar escape;
//! `F0` is the explicit END. `F8..FD` are production word extensions with a
//! fixed five-digit length. Reserved `FE/FF` are never text.

use crate::decoder::{DecodeMode, Decoder};
use crate::lexicon::{is_cadence_literal, Lexicon, LexiconEntry, CADENCE, HEX, PUNCT};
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

/// DP decision for one (text position, phase). The code and literal strings are
/// reconstructed after the DP, so the inner loop allocates nothing.
#[derive(Debug, Clone, Copy)]
struct Step {
    /// Index into `lexicon.entries`, or `FALLBACK` for the F1 escape.
    entry: u32,
    pad: u8,
    next_phase: u8,
    lit_chars: u32,
}

const FALLBACK: u32 = u32::MAX;

/// A validated lexicon plus precomputed indexes. `Codec` is immutable; session
/// state lives in `engine`.
#[derive(Debug, Clone)]
pub struct Codec {
    pub lexicon: Lexicon,
    by_first: BTreeMap<char, Vec<usize>>,
    by_code: BTreeMap<String, usize>,
    trie: Vec<TrieNode>,
}

impl Codec {
    pub fn new(lexicon: Lexicon) -> Result<Self> {
        lexicon.validate()?;
        let mut by_first: BTreeMap<char, Vec<usize>> = BTreeMap::new();
        let mut by_code = BTreeMap::new();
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
        // Literal trie: a walk from a text position yields exactly the entries
        // that can start there, in code order.
        let mut trie = vec![TrieNode::default()];
        for (i, e) in lexicon.entries.iter().enumerate() {
            if e.kind == TokenKind::Control {
                continue;
            }
            let mut node = 0usize;
            for ch in e.literal.chars() {
                let next = match trie[node].children.get(&ch) {
                    Some(next) => *next,
                    None => {
                        let next = trie.len();
                        trie.push(TrieNode::default());
                        trie[node].children.insert(ch, next);
                        next
                    }
                };
                node = next;
            }
            trie[node].entries.push(i);
        }
        for node in &mut trie {
            node.entries
                .sort_by(|a, b| lexicon.entries[*a].code.cmp(&lexicon.entries[*b].code));
        }
        Ok(Codec {
            lexicon,
            by_first,
            by_code,
            trie,
        })
    }

    /// Entries whose literal matches `chars[start..]`, in code order. Appends to
    /// `out` and returns nothing; the caller owns the buffer.
    fn matching_entries(&self, chars: &[char], start: usize, out: &mut Vec<u32>) {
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

    /// Exact reference encoding with shortest-path DP over text position and
    /// phase. Tie-break is `(cost, code, literal, pad, next_phase)`.
    pub fn encode(&self, text: &str) -> Result<String> {
        let (mut body, end) = self.encode_parts(text)?;
        body.push_str(&end);
        Ok(body)
    }

    /// Body and `F0` terminator separately. Metrics must count them apart: the
    /// terminator is not part of the text payload.
    pub fn encode_parts(&self, text: &str) -> Result<(String, String)> {
        let (body, phase) = self.encode_body(text, 0)?;
        let mut end = String::from("F0");
        for _ in 0..close_padding((phase + 2) % 4) {
            end.push('0');
        }
        Ok((body, end))
    }

    /// Encode a text segment starting at an arbitrary phase, without the final
    /// F0. Returns the body and the phase after it.
    pub fn encode_body(&self, text: &str, start_phase: u8) -> Result<(String, u8)> {
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len();
        let mut cost = vec![[0u64; 4]; n + 1];
        let mut best: Vec<[Option<Step>; 4]> = vec![[None; 4]; n + 1];
        let mut entries: Vec<u32> = Vec::new();
        for i in (0..n).rev() {
            // Only entries that really start here, plus the universal escape.
            self.matching_entries(&chars, i, &mut entries);
            let fallback_code = format!("F1{:06X}", chars[i] as u32);
            let fallback_literal = chars[i].to_string();
            let fallback_cadence = CADENCE.contains(chars[i]);
            // A pathological caller could request phase >= 4; normalize to the
            // only four semantic phases.
            for p in 0..4u8 {
                let mut chosen: Option<(u64, u32, usize, u8)> = None;
                for entry in entries.iter().copied().chain(std::iter::once(FALLBACK)) {
                    let (code_len, lit_chars, cadence) = if entry == FALLBACK {
                        (fallback_code.len(), 1usize, fallback_cadence)
                    } else {
                        let e = &self.lexicon.entries[entry as usize];
                        (
                            e.code.len(),
                            e.literal.chars().count(),
                            is_cadence_literal(&e.literal),
                        )
                    };
                    let after = ((p as usize + code_len) % 4) as u8;
                    let pad = if cadence { close_padding(after) } else { 0 };
                    let q = ((after as usize + pad) % 4) as u8;
                    let c = (code_len + pad) as u64;
                    let total = c
                        .checked_add(cost[i + lit_chars][q as usize])
                        .ok_or_else(|| Error::Codec("cost overflow".into()))?;
                    let candidate = (total, entry, pad, q);
                    chosen = Some(match chosen {
                        None => candidate,
                        Some(cur) => {
                            if self.better_entry(
                                &candidate,
                                &cur,
                                &fallback_code,
                                &fallback_literal,
                            ) {
                                candidate
                            } else {
                                cur
                            }
                        }
                    });
                }
                let (total, entry, pad, q) =
                    chosen.ok_or_else(|| Error::Codec("no encoding option".into()))?;
                cost[i][p as usize] = total;
                best[i][p as usize] = Some(Step {
                    entry,
                    pad: pad as u8,
                    next_phase: q,
                    lit_chars: match entry {
                        FALLBACK => 1,
                        e => self.lexicon.entries[e as usize].literal.chars().count() as u32,
                    },
                });
            }
        }
        let mut out = String::new();
        let mut i = 0usize;
        let mut p = start_phase % 4;
        while i < n {
            let step = best[i][p as usize]
                .ok_or_else(|| Error::Codec(format!("no path at char {i}, phase {p}")))?;
            if step.entry == FALLBACK {
                out.push_str(&format!("F1{:06X}", chars[i] as u32));
            } else {
                out.push_str(&self.lexicon.entries[step.entry as usize].code);
            }
            for _ in 0..step.pad {
                out.push('0');
            }
            i += step.lit_chars as usize;
            p = step.next_phase;
        }
        Ok((out, p))
    }

    /// Documented tie-break: `(cost, code, literal, pad, next_phase)`.
    fn better_entry(
        &self,
        candidate: &(u64, u32, usize, u8),
        current: &(u64, u32, usize, u8),
        fallback_code: &str,
        fallback_literal: &str,
    ) -> bool {
        let (code_a, literal_a) = self.entry_text(candidate.1, fallback_code, fallback_literal);
        let (code_b, literal_b) = self.entry_text(current.1, fallback_code, fallback_literal);
        (candidate.0, code_a, literal_a, candidate.2, candidate.3)
            < (current.0, code_b, literal_b, current.2, current.3)
    }

    fn entry_text<'a>(
        &'a self,
        entry: u32,
        fallback_code: &'a str,
        fallback_literal: &'a str,
    ) -> (&'a str, &'a str) {
        if entry == FALLBACK {
            (fallback_code, fallback_literal)
        } else {
            let e = &self.lexicon.entries[entry as usize];
            (e.code.as_str(), e.literal.as_str())
        }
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

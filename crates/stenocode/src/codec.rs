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

#[derive(Debug, Clone)]
struct Choice {
    code: String,
    literal_chars: usize,
    pad: usize,
    next_phase: u8,
}

/// A validated lexicon plus precomputed indexes. `Codec` is immutable; session
/// state lives in `engine`.
#[derive(Debug, Clone)]
pub struct Codec {
    pub lexicon: Lexicon,
    by_first: BTreeMap<char, Vec<usize>>,
    by_code: BTreeMap<String, usize>,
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
        Ok(Codec {
            lexicon,
            by_first,
            by_code,
        })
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
        let (body, phase) = self.encode_body(text, 0)?;
        let mut out = body;
        out.push_str("F0");
        for _ in 0..close_padding((phase + 2) % 4) {
            out.push('0');
        }
        Ok(out)
    }

    /// Encode a text segment starting at an arbitrary phase, without the final
    /// F0. Returns the body and the phase after it.
    pub fn encode_body(&self, text: &str, start_phase: u8) -> Result<(String, u8)> {
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len();
        let offsets: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let mut cost = vec![[0u64; 4]; n + 1];
        let mut best: Vec<[Option<Choice>; 4]> = vec![std::array::from_fn(|_| None); n + 1];
        for (i, ch) in chars.iter().enumerate().rev() {
            let byte = offsets[i];
            let mut opts: Vec<(String, String, usize, bool)> = Vec::new();
            for e in self.codes_for_first(*ch) {
                if text[byte..].starts_with(&e.literal) {
                    opts.push((
                        e.code.clone(),
                        e.literal.clone(),
                        e.literal.chars().count(),
                        is_cadence_literal(&e.literal),
                    ));
                }
            }
            let fallback_code = format!("F1{:06X}", *ch as u32);
            opts.push((fallback_code, ch.to_string(), 1, CADENCE.contains(*ch)));
            // A pathological caller could request phase >= 4; normalize to the
            // only four semantic phases.
            for p in 0..4u8 {
                let mut chosen: Option<(u64, String, String, usize, u8)> = None;
                for (code, literal, lit_chars, cadence) in &opts {
                    let after = ((p as usize + code.len()) % 4) as u8;
                    let pad = if *cadence { close_padding(after) } else { 0 };
                    let q = ((after as usize + pad) % 4) as u8;
                    let c = (code.len() + pad) as u64;
                    let total = c
                        .checked_add(cost[i + *lit_chars][q as usize])
                        .ok_or_else(|| Error::Codec("cost overflow".into()))?;
                    let candidate = (total, code.clone(), literal.clone(), pad, q);
                    chosen = Some(match chosen {
                        None => candidate,
                        Some(cur) => {
                            let a = (&candidate.1, &candidate.2);
                            let b = (&cur.1, &cur.2);
                            if (candidate.0, a, candidate.3, candidate.4) < (cur.0, b, cur.3, cur.4)
                            {
                                candidate
                            } else {
                                cur
                            }
                        }
                    });
                }
                let (total, code, literal, pad, q) =
                    chosen.ok_or_else(|| Error::Codec("no encoding option".into()))?;
                cost[i][p as usize] = total;
                best[i][p as usize] = Some(Choice {
                    code,
                    literal_chars: literal.chars().count(),
                    pad,
                    next_phase: q,
                });
            }
        }
        let mut out = String::new();
        let mut i = 0usize;
        let mut p = start_phase % 4;
        while i < n {
            let c = best[i][p as usize]
                .as_ref()
                .ok_or_else(|| Error::Codec(format!("no path at char {i}, phase {p}")))?;
            out.push_str(&c.code);
            for _ in 0..c.pad {
                out.push('0');
            }
            i += c.literal_chars;
            p = c.next_phase;
        }
        Ok((out, p))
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

    pub fn decode(&self, digits: &str) -> Result<String> {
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
mod tests {
    use super::*;
    use crate::lexicon::parse_frequency_tsv;

    fn sample_codec() -> Codec {
        let rows = parse_frequency_tsv(
            "я 100\nне 90\nчто 80\nв 70\nи 60\nты 50\nэто 40\nна 30\nс 20\nон 10\n",
        );
        Codec::reference_from_rows(&rows).unwrap()
    }

    #[test]
    fn empty_text_is_f000() {
        let c = sample_codec();
        let e = c.encode("").unwrap();
        println!("empty encode = {e:?}");
        assert_eq!(e, "F000");
        println!("decode = {:?}", c.decode("F000"));
    }

    #[test]
    fn direct_word_and_cadence_roundtrip() {
        let c = sample_codec();
        let d = c.encode("я не знаю.").unwrap();
        assert!(d.starts_with('1'));
        assert_eq!(c.decode(&d).unwrap(), "я не знаю.");
        assert_eq!(d.len() % 4, 0);
    }

    #[test]
    fn unicode_escape_roundtrip() {
        let c = sample_codec();
        for ch in ['😀', '𠀀', '\u{10FFFF}', '\0'] {
            let d = c.encode(&ch.to_string()).unwrap();
            assert!(d.contains("F1"));
            assert_eq!(c.decode(&d).unwrap(), ch.to_string());
        }
        for ch in ['ё', 'Ё'] {
            let d = c.encode(&ch.to_string()).unwrap();
            assert_eq!(c.decode(&d).unwrap(), ch.to_string());
        }
    }

    #[test]
    fn rejects_surrogate_and_reserved() {
        let c = sample_codec();
        assert!(c.decode("F100D800F000").is_err());
        assert!(c.decode("F20000").is_err());
        assert!(c.decode("F1FFFFFFF000").is_err());
    }

    #[test]
    fn dictionary_prefix_free_and_reference_size() {
        let c = sample_codec();
        c.lexicon.validate().unwrap();
        assert!(c.lexicon.entries.len() > 150);
    }

    #[test]
    fn encode_actions_controls() {
        let c = sample_codec();
        let acts = vec![
            Action::InsertLiteral {
                text: "я".into(),
                kind: Some(TokenKind::Word),
                outline_id: None,
            },
            Action::UndoToken,
            Action::Finish,
        ];
        let s = c.encode_actions(&acts).unwrap();
        let ev = c.decode_v1(&s).unwrap();
        assert!(ev.iter().any(|e| matches!(
            e,
            crate::decoder::DecodeEvent::Action {
                action: Action::UndoToken,
                ..
            }
        )));
    }

    #[test]
    fn transactional_controls_decode_in_order() {
        let c = sample_codec();
        let acts = vec![
            Action::insert_literal("я", TokenKind::Word),
            Action::UndoToken,
            Action::insert_literal("не", TokenKind::Word),
            Action::FinishParagraph {
                newline: NewlineKind::Lf,
            },
            Action::Finish,
        ];
        let s = c.encode_actions(&acts).unwrap();
        let ev = c.decode_v1(&s).unwrap();
        let kinds: Vec<String> = ev
            .iter()
            .map(|e| match e {
                crate::decoder::DecodeEvent::Text { text, .. } => format!("text:{text}"),
                crate::decoder::DecodeEvent::Action { action, .. } => format!("action:{action}"),
                crate::decoder::DecodeEvent::End => "end".into(),
            })
            .collect();
        assert!(kinds.iter().any(|k| k == "action:UndoToken"));
        assert!(kinds
            .iter()
            .any(|k| k.starts_with("action:FinishParagraph")));
        assert_eq!(kinds.last().map(String::as_str), Some("end"));
    }

    #[test]
    fn encode_body_matches_full_without_end() {
        let c = sample_codec();
        let full = c.encode("привет, мир!").unwrap();
        let (body, p) = c.encode_body("привет, мир!", 0).unwrap();
        assert!(full.starts_with(&body));
        let pad = close_padding((p + 2) % 4);
        assert_eq!(&full[body.len()..], format!("F0{}", "0".repeat(pad)));
    }

    #[test]
    fn exact_unicode_is_not_normalized() {
        let c = sample_codec();
        let text = "Е ё Е\u{0308} \r\n\u{a0}";
        assert_eq!(c.decode(&c.encode(text).unwrap()).unwrap(), text);
    }
}

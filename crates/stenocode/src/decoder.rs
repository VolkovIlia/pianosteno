//! Incremental prefix decoder. A token is emitted only after all of its digits
//! (and any mandatory cadence bridge) have arrived, so the engine never
//! commits a partial literal.

use crate::codec::{close_padding, Codec};
use crate::lexicon::{is_cadence_literal, CADENCE};
use pianosteno_model::{Action, EntryMode, Error, NewlineKind, Result};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecodeMode {
    /// Exact Python-oracle compatibility: F2..FF are errors.
    Reference,
    /// Protocol v1: controls F2..F7 and F8..FD extension words.
    V1,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DecodeEvent {
    Text {
        text: String,
        code: String,
        phase_after: u8,
        cadence_bridge: usize,
    },
    Action {
        action: Action,
        code: String,
        phase_after: u8,
    },
    End,
}

impl DecodeEvent {
    pub fn is_end(&self) -> bool {
        matches!(self, DecodeEvent::End)
    }
}

/// Streaming decoder over hex digits. Feed one character at a time; it buffers
/// until a complete token is available.
#[derive(Debug, Clone)]
enum CodecRef<'a> {
    Borrowed(&'a Codec),
    Owned(Arc<Codec>),
}

impl CodecRef<'_> {
    fn get(&self) -> &Codec {
        match self {
            CodecRef::Borrowed(c) => c,
            CodecRef::Owned(c) => c,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Decoder<'a> {
    codec: CodecRef<'a>,
    mode: DecodeMode,
    buffer: String,
    phase: u8,
    finished: bool,
    literal_mode: bool,
}

impl<'a> Decoder<'a> {
    pub fn new_borrowed(codec: &'a Codec, mode: DecodeMode) -> Self {
        Decoder {
            codec: CodecRef::Borrowed(codec),
            mode,
            buffer: String::new(),
            phase: 0,
            finished: false,
            literal_mode: false,
        }
    }

    pub fn new_owned(codec: Arc<Codec>, mode: DecodeMode) -> Self {
        Decoder {
            codec: CodecRef::Owned(codec),
            mode,
            buffer: String::new(),
            phase: 0,
            finished: false,
            literal_mode: false,
        }
    }

    pub fn phase(&self) -> u8 {
        self.phase
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn literal_mode(&self) -> bool {
        self.literal_mode
    }

    pub fn pending(&self) -> &str {
        &self.buffer
    }

    /// Push one hex digit. Returns every event completed by this digit.
    pub fn push(&mut self, c: char) -> Result<Vec<DecodeEvent>> {
        if self.finished {
            return Err(Error::Codec("digits after END".into()));
        }
        if !c.is_ascii_hexdigit() {
            return Err(Error::Codec(format!("non-hex digit {c:?}")));
        }
        self.buffer.push(c.to_ascii_uppercase());
        let mut out = Vec::new();
        while let Some(ev) = self.try_parse()? {
            let end = ev.is_end();
            out.push(ev);
            if end {
                break;
            }
        }
        Ok(out)
    }

    pub fn push_str(&mut self, s: &str) -> Result<Vec<DecodeEvent>> {
        let mut out = Vec::new();
        for c in s.chars() {
            out.extend(self.push(c)?);
        }
        Ok(out)
    }

    /// Validate that the stream ended with an explicit END and no partial token.
    pub fn finish_input(&self) -> Result<()> {
        if !self.finished {
            return Err(Error::Codec("missing END".into()));
        }
        if !self.buffer.is_empty() {
            return Err(Error::Codec("trailing digits after END".into()));
        }
        Ok(())
    }

    fn try_parse(&mut self) -> Result<Option<DecodeEvent>> {
        if self.buffer.is_empty() {
            return Ok(None);
        }
        let bytes = self.buffer.as_bytes();
        let first = bytes[0] as char;
        let mut total = match first {
            '0'..='7' => 1,
            '8'..='B' => 2,
            'C'..='E' => 3,
            'F' => {
                if bytes.len() < 2 {
                    return Ok(None);
                }
                match bytes[1] as char {
                    '0' => 2 + close_padding(((self.phase as usize + 2) % 4) as u8),
                    '1' => 8,
                    '2'..='7' => {
                        if self.mode != DecodeMode::V1 {
                            return Err(Error::Codec(format!(
                                "reserved control F{} in reference mode",
                                bytes[1] as char
                            )));
                        }
                        2
                    }
                    '8'..='D' => {
                        if self.mode != DecodeMode::V1 {
                            return Err(Error::Codec(format!(
                                "reserved extension F{} in reference mode",
                                bytes[1] as char
                            )));
                        }
                        5
                    }
                    _ => {
                        return Err(Error::Codec(format!(
                            "reserved opcode F{}",
                            bytes[1] as char
                        )))
                    }
                }
            }
            _ => return Err(Error::Codec(format!("invalid hex digit {first:?}"))),
        };
        if self.buffer.len() < total {
            return Ok(None);
        }
        let token: String = self.buffer[..total].to_string();
        let first_two = &token[..2.min(token.len())];

        if first_two == "F0" {
            if token.chars().skip(2).any(|c| c != '0') {
                return Err(Error::Codec("nonzero cadence bridge after F0".into()));
            }
            self.buffer.drain(..total);
            self.finished = true;
            return Ok(Some(DecodeEvent::End));
        }

        if first_two == "F1" {
            let scalar = u32::from_str_radix(&token[2..8], 16)
                .map_err(|e| Error::Codec(format!("bad scalar payload: {e}")))?;
            let ch = char::from_u32(scalar).ok_or(Error::InvalidScalar(scalar))?;
            let literal = ch.to_string();
            let pad = if CADENCE.contains(ch) {
                close_padding(((self.phase as usize + 8) % 4) as u8)
            } else {
                0
            };
            total += pad;
            if self.buffer.len() < total {
                return Ok(None);
            }
            if self.buffer.as_bytes()[8..total].iter().any(|b| *b != b'0') {
                return Err(Error::Codec("nonzero cadence bridge after F1".into()));
            }
            self.buffer.drain(..total);
            self.phase = ((self.phase as usize + total) % 4) as u8;
            return Ok(Some(DecodeEvent::Text {
                text: literal,
                code: token,
                phase_after: self.phase,
                cadence_bridge: pad,
            }));
        }

        if token.len() == 2 && token.starts_with('F') {
            let action = match first_two {
                "F2" => Action::UndoToken,
                "F3" => Action::DeleteGrapheme,
                "F4" => Action::CancelPrefix,
                "F5" => Action::CapNext,
                "F6" => {
                    self.literal_mode = !self.literal_mode;
                    Action::ToggleLiteralMode
                }
                "F7" => Action::FinishParagraph {
                    newline: NewlineKind::Lf,
                },
                other => return Err(Error::Codec(format!("unknown control {other}"))),
            };
            self.buffer.drain(..2);
            self.phase = ((self.phase as usize + 2) % 4) as u8;
            return Ok(Some(DecodeEvent::Action {
                action,
                code: token,
                phase_after: self.phase,
            }));
        }

        let entry = self
            .codec
            .get()
            .entry_by_code(&token)
            .ok_or_else(|| Error::Codec(format!("unassigned outline {token:?}")))?;
        let literal = entry.literal.clone();
        let pad = if is_cadence_literal(&literal) {
            close_padding(((self.phase as usize + total) % 4) as u8)
        } else {
            0
        };
        total += pad;
        if self.buffer.len() < total {
            return Ok(None);
        }
        if self.buffer.as_bytes()[token.len()..total]
            .iter()
            .any(|b| *b != b'0')
        {
            return Err(Error::Codec("nonzero cadence bridge".into()));
        }
        self.buffer.drain(..total);
        self.phase = ((self.phase as usize + total) % 4) as u8;
        Ok(Some(DecodeEvent::Text {
            text: literal,
            code: token,
            phase_after: self.phase,
            cadence_bridge: pad,
        }))
    }
}

/// Convenience: decode a complete reference stream to exact text.
pub fn decode_text(codec: &Codec, digits: &str) -> Result<String> {
    codec.decode(digits)
}

/// Format an arbitrary scalar as its universal escape plus END bridge. This is
/// the decoder-side primitive used by exhaustive scalar tests.
pub fn scalar_alone(ch: char) -> String {
    let mut s = format!("F1{:06X}", ch as u32);
    let pad = if CADENCE.contains(ch) {
        close_padding(0)
    } else {
        0
    };
    s.push_str(&"0".repeat(pad));
    s.push_str("F000");
    s
}

/// Literal mode helper for UI: the next scalar is always encodable by F1.
pub fn literal_escape(ch: char) -> String {
    format!("F1{:06X}", ch as u32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecoderModeName {
    Reference,
    V1,
}

impl From<DecodeMode> for DecoderModeName {
    fn from(m: DecodeMode) -> Self {
        match m {
            DecodeMode::Reference => DecoderModeName::Reference,
            DecodeMode::V1 => DecoderModeName::V1,
        }
    }
}

/// The exact text of an action, if it is an insertion. Kept here so engine and
/// editor share one definition.
pub fn action_text(a: &Action) -> Option<&str> {
    a.appended_text()
}

pub fn entry_mode_default() -> EntryMode {
    EntryMode::Exact
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::Codec;
    use crate::lexicon::{parse_frequency_tsv, Lexicon};

    fn codec() -> Codec {
        let rows =
            parse_frequency_tsv("я 10\nне 9\nчто 8\nв 7\nи 6\nты 5\nэто 4\nна 3\nс 2\nон 1\n");
        Codec::new(Lexicon::reference_from_rows(&rows).unwrap()).unwrap()
    }

    #[test]
    fn incremental_token_waits_for_all_digits() {
        let c = codec();
        let mut d = Decoder::new_borrowed(&c, DecodeMode::Reference);
        assert!(d.push('8').unwrap().is_empty());
        assert!(d.push('0').unwrap().is_empty()); // punctuation still needs bridge (phase 2)
        assert!(d.push('0').unwrap().is_empty());
        let ev = d.push('0').unwrap();
        assert_eq!(ev.len(), 1);
        assert!(matches!(&ev[0], DecodeEvent::Text { text, .. } if text == "."));
    }

    #[test]
    fn f1_waits_for_full_scalar() {
        let c = codec();
        let mut d = Decoder::new_borrowed(&c, DecodeMode::Reference);
        let mut evs = Vec::new();
        for ch in "F101F600".chars() {
            evs.extend(d.push(ch).unwrap());
        }
        assert_eq!(evs.len(), 1);
        assert!(matches!(&evs[0], DecodeEvent::Text { text, .. } if text == "😀"));
        evs.extend(d.push('F').unwrap());
        evs.extend(d.push('0').unwrap());
        evs.extend(d.push('0').unwrap());
        evs.extend(d.push('0').unwrap());
        assert!(d.is_finished());
    }

    #[test]
    fn controls_only_in_v1() {
        let c = codec();
        let mut d = Decoder::new_borrowed(&c, DecodeMode::Reference);
        assert!(d.push('F').and_then(|_| d.push('2')).is_err());
        let mut d = Decoder::new_borrowed(&c, DecodeMode::V1);
        let evs = d.push('F').unwrap();
        assert!(evs.is_empty());
        let evs = d.push('2').unwrap();
        assert!(matches!(
            &evs[0],
            DecodeEvent::Action {
                action: Action::UndoToken,
                ..
            }
        ));
    }

    #[test]
    fn nonzero_bridge_rejected() {
        let c = codec();
        // One space token leaves phase=1. F1 "." then requires three zero
        // bridge digits; feed three ones instead.
        let mut d = Decoder::new_borrowed(&c, DecodeMode::Reference);
        let mut result = Ok(Vec::new());
        for ch in "0F100002E111".chars() {
            result = d.push(ch);
        }
        assert!(result.is_err());
    }

    #[test]
    fn scalar_cadence_bridge_is_consumed() {
        let c = codec();
        let mut d = Decoder::new_borrowed(&c, DecodeMode::Reference);
        let mut evs = Vec::new();
        for ch in "0F100002E000".chars() {
            evs.extend(d.push(ch).unwrap());
        }
        assert!(
            matches!(&evs[1], DecodeEvent::Text { text, cadence_bridge: 3, .. } if text == ".")
        );
    }
}

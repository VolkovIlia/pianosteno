//! Grapheme-aware document journal and SQLite persistence boundary.
//!
//! Steno operations are append-only except for `DeleteGrapheme`; token undo
//! removes the last committed insertion only when it is still at the end. Any
//! external edit that invalidates that positional contract returns an explicit
//! error rather than corrupting text.

use pianosteno_model::{Action, ContentHash, EntryMode, Error, NewlineKind, Result, TokenKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use unicode_segmentation::UnicodeSegmentation;

pub mod storage;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub revision: u64,
    pub action: Action,
    pub text_before_len: usize,
    pub text_after_len: usize,
    pub before_hash: String,
    pub after_hash: String,
}

#[derive(Debug, Clone)]
enum Inverse {
    RemoveEnd { bytes: usize },
    RestoreEnd { text: String },
}

#[derive(Debug, Clone)]
pub struct Document {
    text: String,
    revision: u64,
    journal: Vec<JournalEntry>,
    undo: Vec<Inverse>,
    mode: EntryMode,
    literal_mode: bool,
    cap_next: bool,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

fn hash(text: &str) -> String {
    let mut h = Sha256::new();
    h.update(text.as_bytes());
    hex::encode(h.finalize())
}

impl Document {
    pub fn new() -> Self {
        Document {
            text: String::new(),
            revision: 0,
            journal: Vec::new(),
            undo: Vec::new(),
            mode: EntryMode::Exact,
            literal_mode: false,
            cap_next: false,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn journal(&self) -> &[JournalEntry] {
        &self.journal
    }
    pub fn mode(&self) -> EntryMode {
        self.mode
    }
    pub fn literal_mode(&self) -> bool {
        self.literal_mode
    }
    pub fn content_hash(&self) -> ContentHash {
        ContentHash::of(self.text.as_bytes())
    }

    /// Apply one semantic action transactionally. On error no text or journal
    /// state is changed.
    pub fn apply(&mut self, action: Action) -> Result<()> {
        let before = self.text.clone();
        let before_len = before.len();
        let before_hash = hash(&before);
        let mut inverse: Option<Inverse> = None;
        match &action {
            Action::InsertLiteral { text, .. } => {
                if text.is_empty() {
                    return Err(Error::Validation("empty literal insertion".into()));
                }
                let mut insert = text.clone();
                if self.cap_next {
                    insert = uppercase_first(&insert);
                    self.cap_next = false;
                }
                self.text.push_str(&insert);
                inverse = Some(Inverse::RemoveEnd {
                    bytes: self.text.len() - before_len,
                });
            }
            Action::SetDocument { text } => {
                self.text = text.clone();
                self.undo.clear();
            }
            Action::UndoToken => {
                let inv = self
                    .undo
                    .pop()
                    .ok_or_else(|| Error::Validation("nothing to undo".into()))?;
                match inv.clone() {
                    Inverse::RemoveEnd { bytes } => {
                        if bytes > self.text.len() {
                            self.undo.push(inv);
                            return Err(Error::State("undo range exceeds document".into()));
                        }
                        self.text.truncate(self.text.len() - bytes);
                    }
                    Inverse::RestoreEnd { text } => {
                        if !self.text.is_empty() {
                            self.undo.push(inv);
                            return Err(Error::State(
                                "grapheme undo is only positional at the end".into(),
                            ));
                        }
                        self.text = text;
                    }
                }
                // Undo is itself not re-undoable in this MVP; a new insertion
                // clears the inverse we would need.
            }
            Action::DeleteGrapheme => {
                let Some((start, g)) = last_grapheme(&self.text) else {
                    return Err(Error::Validation("no grapheme to delete".into()));
                };
                let removed = g.to_owned();
                self.text.truncate(start);
                inverse = Some(Inverse::RestoreEnd { text: removed });
            }
            Action::Finish => {}
            Action::CapNext => {
                self.cap_next = true;
            }
            Action::SetMode { mode } => {
                self.mode = *mode;
            }
            Action::ToggleLiteralMode => {
                self.literal_mode = !self.literal_mode;
            }
            Action::CancelPrefix => {}
            Action::FinishParagraph { newline } => {
                if *newline == NewlineKind::Lf {
                    self.text.push('\n');
                } else {
                    self.text.push_str("\r\n");
                }
                inverse = Some(Inverse::RemoveEnd {
                    bytes: newline.as_str().len(),
                });
            }
        }
        if !matches!(action, Action::SetDocument { .. }) {
            if let Some(inv) = inverse {
                self.undo.push(inv);
            }
            self.revision += 1;
            let after_hash = hash(&self.text);
            self.journal.push(JournalEntry {
                revision: self.revision,
                action,
                text_before_len: before_len,
                text_after_len: self.text.len(),
                before_hash,
                after_hash,
            });
        }
        Ok(())
    }

    /// Append text outside the semantic journal (UI keyboard or clipboard).
    /// This invalidates positional token undo for the appended region.
    pub fn external_append(&mut self, text: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        self.text.push_str(text);
        self.undo.clear();
        self.revision += 1;
        Ok(())
    }

    /// Restore from a persisted exact text and revision. Used by crash/replay
    /// recovery; the journal is not fabricated.
    pub fn restore(text: String, revision: u64) -> Self {
        Document {
            text,
            revision,
            ..Self::new()
        }
    }

    /// Last committed token length (for UI preview of undo).
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.undo.clear();
        self.cap_next = false;
        self.revision += 1;
    }
}

fn last_grapheme(s: &str) -> Option<(usize, &str)> {
    let mut offset = 0usize;
    let mut last = None;
    for g in s.graphemes(true) {
        last = Some((offset, g));
        offset += g.len();
    }
    last
}

fn uppercase_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Convenience: token kind for a decoded outline; used by engine/UI.
pub fn kind_for_code(code: &str) -> TokenKind {
    match code.chars().next() {
        Some('0') => TokenKind::Space,
        Some('1'..='D') => TokenKind::Word,
        Some('E') => TokenKind::Literal,
        Some('F') => TokenKind::Control,
        _ => TokenKind::Literal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_unicode_is_not_normalized() {
        let mut d = Document::new();
        d.apply(Action::insert_literal(
            "Е ё Е\u{0308} \r\n",
            TokenKind::Literal,
        ))
        .unwrap();
        assert_eq!(d.text(), "Е ё Е\u{0308} \r\n");
    }

    #[test]
    fn undo_removes_a_whole_token() {
        let mut d = Document::new();
        d.apply(Action::insert_literal("привет", TokenKind::Word))
            .unwrap();
        d.apply(Action::insert_literal(" ", TokenKind::Space))
            .unwrap();
        d.apply(Action::UndoToken).unwrap();
        assert_eq!(d.text(), "привет");
        d.apply(Action::UndoToken).unwrap();
        assert_eq!(d.text(), "");
    }

    #[test]
    fn grapheme_delete_removes_whole_cluster() {
        let mut d = Document::new();
        d.apply(Action::insert_literal("a\u{0301}b", TokenKind::Literal))
            .unwrap();
        d.apply(Action::DeleteGrapheme).unwrap();
        assert_eq!(d.text(), "a\u{0301}");
        d.apply(Action::DeleteGrapheme).unwrap();
        assert_eq!(d.text(), "");
    }

    #[test]
    fn cap_next_is_explicit_and_one_shot() {
        let mut d = Document::new();
        d.apply(Action::CapNext).unwrap();
        d.apply(Action::insert_literal("привет", TokenKind::Word))
            .unwrap();
        d.apply(Action::insert_literal(" мир", TokenKind::Word))
            .unwrap();
        assert_eq!(d.text(), "Привет мир");
    }

    #[test]
    fn paragraph_is_exact_bytes() {
        let mut d = Document::new();
        d.apply(Action::FinishParagraph {
            newline: NewlineKind::CrLf,
        })
        .unwrap();
        assert_eq!(d.text(), "\r\n");
    }
}

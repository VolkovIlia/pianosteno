//! Grapheme-aware document journal and SQLite persistence boundary.
//!
//! Every text change is one journaled action with a positional inverse, so
//! `UndoToken` restores exactly the preceding text and fails atomically when
//! the document changed after that action. The journal is a SHA-256 hash chain:
//! each entry commits to the previous head plus the action, so a stored revision
//! can be verified without trusting the writer.

use pianosteno_model::{Action, ContentHash, EntryMode, Error, NewlineKind, Result, TokenKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use unicode_segmentation::UnicodeSegmentation;

pub mod storage;

/// First link of the hash chain. Changing it invalidates every stored journal.
pub const GENESIS: &str = "pianosteno-journal-v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub revision: u64,
    pub action: Action,
    pub text_before_len: usize,
    pub text_after_len: usize,
    /// Chain hash of the previous entry (or `SHA-256(GENESIS)`).
    pub before_hash: String,
    /// Chain hash including this action.
    pub after_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Inverse {
    /// This action inserted `text` at byte `start`; undo removes it.
    Remove { start: usize, text: String },
    /// This action removed `text` at byte `start`; undo puts it back.
    Restore { start: usize, text: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UndoEntry {
    inverse: Inverse,
    after_len: usize,
}

#[derive(Debug, Clone)]
pub struct Document {
    text: String,
    revision: u64,
    journal: Vec<JournalEntry>,
    undo: Vec<UndoEntry>,
    mode: EntryMode,
    literal_mode: bool,
    cap_next: bool,
    journal_head: String,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

fn genesis_head() -> String {
    sha256_hex(GENESIS.as_bytes())
}

/// One link of the chain: previous head, the exact action JSON, and both text
/// lengths. No other bytes of the document are hashed, so appending is O(action).
pub fn chain_hash(prev: &str, action_json: &[u8], before_len: usize, after_len: usize) -> String {
    let mut h = Sha256::new();
    h.update(prev.as_bytes());
    h.update([0u8]);
    h.update(action_json);
    h.update([0u8]);
    h.update(before_len.to_le_bytes());
    h.update(after_len.to_le_bytes());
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
            journal_head: genesis_head(),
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
    pub fn journal_head(&self) -> &str {
        &self.journal_head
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

    /// Apply one semantic action transactionally. On error no text, revision or
    /// journal state changes.
    pub fn apply(&mut self, action: Action) -> Result<()> {
        let action_json =
            serde_json::to_vec(&action).map_err(|e| Error::Storage(format!("action JSON: {e}")))?;
        let before_len = self.text.len();
        let before_head = self.journal_head.clone();
        let undone = self.apply_action(&action, before_len)?;
        let after_len = self.text.len();
        self.revision += 1;
        let after_head = chain_hash(&before_head, &action_json, before_len, after_len);
        self.journal.push(JournalEntry {
            revision: self.revision,
            action,
            text_before_len: before_len,
            text_after_len: after_len,
            before_hash: before_head,
            after_hash: after_head.clone(),
        });
        self.journal_head = after_head;
        if let Some(entry) = undone {
            self.undo.push(entry);
        }
        Ok(())
    }

    fn apply_action(&mut self, action: &Action, before_len: usize) -> Result<Option<UndoEntry>> {
        match action {
            Action::InsertLiteral { text, kind, .. } => {
                self.insert_literal(text, *kind, before_len)
            }
            Action::SetDocument { text } => {
                self.text = text.clone();
                self.undo.clear();
                self.cap_next = false;
                Ok(None)
            }
            Action::UndoToken => {
                self.undo_token()?;
                Ok(None)
            }
            Action::DeleteGrapheme => self.delete_grapheme(),
            Action::FinishParagraph { newline } => self.finish_paragraph(*newline, before_len),
            Action::CapNext => {
                self.cap_next = true;
                Ok(None)
            }
            Action::SetMode { mode } => {
                self.mode = *mode;
                Ok(None)
            }
            Action::ToggleLiteralMode => {
                self.literal_mode = !self.literal_mode;
                Ok(None)
            }
            Action::Finish | Action::CancelPrefix => Ok(None),
        }
    }

    fn insert_literal(
        &mut self,
        text: &str,
        kind: Option<TokenKind>,
        before_len: usize,
    ) -> Result<Option<UndoEntry>> {
        if text.is_empty() {
            return Err(Error::Validation("empty literal insertion".into()));
        }
        if self.literal_mode
            && matches!(
                kind,
                Some(TokenKind::Word) | Some(TokenKind::Morph) | Some(TokenKind::Phrase)
            )
        {
            return Err(Error::Validation(
                "literal mode accepts literal-only insertions".into(),
            ));
        }
        let mut insert = text.to_owned();
        if self.cap_next {
            insert = uppercase_first(&insert);
            self.cap_next = false;
        } else if self.mode == EntryMode::Formatted
            && matches!(kind, Some(TokenKind::Word))
            && self.at_sentence_start()
        {
            insert = uppercase_first(&insert);
        }
        self.text.push_str(&insert);
        Ok(Some(UndoEntry {
            inverse: Inverse::Remove {
                start: before_len,
                text: insert,
            },
            after_len: self.text.len(),
        }))
    }

    fn undo_token(&mut self) -> Result<()> {
        let entry = self
            .undo
            .pop()
            .ok_or_else(|| Error::Validation("nothing to undo".into()))?;
        if self.text.len() != entry.after_len {
            self.undo.push(entry);
            return Err(Error::State("document changed after this action".into()));
        }
        match &entry.inverse {
            Inverse::Remove { start, text } => {
                let end = start
                    .checked_add(text.len())
                    .ok_or_else(|| Error::State("undo range overflow".into()))?;
                if end != self.text.len() || &self.text[*start..] != text.as_str() {
                    self.undo.push(entry);
                    return Err(Error::State(
                        "undo range no longer matches the document tail".into(),
                    ));
                }
                self.text.truncate(*start);
            }
            Inverse::Restore { start, text } => {
                if *start > self.text.len() || !self.text.is_char_boundary(*start) {
                    self.undo.push(entry);
                    return Err(Error::State("undo position is not a boundary".into()));
                }
                self.text.insert_str(*start, text);
            }
        }
        Ok(())
    }

    fn delete_grapheme(&mut self) -> Result<Option<UndoEntry>> {
        let Some((start, g)) = last_grapheme(&self.text) else {
            return Err(Error::Validation("no grapheme to delete".into()));
        };
        let removed = g.to_owned();
        self.text.truncate(start);
        Ok(Some(UndoEntry {
            inverse: Inverse::Restore {
                start,
                text: removed,
            },
            after_len: self.text.len(),
        }))
    }

    fn finish_paragraph(
        &mut self,
        newline: NewlineKind,
        before_len: usize,
    ) -> Result<Option<UndoEntry>> {
        let inserted = newline.as_str();
        self.text.push_str(inserted);
        Ok(Some(UndoEntry {
            inverse: Inverse::Remove {
                start: before_len,
                text: inserted.to_string(),
            },
            after_len: self.text.len(),
        }))
    }

    /// True when the next word starts a sentence: empty document, a paragraph
    /// break, or terminal punctuation as the last non-space scalar.
    fn at_sentence_start(&self) -> bool {
        match self.text.trim_end_matches([' ', '\t']).chars().last() {
            None => true,
            Some('\n') => true,
            Some('.') | Some('!') | Some('?') => true,
            Some(_) => false,
        }
    }

    /// Restore from a persisted exact text and revision, without inventing a
    /// journal. Mode and literal mode are restored with their stored values.
    pub fn restore(text: String, revision: u64) -> Self {
        Self::restore_with_mode(text, revision, EntryMode::Exact, false)
    }

    pub fn restore_with_mode(
        text: String,
        revision: u64,
        mode: EntryMode,
        literal_mode: bool,
    ) -> Self {
        Document {
            text,
            revision,
            mode,
            literal_mode,
            ..Self::new()
        }
    }

    /// Last committed token length (for UI preview of undo).
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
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
mod property_tests;
#[cfg(test)]
mod tests;

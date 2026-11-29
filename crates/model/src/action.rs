//! Semantic text actions. Musical execution supplies the action; the text
//! journal applies it. The two logs are deliberately separate: undo never
//! rewinds notes already performed.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Exact versus documented formatting mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EntryMode {
    /// Every inserted byte is exactly what the writer played. No normalization,
    /// no `ё -> е`, no automatic spaces, casing, or punctuation.
    #[default]
    Exact,
    /// Only documented, reversible rules (currently: finite CapNext and
    /// explicit paragraph newline). Each effect stays visible in the journal.
    Formatted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TimingMode {
    /// Fixed grid; missing/extra onset is a rejected cell.
    #[default]
    Strict,
    /// Free pause at safe boundaries; within a cell the grid is still local and
    /// windows must remain disjoint.
    Elastic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NewlineKind {
    #[default]
    Lf,
    CrLf,
}

impl NewlineKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NewlineKind::Lf => "\n",
            NewlineKind::CrLf => "\r\n",
        }
    }
}

/// What kind of semantic entry produced an action. Informational for the UI
/// and provenance; never used to rewrite the literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    Word,
    Morph,
    Phrase,
    Punct,
    Literal,
    Control,
    Space,
}

/// One atomic semantic operation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    /// Insert an exact string. The string is stored, not recomputed from a
    /// later dictionary version.
    InsertLiteral {
        text: String,
        #[serde(default)]
        kind: Option<TokenKind>,
        #[serde(default)]
        outline_id: Option<String>,
    },
    /// Record a caret-free document revision whose text is exactly `text`.
    /// Used by replay/fixtures to rehydrate a known document.
    SetDocument { text: String },
    /// Remove the last committed semantic insertion transaction.
    UndoToken,
    /// Remove the last grapheme cluster (UAX #29), never a partial UTF-8 byte.
    DeleteGrapheme,
    /// Explicitly finish the phrase/session. Musical phase remains progressed.
    Finish,
    /// Uppercase exactly the next inserted Latin/Cyrillic scalar, then clear.
    CapNext,
    /// Switch exact/formatting mode. Visible and journaled. UI/protocol
    /// extension; not part of the reference hex stream.
    SetMode { mode: EntryMode },
    /// Toggle literal-only entry (protocol F6). The universal F1 escape remains
    /// available in both modes.
    ToggleLiteralMode,
    /// Abort the pending outline. Never rewinds performed notes.
    CancelPrefix,
    /// Insert the explicit newline bytes and finish the paragraph.
    FinishParagraph { newline: NewlineKind },
}

impl Action {
    pub fn insert_literal(text: impl Into<String>, kind: TokenKind) -> Self {
        Action::InsertLiteral {
            text: text.into(),
            kind: Some(kind),
            outline_id: None,
        }
    }

    /// Text this action appends, if any.
    pub fn appended_text(&self) -> Option<&str> {
        match self {
            Action::InsertLiteral { text, .. } => Some(text),
            Action::FinishParagraph { newline } => Some(newline.as_str()),
            _ => None,
        }
    }

    pub fn is_text_insert(&self) -> bool {
        self.appended_text().is_some()
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            Action::InsertLiteral { .. } => "insert_literal",
            Action::SetDocument { .. } => "set_document",
            Action::UndoToken => "undo_token",
            Action::DeleteGrapheme => "delete_grapheme",
            Action::Finish => "finish",
            Action::CapNext => "cap_next",
            Action::SetMode { .. } => "set_mode",
            Action::ToggleLiteralMode => "toggle_literal_mode",
            Action::CancelPrefix => "cancel_prefix",
            Action::FinishParagraph { .. } => "finish_paragraph",
        }
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::InsertLiteral { text, .. } => write!(f, "InsertLiteral({text:?})"),
            Action::SetDocument { .. } => write!(f, "SetDocument"),
            Action::UndoToken => f.write_str("UndoToken"),
            Action::DeleteGrapheme => f.write_str("DeleteGrapheme"),
            Action::Finish => f.write_str("Finish"),
            Action::CapNext => f.write_str("CapNext"),
            Action::SetMode { mode } => write!(f, "SetMode({mode:?})"),
            Action::ToggleLiteralMode => f.write_str("ToggleLiteralMode"),
            Action::CancelPrefix => f.write_str("CancelPrefix"),
            Action::FinishParagraph { newline } => write!(f, "FinishParagraph({newline:?})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraph_text_is_explicit() {
        let a = Action::FinishParagraph {
            newline: NewlineKind::CrLf,
        };
        assert_eq!(a.appended_text(), Some("\r\n"));
        assert!(a.is_text_insert());
    }

    #[test]
    fn control_has_no_text() {
        assert_eq!(Action::UndoToken.appended_text(), None);
    }
}

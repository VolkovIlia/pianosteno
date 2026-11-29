//! Text helpers for simple buffers and test assertions.

use crate::EngineEffect;
use pianosteno_model::Action;

/// Render effects to text for tests and the local editor. Control actions that
/// need a document (undo/delete) are ignored unless `apply_controls` is true;
/// this helper is not a substitute for the editor journal.
pub fn effects_to_text(effects: &[EngineEffect]) -> String {
    let mut out = String::new();
    for e in effects {
        if let EngineEffect::Text { action, .. } = e {
            if let Some(t) = action.appended_text() {
                out.push_str(t);
            }
        }
    }
    out
}

/// Apply a single text action to a simple buffer. Used by the CLI replay path
/// and tests; the desktop uses `editor::Document` for grapheme-safe undo.
pub fn apply_simple(buf: &mut String, action: &Action) {
    match action {
        Action::InsertLiteral { text, .. } => buf.push_str(text),
        Action::FinishParagraph { newline } => buf.push_str(newline.as_str()),
        Action::DeleteGrapheme => {
            if let Some((i, _)) = buf.char_indices().last() {
                buf.truncate(i);
            }
        }
        Action::UndoToken => {
            // Best effort without a journal: remove the last non-empty line
            // segment is not semantically safe, so do nothing here.
        }
        Action::Finish | Action::CapNext | Action::SetMode { .. } | Action::ToggleLiteralMode => {}
        Action::CancelPrefix => {}
        Action::SetDocument { text } => *buf = text.clone(),
    }
}

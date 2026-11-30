//! Property tests: the journal and undo contract under generated sequences.
//!
//! The reference model stores the full preceding text for each text-changing
//! action. That is deliberately different from the implementation (which stores
//! a position and the changed slice), so a positional mistake cannot cancel out.

use crate::Document;
use pianosteno_model::{Action, EntryMode, NewlineKind, TokenKind};
use proptest::prelude::*;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone)]
enum Step {
    Insert(String),
    Delete,
    Undo,
    CapNext,
    Paragraph(bool),
    Mode(bool),
    ToggleLiteral,
}

fn step_strategy() -> impl Strategy<Value = Step> {
    let chars: Vec<char> = "abcПриветßé\u{301}😀\u{200d}👩 .!?".chars().collect();
    let insert = proptest::collection::vec(proptest::sample::select(chars), 1..4)
        .prop_map(|cs| Step::Insert(cs.into_iter().collect()));
    prop_oneof![
        insert,
        Just(Step::Delete),
        Just(Step::Undo),
        Just(Step::CapNext),
        Just(Step::Paragraph(false)),
        Just(Step::Paragraph(true)),
        Just(Step::Mode(false)),
        Just(Step::Mode(true)),
        Just(Step::ToggleLiteral),
    ]
}

fn to_action(step: &Step) -> Action {
    match step {
        Step::Insert(text) => Action::insert_literal(text.clone(), TokenKind::Word),
        Step::Delete => Action::DeleteGrapheme,
        Step::Undo => Action::UndoToken,
        Step::CapNext => Action::CapNext,
        Step::Paragraph(crlf) => Action::FinishParagraph {
            newline: if *crlf {
                NewlineKind::CrLf
            } else {
                NewlineKind::Lf
            },
        },
        Step::Mode(exact) => Action::SetMode {
            mode: if *exact {
                EntryMode::Exact
            } else {
                EntryMode::Formatted
            },
        },
        Step::ToggleLiteral => Action::ToggleLiteralMode,
    }
}

#[derive(Default)]
struct Model {
    text: String,
    undo: Vec<String>,
    mode: EntryMode,
    literal: bool,
    cap: bool,
}

impl Model {
    fn upper_first(s: &str) -> String {
        let mut chars = s.chars();
        match chars.next() {
            Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    }

    fn sentence_start(&self) -> bool {
        match self.text.trim_end_matches([' ', '\t']).chars().last() {
            None | Some('\n') | Some('.') | Some('!') | Some('?') => true,
            Some(_) => false,
        }
    }

    /// Returns whether the action is expected to succeed. Mutates only on success.
    fn apply(&mut self, step: &Step) -> bool {
        match step {
            Step::Insert(s) => {
                if self.literal {
                    return false;
                }
                let previous = self.text.clone();
                let mut insert = s.clone();
                if self.cap {
                    insert = Self::upper_first(&insert);
                    self.cap = false;
                } else if self.mode == EntryMode::Formatted && self.sentence_start() {
                    insert = Self::upper_first(&insert);
                }
                self.text.push_str(&insert);
                self.undo.push(previous);
                true
            }
            Step::Delete => {
                if self.text.is_empty() {
                    return false;
                }
                let previous = self.text.clone();
                let start = self
                    .text
                    .grapheme_indices(true)
                    .next_back()
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                self.text.truncate(start);
                self.undo.push(previous);
                true
            }
            Step::Undo => match self.undo.pop() {
                Some(previous) => {
                    self.text = previous;
                    true
                }
                None => false,
            },
            Step::CapNext => {
                self.cap = true;
                true
            }
            Step::Paragraph(crlf) => {
                let previous = self.text.clone();
                self.text.push_str(if *crlf { "\r\n" } else { "\n" });
                self.undo.push(previous);
                true
            }
            Step::Mode(exact) => {
                self.mode = if *exact {
                    EntryMode::Exact
                } else {
                    EntryMode::Formatted
                };
                true
            }
            Step::ToggleLiteral => {
                self.literal = !self.literal;
                true
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]
    #[test]
    fn journal_matches_the_reference_model(steps in proptest::collection::vec(step_strategy(), 1..24)) {
        let mut doc = Document::new();
        let mut model = Model::default();
        for (i, step) in steps.iter().enumerate() {
            let expected_ok = model.apply(step);
            let before_text = doc.text().to_string();
            let before_revision = doc.revision();
            let before_head = doc.journal_head().to_string();

            let result = doc.apply(to_action(step));

            prop_assert_eq!(result.is_ok(), expected_ok, "step {} {:?}", i, step);
            prop_assert_eq!(doc.text(), model.text.as_str(), "text after step {} {:?}", i, step);
            if expected_ok {
                prop_assert_eq!(doc.revision(), before_revision + 1, "step {}", i);
                prop_assert_ne!(doc.journal_head(), before_head.as_str(), "step {}", i);
            } else {
                prop_assert_eq!(doc.text(), before_text.as_str(), "failed step {} mutated text", i);
                prop_assert_eq!(doc.revision(), before_revision, "failed step {} bumped revision", i);
                prop_assert_eq!(doc.journal_head(), before_head.as_str(), "failed step {} changed the chain", i);
            }
        }
    }
}

#[test]
fn issue_example_delete_then_undo_restores_the_word() {
    let mut doc = Document::new();
    doc.apply(Action::insert_literal("Привет", TokenKind::Word))
        .unwrap();
    doc.apply(Action::DeleteGrapheme).unwrap();
    assert_eq!(doc.text(), "Приве");
    doc.apply(Action::UndoToken).unwrap();
    assert_eq!(doc.text(), "Привет");
}

#[test]
fn combining_mark_cluster_survives_delete_and_undo() {
    let mut doc = Document::new();
    doc.apply(Action::insert_literal("a\u{301}", TokenKind::Literal))
        .unwrap();
    doc.apply(Action::DeleteGrapheme).unwrap();
    assert_eq!(doc.text(), "");
    doc.apply(Action::UndoToken).unwrap();
    assert_eq!(doc.text(), "a\u{301}");
}

#[test]
fn zwj_family_emoji_survives_delete_and_undo() {
    let family = "👨\u{200d}👩\u{200d}👧\u{200d}👦";
    let mut doc = Document::new();
    doc.apply(Action::insert_literal(family, TokenKind::Literal))
        .unwrap();
    doc.apply(Action::DeleteGrapheme).unwrap();
    assert_eq!(doc.text(), "");
    doc.apply(Action::UndoToken).unwrap();
    assert_eq!(doc.text(), family);
}

#[test]
fn crlf_paragraph_delete_and_undo() {
    let mut doc = Document::new();
    doc.apply(Action::insert_literal("итог", TokenKind::Word))
        .unwrap();
    doc.apply(Action::FinishParagraph {
        newline: NewlineKind::CrLf,
    })
    .unwrap();
    assert_eq!(doc.text(), "итог\r\n");
    doc.apply(Action::DeleteGrapheme).unwrap();
    // CRLF is one grapheme cluster: deletion never leaves a lone CR behind.
    assert_eq!(doc.text(), "итог");
    doc.apply(Action::UndoToken).unwrap();
    assert_eq!(doc.text(), "итог\r\n");
}

#[test]
fn external_edit_makes_the_old_undo_fail_atomically() {
    let mut doc = Document::new();
    doc.apply(Action::insert_literal("Привет", TokenKind::Word))
        .unwrap();
    doc.apply(Action::SetDocument {
        text: "внешний текст".into(),
    })
    .unwrap();
    let before = doc.text().to_string();
    let err = doc.apply(Action::UndoToken).unwrap_err();
    assert!(
        matches!(err, pianosteno_model::Error::Validation(_)),
        "{err}"
    );
    assert_eq!(doc.text(), before);
}

#[test]
fn formatted_capitalizes_after_a_paragraph_only() {
    let mut doc = Document::new();
    doc.apply(Action::SetMode {
        mode: EntryMode::Formatted,
    })
    .unwrap();
    doc.apply(Action::insert_literal("слово", TokenKind::Word))
        .unwrap();
    assert_eq!(doc.text(), "Слово", "start of document is a sentence start");
    doc.apply(Action::insert_literal(" два", TokenKind::Word))
        .unwrap();
    assert_eq!(doc.text(), "Слово два", "mid-sentence stays lowercase");
    doc.apply(Action::FinishParagraph {
        newline: NewlineKind::Lf,
    })
    .unwrap();
    doc.apply(Action::insert_literal("три", TokenKind::Word))
        .unwrap();
    assert_eq!(doc.text(), "Слово два\nТри");

    let mut exact = Document::new();
    exact
        .apply(Action::insert_literal("слово", TokenKind::Word))
        .unwrap();
    assert_eq!(exact.text(), "слово", "Exact never capitalizes");
}

#[test]
fn literal_mode_rejects_word_insertions() {
    let mut doc = Document::new();
    doc.apply(Action::ToggleLiteralMode).unwrap();
    let err = doc
        .apply(Action::insert_literal("слово", TokenKind::Word))
        .unwrap_err();
    assert!(
        matches!(err, pianosteno_model::Error::Validation(_)),
        "{err}"
    );
    doc.apply(Action::insert_literal("x", TokenKind::Literal))
        .unwrap();
    assert_eq!(doc.text(), "x");
}

#[test]
fn capital_sharp_s_uppercases_to_two_scalars() {
    let mut doc = Document::new();
    doc.apply(Action::CapNext).unwrap();
    doc.apply(Action::insert_literal("ßeta", TokenKind::Word))
        .unwrap();
    assert_eq!(doc.text(), "SSeta");
}

#[test]
fn journal_chain_links_each_entry() {
    let mut doc = Document::new();
    for action in [
        Action::insert_literal("a", TokenKind::Literal),
        Action::DeleteGrapheme,
        Action::UndoToken,
    ] {
        doc.apply(action).unwrap();
    }
    let genesis = crate::genesis_head();
    assert_eq!(doc.journal()[0].before_hash, genesis);
    for pair in doc.journal().windows(2) {
        assert_eq!(pair[0].after_hash, pair[1].before_hash);
    }
    assert_eq!(doc.journal().last().unwrap().after_hash, doc.journal_head());
}

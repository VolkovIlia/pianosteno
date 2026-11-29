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

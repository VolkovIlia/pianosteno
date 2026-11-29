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

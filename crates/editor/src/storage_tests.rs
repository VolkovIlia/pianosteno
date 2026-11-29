use super::*;
use pianosteno_model::{Action, TokenKind};

#[test]
fn migrations_are_idempotent() {
    let s = Storage::open_memory().unwrap();
    assert_eq!(s.schema_version().unwrap(), SCHEMA_VERSION);
}

#[test]
fn append_is_revision_checked_and_loads_exact_text() {
    let mut s = Storage::open_memory().unwrap();
    s.create_document("d1", "test", "2026-01-01T00:00:00Z")
        .unwrap();
    let (mut doc, _) = s.load_document("d1").unwrap().unwrap();
    doc.apply(Action::insert_literal("ё", TokenKind::Word))
        .unwrap();
    let e = doc.journal().last().unwrap().clone();
    s.append_operation("d1", 0, &e, doc.text(), "2026-01-01T00:00:01Z")
        .unwrap();
    let (loaded, _) = s.load_document("d1").unwrap().unwrap();
    assert_eq!(loaded.text(), "ё");
    assert_eq!(s.operations("d1").unwrap().len(), 1);
    let err = s.append_operation("d1", 0, &e, doc.text(), "2026-01-01T00:00:02Z");
    assert!(err.is_err());
}

#[test]
fn journal_rehydrates_text_exactly() {
    let mut s = Storage::open_memory().unwrap();
    s.create_document("d", "test", "t0").unwrap();
    let mut doc = Document::new();
    for action in [
        Action::insert_literal("я", TokenKind::Word),
        Action::insert_literal(" ", TokenKind::Space),
        Action::insert_literal("не", TokenKind::Word),
        Action::CapNext,
        Action::insert_literal("знаю.", TokenKind::Word),
        Action::DeleteGrapheme,
    ] {
        let rev = doc.revision();
        doc.apply(action).unwrap();
        let e = doc.journal().last().unwrap().clone();
        s.append_operation("d", rev, &e, doc.text(), "t").unwrap();
    }
    let (loaded, _) = s.load_document("d").unwrap().unwrap();
    assert_eq!(loaded.text(), doc.text());
    let mut replayed = Document::new();
    for (_, action_json, _, _) in s.operations("d").unwrap() {
        let action: Action = serde_json::from_str(&action_json).unwrap();
        replayed.apply(action).unwrap();
    }
    assert_eq!(replayed.text(), doc.text());
}

#[test]
fn delete_cascades_operations() {
    let mut s = Storage::open_memory().unwrap();
    s.create_document("d1", "test", "t").unwrap();
    let mut doc = Document::new();
    doc.apply(Action::insert_literal("a", TokenKind::Literal))
        .unwrap();
    let e = doc.journal().last().unwrap().clone();
    s.append_operation("d1", 0, &e, doc.text(), "t2").unwrap();
    s.delete_document("d1").unwrap();
    assert!(s.operations("d1").unwrap().is_empty());
    assert!(s.list_documents().unwrap().is_empty());
}

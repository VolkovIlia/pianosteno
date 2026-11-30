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
    s.append_operation("d1", 0, &e, DocumentState::of(&doc), "2026-01-01T00:00:01Z")
        .unwrap();
    let (loaded, _) = s.load_document("d1").unwrap().unwrap();
    assert_eq!(loaded.text(), "ё");
    assert_eq!(s.operations("d1").unwrap().len(), 1);
    let err = s.append_operation("d1", 0, &e, DocumentState::of(&doc), "2026-01-01T00:00:02Z");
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
        s.append_operation("d", rev, &e, DocumentState::of(&doc), "t")
            .unwrap();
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
    s.append_operation("d1", 0, &e, DocumentState::of(&doc), "t2")
        .unwrap();
    s.delete_document("d1").unwrap();
    assert!(s.operations("d1").unwrap().is_empty());
    assert!(s.list_documents().unwrap().is_empty());
}

#[test]
fn mode_and_literal_mode_roundtrip() {
    let mut s = Storage::open_memory().unwrap();
    s.create_document("d", "t", "t0").unwrap();
    let mut doc = Document::new();
    doc.apply(Action::SetMode {
        mode: pianosteno_model::EntryMode::Formatted,
    })
    .unwrap();
    doc.apply(Action::ToggleLiteralMode).unwrap();
    let e = doc.journal().last().unwrap().clone();
    // The stored document is still at revision 0; one row commits revision 2.
    s.append_operation("d", 0, &e, DocumentState::of(&doc), "t1")
        .unwrap();
    let (loaded, _) = s.load_document("d").unwrap().unwrap();
    assert_eq!(loaded.mode(), pianosteno_model::EntryMode::Formatted);
    assert!(loaded.literal_mode());
}

#[test]
fn journal_chain_verifies_and_detects_tampering() {
    let mut s = Storage::open_memory().unwrap();
    s.create_document("d", "t", "t0").unwrap();
    let mut doc = Document::new();
    for action in [
        Action::insert_literal("Привет", TokenKind::Word),
        Action::insert_literal(" ", TokenKind::Space),
        Action::insert_literal("мир", TokenKind::Word),
        Action::DeleteGrapheme,
        Action::UndoToken,
    ] {
        let rev = doc.revision();
        doc.apply(action).unwrap();
        let e = doc.journal().last().unwrap().clone();
        s.append_operation("d", rev, &e, DocumentState::of(&doc), "t")
            .unwrap();
    }
    s.verify_journal("d").expect("honest journal verifies");

    // Tamper with a stored hash: the checker must reject it.
    s.conn
        .execute(
            "UPDATE operations SET after_hash='forged' WHERE document_id='d' AND revision=2",
            [],
        )
        .unwrap();
    let err = s.verify_journal("d").unwrap_err();
    assert!(matches!(err, pianosteno_model::Error::Storage(_)), "{err}");
}

#[test]
fn migration_from_schema_three_keeps_text_and_adds_columns() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v3.sqlite");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE documents (id TEXT PRIMARY KEY, title TEXT NOT NULL, created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL, revision INTEGER NOT NULL, text TEXT NOT NULL);
             INSERT INTO documents VALUES('d','t','t0','t0',7,'сохранённый текст');
             PRAGMA user_version = 3;",
        )
        .unwrap();
    }
    let s = Storage::open(&path).unwrap();
    assert_eq!(s.schema_version().unwrap(), SCHEMA_VERSION);
    let (doc, title) = s.load_document("d").unwrap().unwrap();
    assert_eq!(doc.text(), "сохранённый текст");
    assert_eq!(doc.revision(), 7);
    assert_eq!(title, "t");
    assert_eq!(doc.mode(), pianosteno_model::EntryMode::Exact);
    assert!(!doc.literal_mode());
}

#[test]
fn disk_full_leaves_the_stored_revision_unchanged() {
    let mut s = Storage::open_memory().unwrap();
    s.create_document("d", "t", "t0").unwrap();
    let mut doc = Document::new();
    doc.apply(Action::insert_literal("a", TokenKind::Literal))
        .unwrap();
    let e = doc.journal().last().unwrap().clone();
    s.append_operation("d", 0, &e, DocumentState::of(&doc), "t1")
        .unwrap();

    s.conn.pragma_update(None, "max_page_count", 2).unwrap();
    doc.apply(Action::insert_literal(
        "x".repeat(200_000),
        TokenKind::Literal,
    ))
    .unwrap();
    let e = doc.journal().last().unwrap().clone();
    let err = s.append_operation("d", 1, &e, DocumentState::of(&doc), "t2");
    assert!(err.is_err(), "a full database must fail loudly");

    let (loaded, _) = s.load_document("d").unwrap().unwrap();
    assert_eq!(loaded.revision(), 1, "the stored revision must not advance");
    assert_eq!(loaded.text(), "a");
}

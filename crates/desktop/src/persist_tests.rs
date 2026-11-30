//! Unit tests kept out of the production files (size budget).

use super::*;
use pianosteno_model::{Action, EntryMode, TokenKind};
use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;

fn resolve(pairs: &[(&str, &str)]) -> Result<PathBuf, String> {
    let map: HashMap<String, OsString> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), OsString::from(*v)))
        .collect();
    resolve_data_dir(|key| map.get(key).cloned())
}

#[test]
fn data_dir_prefers_explicit_then_xdg_then_home() {
    assert_eq!(
        resolve(&[("PIANOSTENO_DATA_DIR", "/a")]).unwrap(),
        PathBuf::from("/a")
    );
    assert_eq!(
        resolve(&[("XDG_DATA_HOME", "/x"), ("HOME", "/h")]).unwrap(),
        PathBuf::from("/x/pianosteno")
    );
    assert_eq!(
        resolve(&[("HOME", "/h")]).unwrap(),
        PathBuf::from("/h/.local/share/pianosteno")
    );
    let err = resolve(&[]).unwrap_err();
    assert!(err.contains("no data directory"), "{err}");
}

#[test]
fn data_dir_is_absolute_and_cwd_independent() {
    let dir = resolve(&[("HOME", "/home/someone")]).unwrap();
    assert!(dir.is_absolute());
    assert!(!dir.to_string_lossy().contains("target"));
}

fn sample_actions() -> Vec<Action> {
    vec![
        Action::insert_literal("Привет", TokenKind::Word),
        Action::insert_literal(" ", TokenKind::Space),
        Action::insert_literal("мир", TokenKind::Word),
        Action::DeleteGrapheme,
        Action::UndoToken,
        Action::SetMode {
            mode: EntryMode::Formatted,
        },
        Action::ToggleLiteralMode,
        Action::insert_literal("xъ", TokenKind::Literal),
        Action::ToggleLiteralMode,
        Action::FinishParagraph {
            newline: pianosteno_model::NewlineKind::Lf,
        },
        Action::insert_literal("итог", TokenKind::Word),
    ]
}

/// Apply every action five times, queueing and flushing each journal entry.
fn replay_actions(doc: &mut Document, queue: &mut WriteQueue, storage: &mut Option<Storage>) {
    for _ in 0..5 {
        for action in sample_actions() {
            doc.apply(action).unwrap();
            queue.push(doc.journal().last().unwrap().clone());
            assert!(queue.flush(storage.as_mut(), doc), "{:?}", queue.error);
        }
    }
}

#[test]
fn every_action_survives_close_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let mut init = init_storage_in(dir.path().to_path_buf());
    assert!(init.error.is_none(), "{:?}", init.error);
    let mut doc = std::mem::take(&mut init.doc);
    let mut storage = init.storage.take();
    let mut queue = WriteQueue::default();

    replay_actions(&mut doc, &mut queue, &mut storage);
    let expected_text = doc.text().to_string();
    let expected_revision = doc.revision();
    let expected_mode = doc.mode();
    let expected_literal = doc.literal_mode();
    drop(storage);

    let reopened = init_storage_in(dir.path().to_path_buf());
    assert!(reopened.error.is_none(), "{:?}", reopened.error);
    assert_eq!(reopened.doc.text(), expected_text);
    assert_eq!(reopened.doc.revision(), expected_revision);
    assert_eq!(reopened.doc.mode(), expected_mode);
    assert_eq!(reopened.doc.literal_mode(), expected_literal);
    assert!(reopened.queue.pending.is_empty());
    reopened
        .storage
        .as_ref()
        .unwrap()
        .verify_journal(DOCUMENT_ID)
        .expect("journal verifies after reopen");
}

#[test]
fn db_error_is_visible_and_retried() {
    let dir = tempfile::tempdir().unwrap();
    let init = init_storage_in(dir.path().to_path_buf());
    let mut storage = init.storage;
    let mut queue = WriteQueue::default();
    let mut doc = Document::new();
    doc.apply(Action::insert_literal("a", TokenKind::Literal))
        .unwrap();
    queue.push(doc.journal().last().unwrap().clone());
    assert!(queue.flush(storage.as_mut(), &doc));

    // Force a write failure, then prove the queue survives and retries.
    let mut storage = storage.take().unwrap();
    storage.set_page_limit_for_test(2);
    doc.apply(Action::insert_literal(
        "x".repeat(200_000),
        TokenKind::Literal,
    ))
    .unwrap();
    queue.push(doc.journal().last().unwrap().clone());
    assert!(!queue.flush(Some(&mut storage), &doc));
    assert!(queue.error.is_some(), "the failure must be visible");
    assert_eq!(queue.pending.len(), 1, "the revision stays queued");
    assert_eq!(queue.persisted_revision, 1);

    storage.set_page_limit_for_test(100_000);
    assert!(queue.flush(Some(&mut storage), &doc));
    assert!(queue.error.is_none());
    assert_eq!(queue.persisted_revision, 2);
    assert!(queue.pending.is_empty());
}

#[test]
fn replay_header_identity_comes_from_the_session_meta() {
    use pianosteno_carrier::CarrierKind;
    use pianosteno_midi_io::SourceKind;
    use pianosteno_model::{SourceCaps, SourceIdRef};
    let meta = SessionMeta::new(
        SourceIdRef(7),
        SourceKind::Hardware,
        SourceCaps::hardware(),
        pianosteno_model::TimingMode::Strict,
        96,
        pianosteno_model::Micros(1234),
        9,
    );
    let header = header_from_meta(&meta, CarrierKind::R3, "aa".into(), "bb".into());
    assert_eq!(header.source_kind, SourceKind::Hardware);
    assert!(!header.synthetic);
    assert_eq!(header.timing, pianosteno_model::TimingMode::Strict);
    assert_eq!(header.bpm_milli, 96_000);
    assert_eq!(header.origin_us, 1234);
    assert_eq!(header.generation, 9);
    assert_eq!(header.source, "source-7");

    let qwerty = SessionMeta::new(
        SourceIdRef(pianosteno_midi_io::SOURCE_QWERTY),
        SourceKind::Qwerty,
        SourceCaps::qwerty(),
        pianosteno_model::TimingMode::Elastic,
        72,
        pianosteno_model::Micros(1),
        0,
    );
    let header = header_from_meta(&qwerty, CarrierKind::R3, String::new(), String::new());
    assert!(header.synthetic);
    assert_eq!(header.timing, pianosteno_model::TimingMode::Elastic);
}

#[test]
fn read_only_dir_blocks_persistence_visibly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_path_buf();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o555)).unwrap();
    let init = init_storage_in(path.join("data"));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(init.storage.is_none(), "no storage may be opened");
    let error = init.error.expect("the failure must be visible");
    assert!(error.starts_with("storage error"), "{error}");
    assert!(init.doc.text().is_empty(), "the document stays editable");
}

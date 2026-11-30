//! Local document recovery and session export.
//!
//! The data directory is explicit (env → XDG → HOME) so the working directory
//! never decides where a user's text lives. Every revision goes through one
//! ordered queue: a failed write stays visible and is retried, never dropped.

use crate::PianoStenoApp;
use crate::SessionRecord;
use pianosteno_editor::storage::Storage;
use pianosteno_editor::{Document, JournalEntry};
use pianosteno_learning::LearningState;
use pianosteno_midi_io::replay::{
    encode_message_bytes, ReplayEndLine, ReplayHeader, ReplayLine, ReplayMidiLine,
    REPLAY_SCHEMA_VERSION,
};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DB_NAME: &str = "pianosteno.sqlite";
/// Backlog limit: beyond this the UI refuses new input rather than losing it.
pub const MAX_PENDING: usize = 4096;
const DOCUMENT_ID: &str = "desktop";

fn now_label() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".into())
}

/// PIANOSTENO_DATA_DIR, else XDG_DATA_HOME/pianosteno, else
/// HOME/.local/share/pianosteno. Never relative to the process cwd.
pub fn resolve_data_dir(get: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf, String> {
    if let Some(dir) = get("PIANOSTENO_DATA_DIR").filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    if let Some(dir) = get("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(dir).join("pianosteno"));
    }
    let home = get("HOME").filter(|h| !h.is_empty()).ok_or_else(|| {
        "no data directory: set PIANOSTENO_DATA_DIR, XDG_DATA_HOME or HOME".to_string()
    })?;
    Ok(PathBuf::from(home).join(".local/share/pianosteno"))
}

/// Ordered revision queue plus the last revision the database confirmed.
#[derive(Debug, Default)]
pub struct WriteQueue {
    pub pending: VecDeque<JournalEntry>,
    pub persisted_revision: u64,
    pub error: Option<String>,
}

impl WriteQueue {
    pub fn push(&mut self, entry: JournalEntry) {
        self.pending.push_back(entry);
    }

    pub fn is_full(&self) -> bool {
        self.pending.len() >= MAX_PENDING
    }

    /// Commit as many queued revisions as the storage accepts. Returns true when
    /// the queue is empty afterwards.
    pub fn flush(&mut self, mut storage: Option<&mut Storage>, doc: &Document) -> bool {
        while let Some(entry) = self.pending.front().cloned() {
            let Some(storage) = storage.as_deref_mut() else {
                return false;
            };
            if entry.revision != self.persisted_revision + 1 {
                self.error = Some(format!(
                    "journal out of order: revision {} after {}",
                    entry.revision, self.persisted_revision
                ));
                return false;
            }
            match storage.append_operation(
                DOCUMENT_ID,
                self.persisted_revision,
                &entry,
                pianosteno_editor::storage::DocumentState::of(doc),
                &now_label(),
            ) {
                Ok(revision) => {
                    self.persisted_revision = revision;
                    self.pending.pop_front();
                    self.error = None;
                }
                Err(e) => {
                    self.error = Some(format!("save: {e}"));
                    return false;
                }
            }
        }
        true
    }
}

pub struct RuntimeStorage {
    pub storage: Option<Storage>,
    pub doc: Document,
    pub learning: LearningState,
    pub data_dir: PathBuf,
    pub queue: WriteQueue,
    pub error: Option<String>,
}

pub fn init_storage() -> RuntimeStorage {
    match resolve_data_dir(|k| std::env::var_os(k)) {
        Ok(dir) => init_storage_in(dir),
        Err(e) => failed(PathBuf::from("."), e),
    }
}

pub fn init_storage_in(data_dir: PathBuf) -> RuntimeStorage {
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        let message = format!("storage error: create {}: {e}", data_dir.display());
        return failed(data_dir, message);
    }
    let storage = match Storage::open(&data_dir.join(DB_NAME)) {
        Ok(s) => s,
        Err(e) => return failed(data_dir, format!("storage error: {e}")),
    };
    let loaded = match storage.load_document(DOCUMENT_ID) {
        Ok(Some((doc, _))) => match storage.verify_journal(DOCUMENT_ID) {
            Ok(()) => Some(doc),
            Err(e) => return failed(data_dir, format!("storage error: journal: {e}")),
        },
        Ok(None) => {
            if let Err(e) = storage.create_document(DOCUMENT_ID, "Desktop", &now_label()) {
                return failed(data_dir, format!("storage error: {e}"));
            }
            None
        }
        Err(e) => return failed(data_dir, format!("storage error: {e}")),
    };
    let doc = loaded.unwrap_or_default();
    let learning = storage
        .load_learning_json("R3")
        .ok()
        .flatten()
        .and_then(|j| LearningState::from_json(&j).ok())
        .unwrap_or_else(|| LearningState::new("R3-C-major-v1"));
    let queue = WriteQueue {
        pending: VecDeque::new(),
        persisted_revision: doc.revision(),
        error: None,
    };
    RuntimeStorage {
        storage: Some(storage),
        doc,
        learning,
        data_dir,
        queue,
        error: None,
    }
}

fn failed(data_dir: PathBuf, error: String) -> RuntimeStorage {
    RuntimeStorage {
        storage: None,
        doc: Document::new(),
        learning: LearningState::new("R3-C-major-v1"),
        data_dir,
        queue: WriteQueue::default(),
        error: Some(error),
    }
}

impl PianoStenoApp {
    /// The only way a semantic action reaches the document.
    pub(crate) fn apply_doc(&mut self, action: pianosteno_model::Action) -> Result<(), String> {
        if self.write_queue.is_full() {
            return Err("storage backlog full; input is blocked until writes recover".into());
        }
        self.doc.apply(action).map_err(|e| e.to_string())?;
        if let Some(entry) = self.doc.journal().last().cloned() {
            self.write_queue.push(entry);
        }
        self.flush_pending();
        Ok(())
    }

    pub(crate) fn flush_pending(&mut self) {
        self.write_queue.flush(self.storage.as_mut(), &self.doc);
    }

    fn export_dir(&self) -> PathBuf {
        let dir = self.data_dir.join("exports");
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    pub(crate) fn save_text(&mut self) {
        let p = self.export_dir().join("desktop-session.txt");
        match std::fs::write(&p, self.doc.text().as_bytes()) {
            Ok(()) => self.status = format!("wrote {}", p.display()),
            Err(e) => self.status = format!("save text: {e}"),
        }
    }

    pub(crate) fn export_replay(&mut self) {
        if self.records.is_empty() {
            self.status = "no MIDI events to export".into();
            return;
        }
        let lines = self.replay_lines();
        let text = match jsonl(&lines) {
            Ok(t) => t,
            Err(e) => {
                self.status = format!("replay JSON: {e}");
                return;
            }
        };
        let p = self.export_dir().join("desktop-session.replay.jsonl");
        match std::fs::write(&p, text) {
            Ok(()) => self.status = format!("wrote {}", p.display()),
            Err(e) => self.status = format!("replay: {e}"),
        }
    }

    fn replay_header(&self) -> ReplayHeader {
        let caps = self.snapshot.caps;
        ReplayHeader {
            schema_version: REPLAY_SCHEMA_VERSION,
            session: "desktop".into(),
            profile_id: self.profile.profile_id().into(),
            codebook_sha256: self
                .carrier
                .content_hash()
                .map(|h| h.to_hex())
                .unwrap_or_default(),
            lexicon_sha256: self
                .lexicon
                .content_hash()
                .map(|h| h.to_hex())
                .unwrap_or_default(),
            source: source_name(self.runtime.source()),
            source_kind: pianosteno_midi_io::SourceKind::Qwerty,
            synthetic: caps.synthetic,
            caps: Some(caps),
            start_state: 0,
            bpm_milli: self.bpm as u32 * 1000,
            origin_us: self.session_start.0,
            clock: "host-monotonic".into(),
            timing: pianosteno_model::TimingMode::Elastic,
            decode_mode: pianosteno_stenocode::DecodeMode::V1,
            performance: pianosteno_midi_io::replay::Performance::Actual,
            generation: self.generation,
        }
    }

    fn replay_lines(&self) -> Vec<ReplayLine> {
        lines_for(&self.replay_header(), &self.records)
    }
}

pub(crate) fn source_name(source: pianosteno_model::SourceIdRef) -> String {
    format!("source-{}", source.0)
}

/// Serialize a recorded session. Pure, so export determinism is testable.
pub(crate) fn lines_for(header: &ReplayHeader, records: &[SessionRecord]) -> Vec<ReplayLine> {
    let mut lines = vec![ReplayLine::Header(header.clone())];
    let mut last_t = header.origin_us;
    for record in records {
        match record {
            SessionRecord::Midi(e) => {
                let Ok(bytes) = encode_message_bytes(&e.message) else {
                    continue;
                };
                lines.push(ReplayLine::Midi(ReplayMidiLine {
                    t_us: e.t_us.0,
                    seq: e.seq.0,
                    source_id: source_name(e.source),
                    bytes,
                }));
                last_t = last_t.max(e.t_us.0);
            }
            SessionRecord::Command { t_us, seq, command } => {
                lines.push(ReplayLine::Command(
                    pianosteno_midi_io::replay::ReplayCommandLine {
                        t_us: t_us.0,
                        seq: *seq,
                        command: command.clone(),
                    },
                ));
                last_t = last_t.max(t_us.0);
            }
        }
    }
    lines.push(ReplayLine::End(ReplayEndLine {
        t_us: last_t.saturating_add(1_000_000),
        seq: records.len() as u64,
    }));
    lines
}

fn jsonl(lines: &[ReplayLine]) -> Result<String, String> {
    let mut text = String::new();
    for l in lines {
        text.push_str(&serde_json::to_string(l).map_err(|e| e.to_string())?);
        text.push('\n');
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn every_action_survives_close_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let mut init = init_storage_in(dir.path().to_path_buf());
        assert!(init.error.is_none(), "{:?}", init.error);
        let mut doc = std::mem::take(&mut init.doc);
        let mut storage = init.storage.take();
        let mut queue = WriteQueue::default();

        let actions = [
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
        ];
        for _ in 0..5 {
            for action in actions.clone() {
                doc.apply(action).unwrap();
                queue.push(doc.journal().last().unwrap().clone());
                assert!(queue.flush(storage.as_mut(), &doc), "{:?}", queue.error);
            }
        }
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
}

//! Local document recovery and session export.
//!
//! The data directory is explicit (env → XDG → HOME) so the working directory
//! never decides where a user's text lives. Every revision goes through one
//! ordered queue: a failed write stays visible and is retried, never dropped.

use crate::ui::StatusKind;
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

/// Everything a replay header must report about the session that produced it.
/// Captured at session start/source switch, never hardcoded at export time.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionMeta {
    pub source: pianosteno_model::SourceIdRef,
    pub source_kind: pianosteno_midi_io::SourceKind,
    pub caps: pianosteno_model::SourceCaps,
    pub timing: pianosteno_model::TimingMode,
    pub bpm: u16,
    pub decode_mode: pianosteno_stenocode::DecodeMode,
    pub session_start: pianosteno_model::Micros,
    pub generation: u32,
}

impl SessionMeta {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        source: pianosteno_model::SourceIdRef,
        source_kind: pianosteno_midi_io::SourceKind,
        caps: pianosteno_model::SourceCaps,
        timing: pianosteno_model::TimingMode,
        bpm: u16,
        session_start: pianosteno_model::Micros,
        generation: u32,
    ) -> Self {
        Self {
            source,
            source_kind,
            caps,
            timing,
            bpm,
            decode_mode: pianosteno_stenocode::DecodeMode::V1,
            session_start,
            generation,
        }
    }
}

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
            Ok(()) => self
                .ui
                .set_status(StatusKind::Info, format!("Записано {}", p.display())),
            Err(e) => self
                .ui
                .set_status(StatusKind::Error, format!("Сохранение текста: {e}")),
        }
    }

    pub(crate) fn export_replay(&mut self) {
        if self.records.is_empty() {
            self.ui
                .set_status(StatusKind::Warn, "Нет событий для экспорта replay.");
            return;
        }
        let lines = self.replay_lines();
        let text = match jsonl(&lines) {
            Ok(t) => t,
            Err(e) => {
                self.ui
                    .set_status(StatusKind::Error, format!("replay JSON: {e}"));
                return;
            }
        };
        let p = self.export_dir().join("desktop-session.replay.jsonl");
        match std::fs::write(&p, text) {
            Ok(()) => self
                .ui
                .set_status(StatusKind::Info, format!("Записано {}", p.display())),
            Err(e) => self
                .ui
                .set_status(StatusKind::Error, format!("replay: {e}")),
        }
    }

    fn replay_header(&self) -> ReplayHeader {
        header_from_meta(
            &self.meta,
            self.profile,
            self.carrier
                .content_hash()
                .map(|h| h.to_hex())
                .unwrap_or_default(),
            self.lexicon
                .content_hash()
                .map(|h| h.to_hex())
                .unwrap_or_default(),
        )
    }

    fn replay_lines(&self) -> Vec<ReplayLine> {
        lines_for(&self.replay_header(), &self.records)
    }
}

/// Build the replay header from the session that actually ran. No field is
/// hardcoded at export time: source kind, caps, timing, bpm and generation all
/// come from `SessionMeta`.
pub(crate) fn header_from_meta(
    meta: &SessionMeta,
    profile: pianosteno_carrier::CarrierKind,
    codebook_sha256: String,
    lexicon_sha256: String,
) -> ReplayHeader {
    ReplayHeader {
        schema_version: REPLAY_SCHEMA_VERSION,
        session: "desktop".into(),
        profile_id: profile.profile_id().into(),
        codebook_sha256,
        lexicon_sha256,
        source: source_name(meta.source),
        source_kind: meta.source_kind,
        synthetic: meta.caps.synthetic,
        caps: Some(meta.caps),
        start_state: 0,
        bpm_milli: meta.bpm as u32 * 1000,
        origin_us: meta.session_start.0,
        clock: "host-monotonic".into(),
        timing: meta.timing,
        decode_mode: meta.decode_mode,
        performance: pianosteno_midi_io::replay::Performance::Actual,
        generation: meta.generation,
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
#[path = "persist_tests.rs"]
mod tests;

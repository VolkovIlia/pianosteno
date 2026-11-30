//! Local SQLite storage with explicit migrations and WAL transactions.
//! Private document text is stored only when the user saves it; raw MIDI is
//! not recorded by default.

use crate::{Document, JournalEntry};
use pianosteno_model::{EntryMode, Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub const SCHEMA_VERSION: i64 = 4;

const SCHEMA_SQL: &str = r#"
            CREATE TABLE IF NOT EXISTS documents (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                revision INTEGER NOT NULL,
                text TEXT NOT NULL,
                mode TEXT NOT NULL DEFAULT 'exact',
                literal_mode INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS operations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
                revision INTEGER NOT NULL,
                action_json TEXT NOT NULL,
                before_hash TEXT NOT NULL,
                after_hash TEXT NOT NULL,
                text_before_len INTEGER NOT NULL DEFAULT 0,
                text_after_len INTEGER NOT NULL DEFAULT 0,
                committed_at TEXT NOT NULL,
                UNIQUE(document_id, revision)
            );
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                document_id TEXT,
                profile_hash TEXT NOT NULL,
                lexicon_hash TEXT NOT NULL,
                source TEXT NOT NULL,
                bpm INTEGER NOT NULL,
                started_at TEXT NOT NULL,
                finished_at TEXT,
                status TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS skill_state (
                skill TEXT NOT NULL,
                profile TEXT NOT NULL,
                alpha REAL NOT NULL,
                beta REAL NOT NULL,
                samples INTEGER NOT NULL,
                last_at TEXT,
                PRIMARY KEY(skill, profile)
            );
            CREATE TABLE IF NOT EXISTS learning_state (
                profile TEXT PRIMARY KEY,
                json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                version TEXT NOT NULL,
                hash TEXT NOT NULL,
                json_path TEXT,
                source_manifest TEXT
            );
            "#;

pub struct Storage {
    conn: Connection,
}

/// One revision's document state, committed with its operation.
#[derive(Debug, Clone, Copy)]
pub struct DocumentState<'a> {
    pub text: &'a str,
    pub mode: EntryMode,
    pub literal_mode: bool,
}

impl<'a> DocumentState<'a> {
    pub fn of(doc: &'a Document) -> Self {
        Self {
            text: doc.text(),
            mode: doc.mode(),
            literal_mode: doc.literal_mode(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SessionMeta<'a> {
    pub id: &'a str,
    pub document_id: Option<&'a str>,
    pub profile_hash: &'a str,
    pub lexicon_hash: &'a str,
    pub source: &'a str,
    pub bpm: u16,
    pub now: &'a str,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).map_err(map_err)?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(map_err)?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(map_err)?;
        let mut s = Storage { conn };
        s.migrate()?;
        Ok(s)
    }

    pub fn open_memory() -> Result<Self> {
        let conn = Connection::open_in_memory().map_err(map_err)?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(map_err)?;
        let mut s = Storage { conn };
        s.migrate()?;
        Ok(s)
    }

    /// Test hook: cap the database size so a write can be made to fail.
    pub fn set_page_limit_for_test(&mut self, pages: i64) {
        let _ = self.conn.pragma_update(None, "max_page_count", pages);
    }

    pub fn schema_version(&self) -> Result<i64> {
        self.conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(map_err)
    }

    fn migrate(&mut self) -> Result<()> {
        let tx = self.conn.transaction().map_err(map_err)?;
        tx.execute_batch(SCHEMA_SQL).map_err(map_err)?;
        // Databases created by schema 3 have the old `documents` shape; add the
        // mode columns instead of dropping user text.
        let mut stmt = tx
            .prepare("PRAGMA table_info(documents)")
            .map_err(map_err)?;
        let existing: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(map_err)?
            .filter_map(Result::ok)
            .collect();
        drop(stmt);
        for (name, ddl) in [
            (
                "mode",
                "ALTER TABLE documents ADD COLUMN mode TEXT NOT NULL DEFAULT 'exact'",
            ),
            (
                "literal_mode",
                "ALTER TABLE documents ADD COLUMN literal_mode INTEGER NOT NULL DEFAULT 0",
            ),
        ] {
            if !existing.iter().any(|c| c == name) {
                tx.execute_batch(ddl).map_err(map_err)?;
            }
        }
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(map_err)?;
        tx.commit().map_err(map_err)?;
        Ok(())
    }

    /// Create an empty document. The timestamp is supplied by the caller so
    /// tests are deterministic.
    pub fn create_document(&self, id: &str, title: &str, now: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO documents(id,title,created_at,updated_at,revision,text) VALUES(?1,?2,?3,?3,0,'')",
                params![id, title, now],
            )
            .map_err(map_err)?;
        Ok(())
    }

    pub fn load_document(&self, id: &str) -> Result<Option<(Document, String)>> {
        let row = self
            .conn
            .query_row(
                "SELECT revision,text,title,mode,literal_mode FROM documents WHERE id=?1",
                params![id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(map_err)?;
        let Some((rev, text, title, mode, literal_mode)) = row else {
            return Ok(None);
        };
        let mode = match mode.as_str() {
            "formatted" => EntryMode::Formatted,
            _ => EntryMode::Exact,
        };
        let doc = Document::restore_with_mode(text, rev as u64, mode, literal_mode != 0);
        Ok(Some((doc, title)))
    }

    /// Persist one document revision and its semantic operation atomically.
    /// `expected_revision` prevents lost updates. Returns the new revision.
    pub fn append_operation(
        &mut self,
        document_id: &str,
        expected_revision: u64,
        entry: &JournalEntry,
        state: DocumentState<'_>,
        now: &str,
    ) -> Result<u64> {
        let tx = self.conn.transaction().map_err(map_err)?;
        let changed = tx
            .execute(
                "UPDATE documents SET text=?1,revision=?2,mode=?3,literal_mode=?4,updated_at=?5 WHERE id=?6 AND revision=?7",
                params![
                    state.text,
                    entry.revision as i64,
                    mode_name(state.mode),
                    i64::from(state.literal_mode),
                    now,
                    document_id,
                    expected_revision as i64
                ],
            )
            .map_err(map_err)?;
        if changed != 1 {
            return Err(Error::Storage(format!(
                "document {document_id} revision conflict (expected {expected_revision})"
            )));
        }
        let action_json = serde_json::to_string(&entry.action)
            .map_err(|e| Error::Storage(format!("action JSON: {e}")))?;
        tx.execute(
            "INSERT INTO operations(document_id,revision,action_json,before_hash,after_hash,text_before_len,text_after_len,committed_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                document_id,
                entry.revision as i64,
                action_json,
                entry.before_hash,
                entry.after_hash,
                entry.text_before_len as i64,
                entry.text_after_len as i64,
                now
            ],
        )
        .map_err(map_err)?;
        tx.commit().map_err(map_err)?;
        Ok(entry.revision)
    }

    /// Recompute the stored hash chain from `GENESIS` and compare it with every
    /// row. A mismatch means the database was edited outside the writer.
    pub fn verify_journal(&self, document_id: &str) -> Result<()> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT revision,action_json,before_hash,after_hash,text_before_len,text_after_len \
                 FROM operations WHERE document_id=?1 ORDER BY revision",
            )
            .map_err(map_err)?;
        let rows = stmt
            .query_map(params![document_id], |r| {
                Ok((
                    r.get::<_, i64>(0)? as u64,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)? as usize,
                    r.get::<_, i64>(5)? as usize,
                ))
            })
            .map_err(map_err)?;
        let mut head = crate::genesis_head();
        for (index, row) in rows.enumerate() {
            let expected_revision = index as u64 + 1;
            let (revision, action_json, before_hash, after_hash, before_len, after_len) =
                row.map_err(map_err)?;
            if revision != expected_revision {
                return Err(Error::Storage(format!(
                    "journal gap: expected revision {expected_revision}, found {revision}"
                )));
            }
            if before_hash != head {
                return Err(Error::Storage(format!(
                    "journal chain broken at revision {revision}: stored before_hash does not match"
                )));
            }
            let action: pianosteno_model::Action = serde_json::from_str(&action_json)
                .map_err(|e| Error::Storage(format!("journal action JSON: {e}")))?;
            let action_json = serde_json::to_vec(&action)
                .map_err(|e| Error::Storage(format!("journal action JSON: {e}")))?;
            let recomputed = crate::chain_hash(&head, &action_json, before_len, after_len);
            if recomputed != after_hash {
                return Err(Error::Storage(format!(
                    "journal chain broken at revision {revision}: hash mismatch"
                )));
            }
            head = after_hash;
        }
        Ok(())
    }

    pub fn operations(&self, document_id: &str) -> Result<Vec<(u64, String, String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT revision,action_json,before_hash,after_hash FROM operations WHERE document_id=?1 ORDER BY revision")
            .map_err(map_err)?;
        let rows = stmt
            .query_map(params![document_id], |r| {
                Ok((r.get::<_, i64>(0)? as u64, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .map_err(map_err)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(map_err)?);
        }
        Ok(out)
    }

    pub fn list_documents(&self) -> Result<Vec<(String, String, u64)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id,title,revision FROM documents ORDER BY updated_at DESC,id")
            .map_err(map_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as u64))
            })
            .map_err(map_err)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(map_err)?);
        }
        Ok(out)
    }

    pub fn delete_document(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM documents WHERE id=?1", params![id])
            .map_err(map_err)?;
        Ok(())
    }

    pub fn start_session(&self, meta: &SessionMeta<'_>) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO sessions(id,document_id,profile_hash,lexicon_hash,source,bpm,started_at,status) VALUES(?1,?2,?3,?4,?5,?6,?7,'active')",
                params![meta.id, meta.document_id, meta.profile_hash, meta.lexicon_hash, meta.source, meta.bpm as i64, meta.now],
            )
            .map_err(map_err)?;
        Ok(())
    }

    pub fn finish_session(&self, id: &str, status: &str, now: &str) -> Result<()> {
        self.conn
            .execute(
                "UPDATE sessions SET finished_at=?1,status=?2 WHERE id=?3",
                params![now, status, id],
            )
            .map_err(map_err)?;
        Ok(())
    }

    pub fn save_learning_json(&self, profile: &str, json: &str, now: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO learning_state(profile,json,updated_at) VALUES(?1,?2,?3)
                 ON CONFLICT(profile) DO UPDATE SET json=excluded.json,updated_at=excluded.updated_at",
                params![profile, json, now],
            )
            .map_err(map_err)?;
        Ok(())
    }

    pub fn load_learning_json(&self, profile: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT json FROM learning_state WHERE profile=?1",
                params![profile],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_err)
    }

    /// Export exact text and revision without normalization.
    pub fn export_text(&self, id: &str, path: &Path) -> Result<()> {
        let Some((doc, _)) = self.load_document(id)? else {
            return Err(Error::Storage(format!("no document {id}")));
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, doc.text().as_bytes())?;
        Ok(())
    }
}

fn mode_name(mode: EntryMode) -> &'static str {
    match mode {
        EntryMode::Exact => "exact",
        EntryMode::Formatted => "formatted",
    }
}

fn map_err(e: rusqlite::Error) -> Error {
    Error::Storage(e.to_string())
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;

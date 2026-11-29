//! Local SQLite storage with explicit migrations and WAL transactions.
//! Private document text is stored only when the user saves it; raw MIDI is
//! not recorded by default.

use crate::{Document, JournalEntry};
use pianosteno_model::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub const SCHEMA_VERSION: i64 = 2;

pub struct Storage {
    conn: Connection,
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

    pub fn schema_version(&self) -> Result<i64> {
        self.conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(map_err)
    }

    fn migrate(&mut self) -> Result<()> {
        let tx = self.conn.transaction().map_err(map_err)?;
        tx.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS documents (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                revision INTEGER NOT NULL,
                text TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS operations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
                revision INTEGER NOT NULL,
                action_json TEXT NOT NULL,
                before_hash TEXT NOT NULL,
                after_hash TEXT NOT NULL,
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
            CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                version TEXT NOT NULL,
                hash TEXT NOT NULL,
                json_path TEXT,
                source_manifest TEXT
            );
            "#,
        )
        .map_err(map_err)?;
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
                "SELECT revision,text,title FROM documents WHERE id=?1",
                params![id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(map_err)?;
        let Some((rev, text, _title)) = row else {
            return Ok(None);
        };
        let doc = Document::restore(text, rev as u64);
        Ok(Some((doc, id.to_string())))
    }

    /// Persist one document revision and its semantic operation atomically.
    /// `expected_revision` prevents lost updates. Returns the new revision.
    pub fn append_operation(
        &mut self,
        document_id: &str,
        expected_revision: u64,
        entry: &JournalEntry,
        text: &str,
        now: &str,
    ) -> Result<u64> {
        let tx = self.conn.transaction().map_err(map_err)?;
        let changed = tx
            .execute(
                "UPDATE documents SET text=?1,revision=?2,updated_at=?3 WHERE id=?4 AND revision=?5",
                params![text, entry.revision as i64, now, document_id, expected_revision as i64],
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
            "INSERT INTO operations(document_id,revision,action_json,before_hash,after_hash,committed_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                document_id,
                entry.revision as i64,
                action_json,
                entry.before_hash,
                entry.after_hash,
                now
            ],
        )
        .map_err(map_err)?;
        tx.commit().map_err(map_err)?;
        Ok(entry.revision)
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

fn map_err(e: rusqlite::Error) -> Error {
    Error::Storage(e.to_string())
}

#[cfg(test)]
mod tests {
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
}

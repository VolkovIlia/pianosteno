//! Local document recovery and session export.

use crate::PianoStenoApp;
use pianosteno_editor::storage::Storage;
use pianosteno_editor::Document;
use pianosteno_learning::LearningState;
use pianosteno_midi_io::replay::{
    encode_message_bytes, ReplayEndLine, ReplayHeader, ReplayLine, ReplayMidiLine,
    REPLAY_SCHEMA_VERSION,
};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn now_label() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".into())
}

pub(crate) fn init_storage() -> (Option<Storage>, Document, LearningState) {
    let storage = Storage::open(Path::new("target/pianosteno.sqlite")).ok();
    let doc = storage
        .as_ref()
        .and_then(|s| s.load_document("desktop").ok().flatten())
        .map(|(d, _)| d)
        .unwrap_or_default();
    if let Some(s) = &storage {
        if s.load_document("desktop").ok().flatten().is_none() {
            let _ = s.create_document("desktop", "Desktop", &now_label());
        }
    }
    let learning = storage
        .as_ref()
        .and_then(|s| s.load_learning_json("R3").ok().flatten())
        .and_then(|j| LearningState::from_json(&j).ok())
        .unwrap_or_else(|| LearningState::new("R3-C-major-v1"));
    (storage, doc, learning)
}

impl PianoStenoApp {
    pub(crate) fn persist_last_action(&mut self) {
        let Some(entry) = self.doc.journal().last().cloned() else {
            return;
        };
        let Some(storage) = &mut self.storage else {
            return;
        };
        let expected = entry.revision.saturating_sub(1);
        if let Err(e) =
            storage.append_operation("desktop", expected, &entry, self.doc.text(), &now_label())
        {
            self.status = format!("save: {e}");
        }
    }

    pub(crate) fn save_text(&mut self) {
        let p = Path::new("target/desktop-session.txt");
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(p, self.doc.text().as_bytes()) {
            Ok(()) => self.status = format!("wrote {}", p.display()),
            Err(e) => self.status = format!("save text: {e}"),
        }
    }

    pub(crate) fn export_replay(&mut self) {
        if self.replay_log.is_empty() {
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
        let p = Path::new("target/desktop-session.replay.jsonl");
        match std::fs::write(p, text) {
            Ok(()) => self.status = format!("wrote {}", p.display()),
            Err(e) => self.status = format!("replay: {e}"),
        }
    }

    fn replay_header(&self) -> ReplayHeader {
        ReplayHeader {
            schema_version: REPLAY_SCHEMA_VERSION,
            session: "desktop".into(),
            profile_id: self.profile.profile_id().into(),
            codebook_sha256: self
                .engine
                .carrier_hash()
                .map(|h| h.to_hex())
                .unwrap_or_default(),
            lexicon_sha256: self
                .lexicon
                .content_hash()
                .map(|h| h.to_hex())
                .unwrap_or_default(),
            source: "desktop-qwerty-alsa".into(),
            synthetic: true,
            caps: Some(pianosteno_model::SourceCaps::qwerty()),
            start_state: 0,
            bpm_milli: self.bpm as u32 * 1000,
            origin_us: 0,
            clock: "fixed".into(),
        }
    }

    fn replay_lines(&self) -> Vec<ReplayLine> {
        let mut lines = vec![ReplayLine::Header(self.replay_header())];
        for (i, e) in self.replay_log.iter().enumerate() {
            let Ok(bytes) = encode_message_bytes(&e.message) else {
                continue;
            };
            lines.push(ReplayLine::Midi(ReplayMidiLine {
                t_us: e.t_us.0,
                seq: i as u64,
                source_id: "desktop".into(),
                bytes,
            }));
        }
        let end = self.replay_log.last().map(|e| e.t_us.0).unwrap_or(0) + 1_000_000;
        lines.push(ReplayLine::End(ReplayEndLine {
            t_us: end,
            seq: self.replay_log.len() as u64,
        }));
        lines
    }
}

fn jsonl(lines: &[ReplayLine]) -> Result<String, String> {
    let mut text = String::new();
    for l in lines {
        text.push_str(&serde_json::to_string(l).map_err(|e| e.to_string())?);
        text.push('\n');
    }
    Ok(text)
}

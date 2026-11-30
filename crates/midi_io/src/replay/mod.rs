//! Versioned replay: deterministic JSONL transport plus semantic commands.
//!
//! Schema 2 records what the session actually did — retries, tempo changes,
//! source switches and editor actions — so a run can be reproduced, not just
//! the note stream. Schema 1 files still parse with documented defaults.

use pianosteno_model::{Action, Micros, Result, SourceCaps, TimingMode};
use pianosteno_stenocode::DecodeMode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::Path;

mod fixture;
mod message;
mod parse;

pub use fixture::{fixture_from_cells, AuthorizedCell, ReplayBuildConfig, XorShift64};
pub use message::encode_message_bytes;
pub use parse::parse_bytes;

/// Current replay format. Read accepts `1` (legacy) and `2`.
pub const REPLAY_SCHEMA_VERSION: u32 = 2;

fn default_source_kind() -> crate::SourceKind {
    crate::SourceKind::Replay
}

/// Schema 1 fixtures predate the production decoder, so they default to the
/// reference mode they were generated against.
fn default_decode_mode() -> DecodeMode {
    DecodeMode::Reference
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Performance {
    /// The timeline is what the performer and the UI actually did.
    Actual,
    /// Generated from authored cells with idealized timing.
    #[default]
    Idealized,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplayCommand {
    Retry,
    Reset,
    CancelPending,
    FinishSession,
    SetTempo { bpm: u16 },
    SetProfile { carrier: String },
    Editor { action: Action },
    SourceSwitch { source_id: String, caps: SourceCaps },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayCommandLine {
    pub t_us: u64,
    pub seq: u64,
    pub command: ReplayCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplayLine {
    Header(ReplayHeader),
    Midi(ReplayMidiLine),
    Command(ReplayCommandLine),
    End(ReplayEndLine),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayHeader {
    pub schema_version: u32,
    pub session: String,
    pub profile_id: String,
    pub codebook_sha256: String,
    pub lexicon_sha256: String,
    pub source: String,
    #[serde(default = "default_source_kind")]
    pub source_kind: crate::SourceKind,
    pub synthetic: bool,
    #[serde(default)]
    pub caps: Option<SourceCaps>,
    pub start_state: u32,
    pub bpm_milli: u32,
    pub origin_us: u64,
    pub clock: String,
    #[serde(default)]
    pub timing: TimingMode,
    #[serde(default = "default_decode_mode")]
    pub decode_mode: DecodeMode,
    #[serde(default)]
    pub performance: Performance,
    #[serde(default)]
    pub generation: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayMidiLine {
    pub t_us: u64,
    pub seq: u64,
    pub source_id: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayEndLine {
    pub t_us: u64,
    pub seq: u64,
}

/// One step of the replayed timeline: a transport event or a semantic command.
#[derive(Debug, Clone, PartialEq)]
pub enum TimelineStep {
    Midi(crate::queue::TransportEvent),
    Command(ReplayCommand),
}

#[derive(Debug, Clone)]
pub struct ReplayFixture {
    pub header: ReplayHeader,
    pub events: Vec<crate::queue::TransportEvent>,
    pub commands: Vec<(Micros, ReplayCommand)>,
    pub end_us: Micros,
    pub source_names: BTreeMap<u16, String>,
    /// Timeline sorted by `(t_us, seq, kind)`, MIDI before a command at the same
    /// tuple. This is the order a driver must apply.
    pub timeline: Vec<(Micros, TimelineStep)>,
    /// Original line-level data for round-trip export and diagnostics.
    pub lines: Vec<ReplayLine>,
}

impl ReplayFixture {
    /// Parse and validate JSONL. Unknown schema versions are explicit errors.
    pub fn from_path(path: &Path) -> Result<Self> {
        let f = std::fs::File::open(path)
            .map_err(|e| pianosteno_model::Error::Replay(format!("{}: {e}", path.display())))?;
        Self::from_reader(BufReader::new(f))
    }

    pub fn from_reader<R: BufRead>(r: R) -> Result<Self> {
        parse::parse_fixture(r)
    }

    pub fn to_jsonl(&self) -> Result<String> {
        let mut s = String::new();
        for l in &self.lines {
            s.push_str(&serde_json::to_string(l)?);
            s.push('\n');
        }
        Ok(s)
    }

    pub fn caps(&self) -> SourceCaps {
        self.header.caps.unwrap_or(SourceCaps {
            hardware_velocity: false,
            pedal: true,
            synthetic: self.header.synthetic,
            finger_observation: false,
            virtual_port: false,
        })
    }

    /// Compare the header's identity fields with the artifacts actually loaded.
    /// An empty header field means "not recorded" and is not compared.
    pub fn verify_identities(
        &self,
        profile_id: &str,
        codebook_sha256: &str,
        lexicon_sha256: &str,
    ) -> Result<()> {
        if !self.header.profile_id.is_empty() && self.header.profile_id != profile_id {
            return Err(pianosteno_model::Error::Replay(format!(
                "replay profile {} does not match requested {profile_id}",
                self.header.profile_id
            )));
        }
        for (name, recorded, actual) in [
            (
                "codebook_sha256",
                self.header.codebook_sha256.as_str(),
                codebook_sha256,
            ),
            (
                "lexicon_sha256",
                self.header.lexicon_sha256.as_str(),
                lexicon_sha256,
            ),
        ] {
            if !recorded.is_empty() && !actual.is_empty() && recorded != actual {
                return Err(pianosteno_model::Error::Replay(format!(
                    "replay {name} {recorded} does not match loaded {actual}"
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../replay_tests.rs"]
mod tests;

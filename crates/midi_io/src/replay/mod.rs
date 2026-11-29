//! Replay fixtures: deterministic JSONL transport, generation from carrier
//! digits, and jitter/drop/duplicate injection with a recorded seed.
//!
//! Parsing lives in `parse`, generation in `fixture`, and byte encoding in
//! `message`.

use pianosteno_model::{Micros, Result, SourceCaps};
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

pub const REPLAY_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplayLine {
    Header(ReplayHeader),
    Midi(ReplayMidiLine),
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
    pub synthetic: bool,
    #[serde(default)]
    pub caps: Option<SourceCaps>,
    pub start_state: u32,
    pub bpm_milli: u32,
    pub origin_us: u64,
    pub clock: String,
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

#[derive(Debug, Clone)]
pub struct ReplayFixture {
    pub header: ReplayHeader,
    pub events: Vec<crate::queue::TransportEvent>,
    pub end_us: Micros,
    pub source_names: BTreeMap<u16, String>,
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
}

#[cfg(test)]
#[path = "../replay_tests.rs"]
mod tests;

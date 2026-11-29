//! MIDI transport: bounded queue, normalized replay, Standard MIDI Files,
//! in-focus QWERTY simulator, and ALSA sequencer input on Linux.
//!
//! No layer here performs text interpretation. Note-on velocity 0 is normalized
//! to note-off exactly once, at the transport boundary.

pub mod queue;
pub mod qwerty;
pub mod replay;
pub mod smf;

#[cfg(target_os = "linux")]
pub mod alsa;

pub use queue::{bounded_queue, EventReceiver, EventSender, QueueMetrics, TransportEvent};
pub use qwerty::{QwertyEvent, QwertyKey, QwertySource};
pub use replay::{ReplayBuildConfig, ReplayFixture, ReplayHeader, ReplayLine};
pub use smf::{read_smf, read_smf_bytes, write_score_smf, SmfData};

use pianosteno_model::{Result, SourceCaps, SourceId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Hardware,
    VirtualPort,
    Qwerty,
    Replay,
    Smf,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SourceInfo {
    pub id: SourceId,
    pub display_name: String,
    pub kind: SourceKind,
    pub caps: SourceCaps,
}

impl SourceInfo {
    pub fn new(
        id: impl Into<String>,
        display_name: impl Into<String>,
        kind: SourceKind,
        caps: SourceCaps,
    ) -> Self {
        SourceInfo {
            id: SourceId::new(id),
            display_name: display_name.into(),
            kind,
            caps,
        }
    }
}

/// A selectable input source. Sessions are started separately so the same
/// source can be opened, closed, and reopened without losing its description.
pub trait MidiSource: Send {
    fn info(&self) -> SourceInfo;
    fn caps(&self) -> SourceCaps {
        self.info().caps
    }
}

impl MidiSource for QwertySource {
    fn info(&self) -> SourceInfo {
        SourceInfo::new(
            self.id().0.clone(),
            "In-focus QWERTY (synthetic velocity)".to_string(),
            SourceKind::Qwerty,
            self.caps(),
        )
    }
}

/// ALSA input selector. `open` is explicit and returns a live session.
#[cfg(target_os = "linux")]
#[derive(Debug, Clone)]
pub struct AlsaInput {
    pub target: Option<(u8, u8)>,
    pub display_name: String,
}

#[cfg(target_os = "linux")]
impl AlsaInput {
    pub fn hardware(client: u8, port: u8, name: impl Into<String>) -> Self {
        AlsaInput {
            target: Some((client, port)),
            display_name: name.into(),
        }
    }
    pub fn virtual_port() -> Self {
        AlsaInput {
            target: None,
            display_name: "PianoSteno virtual ALSA input".into(),
        }
    }
    pub fn open(&self, sink: EventSender, origin_us: u64) -> Result<alsa::AlsaSession> {
        alsa::open_input(self.target, sink, origin_us)
    }
}

#[cfg(target_os = "linux")]
impl MidiSource for AlsaInput {
    fn info(&self) -> SourceInfo {
        let (id, caps, kind) = match self.target {
            Some((c, p)) => (
                format!("alsa:{c}:{p}"),
                SourceCaps::hardware(),
                SourceKind::Hardware,
            ),
            None => (
                "alsa:virtual".to_string(),
                SourceCaps::virtual_port(),
                SourceKind::VirtualPort,
            ),
        };
        SourceInfo::new(id, self.display_name.clone(), kind, caps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qwerty_source_info_marks_synthetic_capabilities() {
        let s = QwertySource::new();
        let info = s.info();
        assert_eq!(info.kind, SourceKind::Qwerty);
        assert!(info.caps.synthetic);
        assert!(!info.caps.hardware_velocity);
    }
}

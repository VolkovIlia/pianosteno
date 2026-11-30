//! Versioned IPC between a platform input adapter and the PianoSteno IME
//! service. One frame is `MAGIC (u32 BE) | length (u32 BE) | JSON payload`.
//!
//! The protocol is deliberately small and validating: unknown fields, oversized
//! frames, a wrong magic and stale focus epochs are rejected before any commit
//! can reach an editor.

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

/// "PSME".
pub const MAGIC: u32 = 0x5053_4D45;
pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_FRAME: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Adapter,
    Ui,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    LinuxFcitx5,
    WindowsTsf,
    MacOsImk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AckStatus {
    SubmittedToClient,
    RejectedBeforeSubmit,
    UnknownDelivery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    Starting,
    Ready,
    VocabularyMissing,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    #[default]
    None,
    Submitted,
    Rejected,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterCaps {
    pub preedit: bool,
    pub surrounding_text: bool,
    pub commit_with_cursor: bool,
    pub secure: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Message {
    Hello {
        version: u16,
        role: Role,
        adapter_nonce: u64,
        pid: u32,
        platform: Platform,
    },
    HelloAck {
        version: u16,
        service_nonce: u64,
        state: ServiceState,
    },
    Context {
        nonce: u64,
        context_id: u64,
        focus_epoch: u64,
        active: bool,
        editable: bool,
        secure: bool,
        program: String,
        caps: AdapterCaps,
    },
    ContextAck {
        accepted: bool,
        reason: Option<String>,
    },
    Arm {
        nonce: u64,
        focus_epoch: u64,
    },
    Disarm {
        nonce: u64,
        focus_epoch: u64,
    },
    SetSource {
        nonce: u64,
        source: String,
    },
    Key {
        nonce: u64,
        focus_epoch: u64,
        key: String,
        pressed: bool,
        repeat: bool,
        t_us: u64,
    },
    Commit {
        nonce: u64,
        focus_epoch: u64,
        commit_id: u64,
        text: String,
        token_kind: String,
    },
    Ack {
        nonce: u64,
        focus_epoch: u64,
        commit_id: u64,
        status: AckStatus,
    },
    Preedit {
        text: String,
    },
    Status {
        armed: bool,
        focus_epoch: u64,
        pending: String,
        phase: u8,
        source: String,
        delivery: Delivery,
        message: String,
    },
    Reject {
        commit_id: Option<u64>,
        reason: String,
    },
    Ping,
    Pong,
}

impl Message {
    pub fn kind(&self) -> &'static str {
        match self {
            Message::Hello { .. } => "hello",
            Message::HelloAck { .. } => "hello_ack",
            Message::Context { .. } => "context",
            Message::ContextAck { .. } => "context_ack",
            Message::Arm { .. } => "arm",
            Message::Disarm { .. } => "disarm",
            Message::SetSource { .. } => "set_source",
            Message::Key { .. } => "key",
            Message::Commit { .. } => "commit",
            Message::Ack { .. } => "ack",
            Message::Preedit { .. } => "preedit",
            Message::Status { .. } => "status",
            Message::Reject { .. } => "reject",
            Message::Ping => "ping",
            Message::Pong => "pong",
        }
    }
}

/// Write one framed message. The length prefix is the JSON payload size, not
/// counting the magic or the length field itself.
pub fn write_frame(w: &mut impl Write, msg: &Message) -> io::Result<()> {
    let payload =
        serde_json::to_vec(msg).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if payload.is_empty() || payload.len() > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("frame payload {} exceeds protocol limit", payload.len()),
        ));
    }
    w.write_all(&MAGIC.to_be_bytes())?;
    w.write_all(&(payload.len() as u32).to_be_bytes())?;
    w.write_all(&payload)?;
    w.flush()
}

/// Read one framed message. Rejects a wrong magic, a zero or oversized length,
/// and any payload that is not exactly one known message.
pub fn read_frame(r: &mut impl Read) -> io::Result<Message> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let magic = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
    if magic != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad frame magic {magic:#010X}"),
        ));
    }
    let len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len == 0 || len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("frame length {len} outside 1..={MAX_FRAME}"),
        ));
    }
    let mut payload = vec![0u8; len];
    r.read_exact(&mut payload)?;
    serde_json::from_slice(&payload).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello() -> Message {
        Message::Hello {
            version: PROTOCOL_VERSION,
            role: Role::Adapter,
            adapter_nonce: 7,
            pid: 1234,
            platform: Platform::LinuxFcitx5,
        }
    }

    #[test]
    fn frames_round_trip_with_a_length_prefix() {
        let mut buf = Vec::new();
        write_frame(&mut buf, &hello()).unwrap();
        assert_eq!(&buf[..4], &MAGIC.to_be_bytes());
        let len = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
        assert_eq!(buf.len(), 8 + len);
        let mut cursor = std::io::Cursor::new(buf);
        assert_eq!(read_frame(&mut cursor).unwrap(), hello());
        assert!(read_frame(&mut cursor).is_err(), "EOF is an error");
    }

    #[test]
    fn wrong_magic_is_rejected() {
        let mut buf = Vec::new();
        write_frame(&mut buf, &Message::Ping).unwrap();
        buf[0] ^= 0xFF;
        let err = read_frame(&mut std::io::Cursor::new(buf)).unwrap_err();
        assert!(err.to_string().contains("magic"), "{err}");
    }

    #[test]
    fn zero_and_oversized_lengths_are_rejected() {
        let mut zero = MAGIC.to_be_bytes().to_vec();
        zero.extend_from_slice(&0u32.to_be_bytes());
        assert!(read_frame(&mut std::io::Cursor::new(zero)).is_err());

        let mut big = MAGIC.to_be_bytes().to_vec();
        big.extend_from_slice(&((MAX_FRAME + 1) as u32).to_be_bytes());
        assert!(read_frame(&mut std::io::Cursor::new(big)).is_err());
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let payload = br#"{"type":"ping","extra":1}"#;
        let mut buf = MAGIC.to_be_bytes().to_vec();
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(payload);
        assert!(read_frame(&mut std::io::Cursor::new(buf)).is_err());
    }

    fn sample_control_messages() -> Vec<Message> {
        vec![
            hello(),
            Message::HelloAck {
                version: PROTOCOL_VERSION,
                service_nonce: 9,
                state: ServiceState::Ready,
            },
            Message::Context {
                nonce: 7,
                context_id: 42,
                focus_epoch: 3,
                active: true,
                editable: true,
                secure: false,
                program: "kate".into(),
                caps: AdapterCaps {
                    preedit: true,
                    ..AdapterCaps::default()
                },
            },
            Message::ContextAck {
                accepted: false,
                reason: Some("secure field".into()),
            },
            Message::Arm {
                nonce: 7,
                focus_epoch: 3,
            },
            Message::Disarm {
                nonce: 7,
                focus_epoch: 3,
            },
            Message::SetSource {
                nonce: 7,
                source: "qwerty".into(),
            },
        ]
    }

    fn sample_data_messages() -> Vec<Message> {
        vec![
            Message::Key {
                nonce: 7,
                focus_epoch: 3,
                key: "Z".into(),
                pressed: true,
                repeat: false,
                t_us: 1000,
            },
            Message::Commit {
                nonce: 7,
                focus_epoch: 3,
                commit_id: 11,
                text: "я ".into(),
                token_kind: "word".into(),
            },
            Message::Ack {
                nonce: 7,
                focus_epoch: 3,
                commit_id: 11,
                status: AckStatus::SubmittedToClient,
            },
            Message::Preedit { text: "1A".into() },
            Message::Status {
                armed: true,
                focus_epoch: 3,
                pending: "1".into(),
                phase: 2,
                source: "qwerty".into(),
                delivery: Delivery::Submitted,
                message: "передано в приложение".into(),
            },
            Message::Reject {
                commit_id: None,
                reason: "secure".into(),
            },
            Message::Ping,
            Message::Pong,
        ]
    }

    #[test]
    fn every_message_variant_round_trips() {
        for m in sample_control_messages()
            .into_iter()
            .chain(sample_data_messages())
        {
            let mut buf = Vec::new();
            write_frame(&mut buf, &m).unwrap();
            let back = read_frame(&mut std::io::Cursor::new(buf)).unwrap();
            assert_eq!(back, m);
        }
    }
}

//! Read-only system-input client for the desktop UI. It speaks the same framed
//! protocol as the adapter but never sends Key/Commit/Ack: the local document
//! must never receive external text through this path.

use pianosteno_ime_proto::{
    read_frame, write_frame, AckStatus, Delivery, Message, Platform, Role, ServiceState,
    PROTOCOL_VERSION,
};
use std::io::ErrorKind;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImeState {
    Disconnected,
    Connected,
    Failed,
}

pub struct ImeClient {
    stream: Option<UnixStream>,
    nonce: u64,
    pub state: ImeState,
    pub error: Option<String>,
    pub service_nonce: Option<u64>,
    pub service_state: Option<ServiceState>,
    pub armed: bool,
    pub focus_epoch: u64,
    pub pending: String,
    pub phase: u8,
    pub source: String,
    pub delivery: Delivery,
    pub message: String,
    pub program: String,
    pub context_editable: bool,
    pub context_secure: bool,
    pub context_active: bool,
}

impl Default for ImeClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ImeClient {
    pub fn new() -> Self {
        Self {
            stream: None,
            nonce: nonce(),
            state: ImeState::Disconnected,
            error: None,
            service_nonce: None,
            service_state: None,
            armed: false,
            focus_epoch: 0,
            pending: String::new(),
            phase: 0,
            source: String::new(),
            delivery: Delivery::None,
            message: String::new(),
            program: String::new(),
            context_editable: false,
            context_secure: false,
            context_active: false,
        }
    }

    pub fn socket_path() -> PathBuf {
        if let Ok(p) = std::env::var("PIANOSTENO_IME_SOCKET") {
            return PathBuf::from(p);
        }
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("pianosteno/ime.sock")
    }

    pub fn connect_default(&mut self) {
        self.connect(&Self::socket_path());
    }

    pub fn connect(&mut self, path: &Path) {
        match UnixStream::connect(path) {
            Ok(stream) => {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(120)));
                self.stream = Some(stream);
                self.state = ImeState::Connected;
                self.error = None;
                let hello = Message::Hello {
                    version: PROTOCOL_VERSION,
                    role: Role::Ui,
                    adapter_nonce: self.nonce,
                    pid: std::process::id(),
                    platform: Platform::LinuxFcitx5,
                };
                if let Err(e) = self.send(&hello) {
                    self.error = Some(format!("hello: {e}"));
                    self.state = ImeState::Failed;
                }
            }
            Err(e) => {
                self.state = ImeState::Failed;
                self.error = Some(format!("{}: {e}", path.display()));
                self.stream = None;
            }
        }
    }

    pub fn disconnect(&mut self) {
        self.stream = None;
        self.state = ImeState::Disconnected;
        self.armed = false;
    }

    pub fn send(&mut self, msg: &Message) -> Result<(), String> {
        let Some(stream) = self.stream.as_mut() else {
            return Err("not connected".into());
        };
        write_frame(stream, msg).map_err(|e| e.to_string())
    }

    /// Drain available frames without blocking the frame.
    pub fn poll(&mut self) {
        loop {
            let frame = {
                let Some(stream) = self.stream.as_mut() else {
                    return;
                };
                read_frame(stream)
            };
            match frame {
                Ok(msg) => self.apply(msg),
                Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {
                    break;
                }
                Err(e) => {
                    self.error = Some(format!("service: {e}"));
                    self.stream = None;
                    self.state = ImeState::Failed;
                    self.armed = false;
                    break;
                }
            }
        }
    }

    fn apply(&mut self, msg: Message) {
        match msg {
            Message::HelloAck {
                version,
                service_nonce,
                state,
            } => {
                let _ = version;
                self.service_nonce = Some(service_nonce);
                self.service_state = Some(state);
                self.error = None;
            }
            Message::Status {
                armed,
                focus_epoch,
                pending,
                phase,
                source,
                delivery,
                message,
            } => {
                self.armed = armed;
                self.focus_epoch = focus_epoch;
                self.pending = pending;
                self.phase = phase;
                self.source = source;
                self.delivery = delivery;
                self.message = message;
            }
            Message::Context {
                active,
                editable,
                secure,
                program,
                ..
            } => self.apply_context(active, editable, secure, program),
            Message::Reject { reason, .. } => {
                self.message = reason;
            }
            Message::Ack { status, .. } => self.apply_ack(status),
            _ => {}
        }
    }

    fn apply_context(&mut self, active: bool, editable: bool, secure: bool, program: String) {
        self.context_active = active;
        self.context_editable = editable;
        self.context_secure = secure;
        self.program = program;
    }

    fn apply_ack(&mut self, status: AckStatus) {
        self.delivery = match status {
            AckStatus::SubmittedToClient => Delivery::Submitted,
            AckStatus::RejectedBeforeSubmit => Delivery::Rejected,
            AckStatus::UnknownDelivery => Delivery::Unknown,
        };
    }

    pub fn arm(&mut self) -> Result<(), String> {
        let epoch = self.focus_epoch;
        self.send(&Message::Arm {
            nonce: self.nonce,
            focus_epoch: epoch,
        })
    }

    pub fn disarm(&mut self) -> Result<(), String> {
        let epoch = self.focus_epoch;
        self.send(&Message::Disarm {
            nonce: self.nonce,
            focus_epoch: epoch,
        })
    }

    pub fn set_source(&mut self, source: &str) -> Result<(), String> {
        self.send(&Message::SetSource {
            nonce: self.nonce,
            source: source.to_string(),
        })
    }
}

fn nonce() -> u64 {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(7);
    t | 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_socket_is_a_visible_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = ImeClient::new();
        c.connect(&dir.path().join("nope.sock"));
        assert_eq!(c.state, ImeState::Failed);
        assert!(c.error.is_some());
        c.poll(); // no panic, no fake success
        assert_eq!(c.state, ImeState::Failed);
    }

    #[test]
    fn sending_without_a_connection_is_an_error() {
        let mut c = ImeClient::new();
        assert!(c.arm().is_err());
        assert!(c.disarm().is_err());
    }
}

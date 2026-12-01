//! Shared runtime state: nonce, adapter link, context, commit queue and dedup.

use pianosteno_ime_proto::{AdapterCaps, Delivery, Message, Platform};

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

pub const DEFAULT_SOURCE: &str = "qwerty";

pub(crate) const ADAPTER_QUEUE: usize = 256;
pub(crate) const DEDUP_LIMIT: usize = 1024;
pub(crate) const DEDUP_TTL: Duration = Duration::from_secs(600);
pub(crate) const ACK_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Clone)]
pub struct ServiceConfig {
    pub socket: PathBuf,
    pub source: String,
    pub bpm: u16,
}

impl ServiceConfig {
    pub fn resolve(socket: Option<PathBuf>, source: Option<String>) -> Result<Self, String> {
        let socket = match socket {
            Some(p) => p,
            None => {
                let runtime = std::env::var_os("XDG_RUNTIME_DIR")
                    .ok_or("XDG_RUNTIME_DIR is not set; pass --socket")?;
                PathBuf::from(runtime).join("pianosteno/ime.sock")
            }
        };
        Ok(Self {
            socket,
            source: source.unwrap_or_else(|| DEFAULT_SOURCE.into()),
            bpm: 72,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ContextInfo {
    pub context_id: u64,
    pub epoch: u64,
    pub active: bool,
    pub editable: bool,
    pub secure: bool,
    pub program: String,
    pub caps: AdapterCaps,
}

#[derive(Clone)]
pub(crate) struct AdapterLink {
    pub(crate) nonce: u64,
    pub(crate) tx: SyncSender<Message>,
}

#[derive(Debug, Clone)]
pub(crate) struct PendingAck {
    pub(crate) commit_id: u64,
    pub(crate) started: Instant,
}

pub(crate) struct RuntimeState {
    pub(crate) service_nonce: u64,
    pub(crate) adapter: Option<AdapterLink>,
    pub(crate) ui_tx: Vec<(u64, SyncSender<Message>)>,
    pub(crate) next_conn: u64,
    pub(crate) adapter_platform: Option<Platform>,
    pub(crate) source: String,
    pub(crate) armed: bool,
    pub(crate) adapter_nonce_of_arm: Option<u64>,
    pub(crate) context: Option<ContextInfo>,
    pub(crate) next_commit: u64,
    pub(crate) queued: VecDeque<u64>,
    pub(crate) pending_ack: Option<PendingAck>,
    pub(crate) dedup: BTreeMap<u64, Instant>,
    pub(crate) delivery: Delivery,
    pub(crate) delivery_message: String,
    pub(crate) pending_outline: String,
    pub(crate) phase: u8,
    pub(crate) seq: u64,
    pub(crate) qwerty: pianosteno_midi_io::QwertySource,
    /// Adapter clock origin and matching service-clock instant for the first
    /// key of an armed gesture. Adapter and service monotonic clocks have
    /// different origins; spacing is preserved, absolute values are not.
    pub(crate) key_clock: Option<(u64, u64)>,
}

impl RuntimeState {
    pub(crate) fn new(service_nonce: u64, source: String) -> Self {
        Self {
            service_nonce,
            adapter: None,
            ui_tx: Vec::new(),
            next_conn: 1,
            adapter_platform: None,
            source,
            armed: false,
            adapter_nonce_of_arm: None,
            context: None,
            next_commit: 1,
            queued: VecDeque::new(),
            pending_ack: None,
            dedup: BTreeMap::new(),
            delivery: Delivery::None,
            delivery_message: String::new(),
            pending_outline: String::new(),
            phase: 0,
            seq: 0,
            qwerty: pianosteno_midi_io::QwertySource::new(),
            key_clock: None,
        }
    }

    pub(crate) fn current_epoch(&self) -> u64 {
        self.context.as_ref().map(|c| c.epoch).unwrap_or(0)
    }

    pub(crate) fn status(&self) -> Message {
        Message::Status {
            armed: self.armed,
            focus_epoch: self.current_epoch(),
            pending: self.pending_outline.clone(),
            phase: self.phase,
            source: self.source.clone(),
            delivery: self.delivery,
            message: self.delivery_message.clone(),
        }
    }

    pub(crate) fn broadcast(&mut self) {
        let status = self.status();
        if let Some(adapter) = &self.adapter {
            let _ = adapter.tx.try_send(status.clone());
        }
        for (_, tx) in &self.ui_tx {
            let _ = tx.try_send(status.clone());
        }
    }

    pub(crate) fn disarm(&mut self, message: &str) {
        self.armed = false;
        self.adapter_nonce_of_arm = None;
        self.queued.clear();
        self.pending_ack = None;
        self.pending_outline.clear();
        self.key_clock = None;
        if !message.is_empty() {
            self.delivery_message = message.to_string();
        }
        self.broadcast();
    }

    pub(crate) fn can_arm(&self) -> Result<(), String> {
        let Some(ctx) = &self.context else {
            return Err("no focused context".into());
        };
        if !ctx.active {
            return Err("context is not active".into());
        }
        if !ctx.editable {
            return Err("context is not editable".into());
        }
        if ctx.secure {
            return Err("secure input field; refusing to arm".into());
        }
        if self.source != "qwerty" {
            return Err(format!(
                "source {} is not available through the adapter",
                self.source
            ));
        }
        if self.adapter.is_none() {
            return Err("no adapter connected".into());
        }
        Ok(())
    }

    pub(crate) fn accept_commit(&mut self, text: String, token_kind: &str) -> Option<Message> {
        let adapter = self.adapter.clone()?;
        if !self.armed || self.adapter_nonce_of_arm != Some(adapter.nonce) {
            return None;
        }
        let id = self.next_commit;
        self.next_commit += 1;
        let now = Instant::now();
        self.dedup.insert(id, now);
        while self.dedup.len() > DEDUP_LIMIT {
            if let Some(k) = self.dedup.keys().next().copied() {
                self.dedup.remove(&k);
            }
        }
        self.dedup.retain(|_, t| now.duration_since(*t) < DEDUP_TTL);
        self.queued.push_back(id);
        self.pending_ack = Some(PendingAck {
            commit_id: id,
            started: now,
        });
        Some(Message::Commit {
            nonce: adapter.nonce,
            focus_epoch: self.current_epoch(),
            commit_id: id,
            text,
            token_kind: token_kind.to_string(),
        })
    }
}

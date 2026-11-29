//! Bounded transport queue shared by real and simulated MIDI sources.
//!
//! The callback side only enqueues a small copyable event. Overflow sets an
//! explicit fault; the engine must resynchronize instead of silently losing an
//! event. Nothing here performs text or musical interpretation.

use pianosteno_model::{Error, Micros, MidiMessage, Result, Sequence, SourceIdRef};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TransportEvent {
    pub t_us: Micros,
    pub seq: Sequence,
    pub source: SourceIdRef,
    pub message: MidiMessage,
}

#[derive(Debug)]
struct QueueState {
    overflowed: AtomicBool,
    high_water: AtomicU64,
    pushed: AtomicU64,
    popped: AtomicU64,
}

/// Producer handle. `try_push` never blocks and never allocates after setup.
#[derive(Debug, Clone)]
pub struct EventSender {
    tx: SyncSender<TransportEvent>,
    state: Arc<QueueState>,
    capacity: usize,
}

/// Consumer handle owned by the engine worker.
#[derive(Debug)]
pub struct EventReceiver {
    rx: Receiver<TransportEvent>,
    state: Arc<QueueState>,
    capacity: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QueueMetrics {
    pub capacity: usize,
    pub high_water: u64,
    pub pushed: u64,
    pub popped: u64,
    pub overflowed: bool,
}

pub fn bounded_queue(capacity: usize) -> (EventSender, EventReceiver) {
    let (tx, rx) = sync_channel(capacity);
    let state = Arc::new(QueueState {
        overflowed: AtomicBool::new(false),
        high_water: AtomicU64::new(0),
        pushed: AtomicU64::new(0),
        popped: AtomicU64::new(0),
    });
    (
        EventSender {
            tx,
            state: state.clone(),
            capacity,
        },
        EventReceiver {
            rx,
            state,
            capacity,
        },
    )
}

impl EventSender {
    pub fn try_push(&self, ev: TransportEvent) -> Result<()> {
        match self.tx.try_send(ev) {
            Ok(()) => {
                let n = self.state.pushed.fetch_add(1, Ordering::Relaxed) + 1;
                self.state.high_water.fetch_max(n, Ordering::Relaxed);
                Ok(())
            }
            Err(TrySendError::Full(_)) => {
                self.state.overflowed.store(true, Ordering::SeqCst);
                Err(Error::Midi("event queue overflow; resync required".into()))
            }
            Err(TrySendError::Disconnected(_)) => {
                Err(Error::Midi("event queue disconnected".into()))
            }
        }
    }

    pub fn overflowed(&self) -> bool {
        self.state.overflowed.load(Ordering::SeqCst)
    }

    pub fn metrics(&self) -> QueueMetrics {
        QueueMetrics {
            capacity: self.capacity,
            high_water: self.state.high_water.load(Ordering::Relaxed),
            pushed: self.state.pushed.load(Ordering::Relaxed),
            popped: self.state.popped.load(Ordering::Relaxed),
            overflowed: self.state.overflowed.load(Ordering::SeqCst),
        }
    }
}

impl EventReceiver {
    /// Non-blocking drain. Order is the queue order, which transports preserve.
    pub fn drain(&mut self, max: usize) -> Vec<TransportEvent> {
        let mut out = Vec::with_capacity(max.min(256));
        while out.len() < max {
            match self.rx.try_recv() {
                Ok(ev) => {
                    self.state.popped.fetch_add(1, Ordering::Relaxed);
                    out.push(ev);
                }
                Err(_) => break,
            }
        }
        out
    }

    pub fn wait_one(&mut self) -> Option<TransportEvent> {
        self.rx.recv().ok().inspect(|_| {
            self.state.popped.fetch_add(1, Ordering::Relaxed);
        })
    }

    pub fn overflowed(&self) -> bool {
        self.state.overflowed.load(Ordering::SeqCst)
    }

    pub fn metrics(&self) -> QueueMetrics {
        QueueMetrics {
            capacity: self.capacity,
            high_water: self.state.high_water.load(Ordering::Relaxed),
            pushed: self.state.pushed.load(Ordering::Relaxed),
            popped: self.state.popped.load(Ordering::Relaxed),
            overflowed: self.state.overflowed.load(Ordering::SeqCst),
        }
    }
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod tests;

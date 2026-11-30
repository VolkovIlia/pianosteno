//! Bounded transport queue shared by real and simulated MIDI sources.
//!
//! The callback side only enqueues a small copyable event. Overflow sets an
//! explicit fault; the engine must resynchronize instead of silently losing an
//! event. Nothing here performs text or musical interpretation.

use pianosteno_model::{Error, Micros, MidiMessage, Result, Sequence, SourceIdRef};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};

/// Reserved transport identities. Distinct handles keep simultaneous sources
/// from sharing sequence numbers or lifecycle state.
pub const SOURCE_REPLAY: u16 = 0;
pub const SOURCE_ALSA: u16 = 1;
pub const SOURCE_QWERTY: u16 = 2;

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
    fault: Mutex<Option<String>>,
    generation: AtomicU32,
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
        fault: Mutex::new(None),
        generation: AtomicU32::new(0),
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

    /// Latch a hard source fault (disconnect, driver error). The first fault in
    /// a drain cycle wins; the consumer must resynchronize before trusting more
    /// events from this stream.
    pub fn fault(&self, message: impl Into<String>) {
        self.state.generation.fetch_add(1, Ordering::SeqCst);
        let message = message.into();
        if let Ok(mut slot) = self.state.fault.lock() {
            if slot.is_none() {
                *slot = Some(message);
            }
        }
    }

    pub fn generation(&self) -> u32 {
        self.state.generation.load(Ordering::SeqCst)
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

    pub fn reset_overflow(&self) {
        self.state.overflowed.store(false, Ordering::SeqCst);
    }

    /// Take the latched fault, if any. The consumer surfaces it as a recovery
    /// reason before it applies any event from this stream.
    pub fn take_fault(&self) -> Option<String> {
        self.state
            .fault
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
    }

    pub fn generation(&self) -> u32 {
        self.state.generation.load(Ordering::SeqCst)
    }

    /// Discard everything queued. Returns (count, highest sequence seen) so the
    /// caller can set a resynchronization floor.
    pub fn discard_all(&mut self) -> (usize, u64) {
        let mut count = 0usize;
        let mut max_seq = 0u64;
        while let Ok(ev) = self.rx.try_recv() {
            self.state.popped.fetch_add(1, Ordering::Relaxed);
            count += 1;
            max_seq = max_seq.max(ev.seq.0);
        }
        (count, max_seq)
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

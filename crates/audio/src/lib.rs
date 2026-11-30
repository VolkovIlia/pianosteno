//! Local sound for PianoSteno: a bounded command queue, one dedicated render
//! thread, an additive synthesizer and a `dlopen`ed PulseAudio simple backend.
//!
//! Nothing here reads MIDI or decodes text. Audition, metronome and QWERTY
//! sound post [`AudioCommand`]s only, so synthetic sound can never reach the
//! stenographic decoder. When PulseAudio cannot be loaded or opened the handle
//! reports [`AudioStatus::Unavailable`] with the real error; sound is never
//! faked.

pub mod pulse;
mod sequence;
pub mod synth;

use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

pub use synth::Synth;

/// Bound on queued commands. A full queue drops the new sound command; input
/// handling must never block on the audio thread.
pub const COMMAND_QUEUE_CAPACITY: usize = 64;

/// Sound commands accepted by [`AudioHandle::send`].
#[derive(Debug, Clone)]
pub enum AudioCommand {
    NoteOn { pitch: u8, velocity: u8 },
    NoteOff { pitch: u8 },
    AllOff,
    SetVolume(f32),
    PlaySequence { slots: Vec<Vec<u8>>, slot_us: u64 },
    Click { accent: bool },
    Shutdown,
}

/// Truthful state of the sound backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioStatus {
    Ready { backend: String },
    Unavailable { reason: String },
    Stopped,
}

/// Owns the bounded command channel and the render thread.
pub struct AudioHandle {
    tx: SyncSender<AudioCommand>,
    status: Arc<Mutex<AudioStatus>>,
    join: Option<JoinHandle<()>>,
}

impl AudioHandle {
    /// Start the render thread and wait for it to report its real status.
    pub fn start() -> Self {
        let (tx, rx) = sync_channel(COMMAND_QUEUE_CAPACITY);
        let status = Arc::new(Mutex::new(AudioStatus::Stopped));
        let (ready_tx, ready_rx) = sync_channel(1);
        let thread_status = Arc::clone(&status);
        let join = match thread::Builder::new()
            .name("pianosteno-audio".to_string())
            .spawn(move || render_thread(rx, thread_status, ready_tx))
        {
            Ok(handle) => Some(handle),
            Err(error) => {
                set_status(
                    &status,
                    AudioStatus::Unavailable {
                        reason: format!("could not start audio thread: {error}"),
                    },
                );
                None
            }
        };
        if join.is_some() {
            wait_for_start(&status, &ready_rx);
        }
        Self { tx, status, join }
    }

    /// Queue a command without blocking. Returns `false` when the queue is full
    /// or the render thread is gone.
    pub fn send(&self, command: AudioCommand) -> bool {
        enqueue(&self.tx, command)
    }

    /// Current backend state.
    pub fn status(&self) -> AudioStatus {
        lock(&self.status).clone()
    }
}

impl Drop for AudioHandle {
    fn drop(&mut self) {
        let _ = self.tx.send(AudioCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn enqueue(tx: &SyncSender<AudioCommand>, command: AudioCommand) -> bool {
    tx.try_send(command).is_ok()
}

fn wait_for_start(status: &Mutex<AudioStatus>, ready: &Receiver<()>) {
    if ready.recv().is_err() {
        let mut current = lock(status);
        if matches!(*current, AudioStatus::Stopped) {
            *current = AudioStatus::Unavailable {
                reason: "audio thread failed during start-up".to_string(),
            };
        }
    }
}

fn render_thread(
    rx: Receiver<AudioCommand>,
    status: Arc<Mutex<AudioStatus>>,
    ready: SyncSender<()>,
) {
    let backend = match pulse::Backend::open() {
        Ok(backend) => backend,
        Err(reason) => {
            set_status(&status, AudioStatus::Unavailable { reason });
            let _ = ready.send(());
            return;
        }
    };
    let initial = AudioStatus::Ready {
        backend: pulse::BACKEND_LABEL.to_string(),
    };
    set_status(&status, initial);
    let _ = ready.send(());
    run_render_loop(&rx, &status, backend);
}

fn run_render_loop(
    rx: &Receiver<AudioCommand>,
    status: &Mutex<AudioStatus>,
    backend: pulse::Backend,
) {
    let mut synth = Synth::new();
    let mut music = [0.0f32; synth::BLOCK_FRAMES];
    let mut pcm = [0i16; synth::BLOCK_FRAMES];
    let mut bytes = [0u8; synth::BLOCK_FRAMES * 2];
    loop {
        if drain_commands(&mut synth, rx) {
            let _ = backend.drain();
            set_status(status, AudioStatus::Stopped);
            return;
        }
        synth.render(&mut music);
        for (slot, sample) in pcm.iter_mut().zip(music.iter()) {
            *slot = synth::to_i16(*sample);
        }
        for (chunk, sample) in bytes.chunks_exact_mut(2).zip(pcm.iter()) {
            chunk.copy_from_slice(&sample.to_le_bytes());
        }
        if let Err(reason) = backend.write(&bytes) {
            set_status(status, AudioStatus::Unavailable { reason });
            return;
        }
    }
}

/// Apply every queued command. Returns `true` when the thread must stop.
fn drain_commands(synth: &mut Synth, rx: &Receiver<AudioCommand>) -> bool {
    loop {
        match rx.try_recv() {
            Ok(AudioCommand::Shutdown) => return true,
            Ok(command) => synth.handle(&command),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => return true,
        }
    }
}

fn set_status(status: &Mutex<AudioStatus>, next: AudioStatus) {
    *lock(status) = next;
}

fn lock(status: &Mutex<AudioStatus>) -> MutexGuard<'_, AudioStatus> {
    status
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_command_queue_reports_false_without_blocking() {
        let (tx, _rx) = sync_channel(1);
        assert!(enqueue(&tx, AudioCommand::AllOff));
        assert!(!enqueue(
            &tx,
            AudioCommand::NoteOn {
                pitch: 60,
                velocity: 100,
            }
        ));
    }

    #[test]
    fn dropped_render_thread_reports_false() {
        let (tx, rx) = sync_channel(1);
        drop(rx);
        assert!(!enqueue(&tx, AudioCommand::Shutdown));
    }
}

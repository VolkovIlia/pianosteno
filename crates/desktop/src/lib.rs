//! Native egui desktop (Fedora KDE Wayland first). It uses the same in-process
//! MidiSource/engine contracts as the CLI; no synthesized accompaniment and no
//! global keyboard hook.

mod app;
mod keyboard;
mod keys;
mod load;
mod persist;
mod practice;
mod practice_ui;
mod sources;
mod ui;
mod view;
mod worker;

#[cfg(test)]
mod session_sim;

use eframe::egui;
use pianosteno_carrier::{Carrier, CarrierKind};
use pianosteno_editor::{storage::Storage, Document};
use pianosteno_engine::{EngineSnapshot, RejectReason, RuntimeMetrics};
use pianosteno_learning::LearningState;
use pianosteno_midi_io::replay::ReplayCommand;
use pianosteno_midi_io::{QwertySource, TransportEvent};
use pianosteno_model::{Micros, Score, SystemClock};
use pianosteno_stenocode::{Codec, Lexicon};
use std::path::PathBuf;
use std::sync::Arc;
use worker::WorkerHandle;

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 700.0])
            .with_min_inner_size([860.0, 580.0]),
        ..Default::default()
    };
    eframe::run_native(
        "PianoSteno — reference R3 (research prototype)",
        options,
        Box::new(|cc| Ok(Box::new(PianoStenoApp::new(cc)))),
    )
}

struct PianoStenoApp {
    profile: CarrierKind,
    bpm: u16,
    /// Owns the session clock, deadlines and source draining.
    runtime: WorkerHandle,
    snapshot: EngineSnapshot,
    runtime_metrics: RuntimeMetrics,
    clock: Arc<SystemClock>,
    carrier: Carrier,
    codec: Codec,
    doc: Document,
    storage: Option<Storage>,
    learning: LearningState,
    write_queue: crate::persist::WriteQueue,
    storage_error: Option<String>,
    vocabulary_error: Option<String>,
    vocabulary_label: Option<String>,
    input_blocked: bool,
    data_dir: PathBuf,
    session_accepted: u64,
    session_rejected: u64,
    records: Vec<SessionRecord>,
    session_start: Micros,
    generation: u32,
    qwerty: QwertySource,
    qwerty_seq: u64,
    lexicon: Lexicon,
    accepted_digits: String,
    score: Option<Score>,
    status: String,
    recovery: Option<RejectReason>,
    focused_last: bool,
    hints: Vec<String>,
    midi_log: Vec<String>,
    alsa: Option<pianosteno_midi_io::alsa::AlsaSession>,
    port_input: String,
    ports: Vec<String>,
    export_path: String,
    last_cell: Option<u64>,
}

/// One recorded step of the desktop session: a transport event or a semantic
/// command. Exporting both is what makes a recovered run reproducible.
#[derive(Debug, Clone)]
pub(crate) enum SessionRecord {
    Midi(TransportEvent),
    Command {
        t_us: Micros,
        seq: u64,
        command: ReplayCommand,
    },
}

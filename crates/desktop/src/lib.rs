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

use eframe::egui;
use pianosteno_carrier::CarrierKind;
use pianosteno_editor::{storage::Storage, Document};
use pianosteno_engine::{Engine, RejectReason};
use pianosteno_learning::LearningState;
use pianosteno_midi_io::{EventReceiver, QwertySource, TransportEvent};
use pianosteno_model::Score;
use pianosteno_stenocode::Lexicon;
use std::time::Instant;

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
    engine: Engine,
    doc: Document,
    storage: Option<Storage>,
    learning: LearningState,
    session_accepted: u64,
    session_rejected: u64,
    replay_log: Vec<TransportEvent>,
    qwerty: QwertySource,
    start: Instant,
    lexicon: Lexicon,
    accepted_digits: String,
    score: Option<Score>,
    status: String,
    recovery: Option<RejectReason>,
    focused_last: bool,
    hints: Vec<String>,
    midi_log: Vec<String>,
    alsa: Option<pianosteno_midi_io::alsa::AlsaSession>,
    alsa_rx: Option<EventReceiver>,
    port_input: String,
    ports: Vec<String>,
    export_path: String,
    last_cell: Option<u64>,
}

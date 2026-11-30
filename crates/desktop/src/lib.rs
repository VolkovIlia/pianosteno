//! Native egui desktop (Fedora KDE Wayland first). One deterministic engine,
//! one local document, one optional external IME sink. No synthesized
//! accompaniment, no global keyboard hook, no fake metrics.

mod app;
#[doc(hidden)]
pub mod catalog;
mod effects;
mod ime_client;
mod input;
mod lessons;
mod load;
mod persist;
mod plan;
mod practice;
mod practice_metrics;
mod session_ui;
mod settings;
mod sources;
pub mod test_support;
pub mod ui;

#[cfg(test)]
mod session_sim;

use eframe::egui;
use pianosteno_audio::AudioHandle;
use pianosteno_carrier::{Carrier, CarrierKind};
use pianosteno_editor::storage::Storage;
use pianosteno_engine::{EngineSnapshot, RuntimeMetrics};
use pianosteno_learning::LearningState;
use pianosteno_midi_io::QwertySource;
use pianosteno_model::{Micros, Score, SystemClock};
use pianosteno_session_host::HostHandle;
use pianosteno_stenocode::{Codec, Lexicon};
use std::path::PathBuf;
use std::sync::Arc;
use ui::config::UiConfig;
use ui::theme::Theme;
use ui::UiModel;

pub fn run() -> eframe::Result<()> {
    let config = UiConfig::from_process_env();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([config.window.0, config.window.1])
            .with_min_inner_size([ui::config::MIN_WINDOW.0, ui::config::MIN_WINDOW.1])
            .with_title("PianoSteno"),
        ..Default::default()
    };
    eframe::run_native(
        "PianoSteno",
        options,
        Box::new(|cc| Ok(Box::new(PianoStenoApp::new(cc, config)))),
    )
}

pub struct PianoStenoApp {
    pub(crate) profile: CarrierKind,
    /// Owns the session clock, deadlines and source draining.
    pub(crate) runtime: HostHandle,
    pub(crate) snapshot: EngineSnapshot,
    pub(crate) runtime_metrics: RuntimeMetrics,
    pub(crate) clock: Arc<SystemClock>,
    pub(crate) carrier: Carrier,
    pub(crate) codec: Codec,
    pub(crate) lexicon: Lexicon,
    pub(crate) catalog: catalog::Catalog,
    pub(crate) doc: pianosteno_editor::Document,
    pub(crate) storage: Option<Storage>,
    pub(crate) learning: LearningState,
    pub(crate) write_queue: persist::WriteQueue,
    pub(crate) storage_error: Option<String>,
    pub(crate) vocabulary_error: Option<String>,
    pub(crate) vocabulary_label: Option<String>,
    pub(crate) input_blocked: bool,
    pub(crate) data_dir: PathBuf,
    pub(crate) records: Vec<SessionRecord>,
    pub(crate) session_start: Micros,
    pub(crate) generation: u32,
    pub(crate) qwerty: QwertySource,
    pub(crate) qwerty_seq: u64,
    pub(crate) score: Option<Score>,
    pub(crate) recovery: Option<pianosteno_engine::RejectReason>,
    pub(crate) focused_last: bool,
    pub(crate) focus_initialized: bool,
    pub(crate) alsa: Option<pianosteno_midi_io::alsa::AlsaSession>,
    pub(crate) port_input: String,
    pub(crate) ports: Vec<String>,
    pub(crate) midi_log: Vec<String>,
    pub(crate) export_path: String,
    pub(crate) last_cell: Option<u64>,
    pub(crate) ui: UiModel,
    pub(crate) theme: Theme,
    pub(crate) audio: AudioHandle,
    pub(crate) stats: practice_metrics::PracticeStats,
    pub(crate) meta: persist::SessionMeta,
    pub(crate) ime: ime_client::ImeClient,
    pub(crate) config: UiConfig,
}

/// One recorded step of the desktop session: a transport event or a semantic
/// command. Exporting both is what makes a recovered run reproducible.
#[derive(Debug, Clone)]
pub(crate) enum SessionRecord {
    Midi(pianosteno_midi_io::TransportEvent),
    Command {
        t_us: Micros,
        seq: u64,
        command: pianosteno_midi_io::replay::ReplayCommand,
    },
}

//! Application state: construction, effect application and session commands.

use crate::catalog::Catalog;
use crate::load::{engine_config, reference_lexicon, vocabulary_label};
use crate::persist::{init_storage, init_storage_in, RuntimeStorage, SessionMeta};
use crate::settings::Settings;
use crate::ui::config::UiConfig;
use crate::ui::{StatusKind, UiModel};
use crate::{PianoStenoApp, SessionRecord};
use pianosteno_carrier::{Carrier, CarrierKind};
use pianosteno_engine::{Engine, EngineSnapshot, RuntimeMetrics, SessionCommand, SessionRuntime};
use pianosteno_midi_io::replay::ReplayCommand;
use pianosteno_midi_io::{QwertySource, TransportEvent, SOURCE_QWERTY};
use pianosteno_model::{
    Action, Clock, Micros, MidiMessage, Sequence, SourceCaps, SourceIdRef, SystemClock,
};
use pianosteno_session_host::HostHandle;
use pianosteno_stenocode::{Codec, Lexicon};
use std::path::PathBuf;
use std::sync::Arc;

impl PianoStenoApp {
    pub(crate) fn new(_cc: &eframe::CreationContext<'_>, config: UiConfig) -> Self {
        let allow_reference = std::env::var("PIANOSTENO_ALLOW_REFERENCE").as_deref() == Ok("1");
        let loaded = pianosteno_vocabulary::load_vocabulary(|k| std::env::var_os(k));
        let init = init_storage();
        match loaded {
            Ok(v) => {
                let label = vocabulary_label(&v);
                Self::assemble(
                    v.profile,
                    v.bundle.lexicon.clone(),
                    init,
                    config,
                    None,
                    false,
                    Some(label),
                )
            }
            Err(e) => Self::assemble_reference(e, allow_reference, init, config),
        }
        .finish_startup()
    }

    /// Reference-fixture fallback when the production vocabulary is missing.
    fn assemble_reference(
        error: String,
        allow_reference: bool,
        init: RuntimeStorage,
        config: UiConfig,
    ) -> Self {
        let fixtures = pianosteno_vocabulary::resolve_fixtures_dir(|k| std::env::var_os(k));
        if allow_reference {
            let message = format!(
                "FALLBACK: reference fixture lexicon; production vocabulary not loaded ({error})"
            );
            Self::assemble(
                CarrierKind::R3,
                reference_lexicon(&fixtures),
                init,
                config,
                Some(message),
                false,
                None,
            )
        } else {
            Self::assemble(
                CarrierKind::R3,
                reference_lexicon(&fixtures),
                init,
                config,
                Some(format!("production vocabulary not loaded: {error}")),
                true,
                None,
            )
        }
    }

    /// Test seam: the real app, driven without an `eframe::Frame`.
    #[doc(hidden)]
    pub fn new_for_test(_ctx: &egui::Context, lex: Lexicon, data_dir: PathBuf) -> Self {
        let init = init_storage_in(data_dir);
        let config = UiConfig::default();
        Self::assemble(
            CarrierKind::R3,
            lex,
            init,
            config,
            None,
            false,
            Some("test: reference fixture lexicon".into()),
        )
        .finish_startup()
    }

    /// Point the app at its settings file, load it and publish the volume.
    fn finish_startup(mut self) -> Self {
        self.ui.settings_path = Some(self.data_dir.join("settings.json"));
        self.apply_loaded_settings();
        self
    }

    pub(crate) fn apply_loaded_settings(&mut self) {
        let path = self.data_dir.join("settings.json");
        match Settings::load(&path) {
            Ok(mut settings) => {
                if let Some(scale) = self.config.ui_scale {
                    settings.ui_scale = scale;
                }
                if let Some(page) = self.config.start_page {
                    settings.start_page = page;
                }
                self.ui.settings = settings;
                self.ui.page = self.ui.settings.start_page;
                self.resync_engine();
            }
            Err(e) => {
                if path.exists() {
                    self.ui.settings_error = Some(format!("settings: {e}"));
                    self.ui
                        .set_status(StatusKind::Warn, format!("Настройки не прочитаны: {e}"));
                }
            }
        }
        self.ui.settings_path = Some(path);
        if let Some(scale) = self.config.ui_scale {
            self.ui.settings.ui_scale = scale;
        }
        if let Some(page) = self.config.start_page {
            self.ui.page = page;
        }
        self.audio.send(pianosteno_audio::AudioCommand::SetVolume(
            self.ui.settings.volume,
        ));
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble(
        profile: CarrierKind,
        lexicon: Lexicon,
        init: RuntimeStorage,
        config: UiConfig,
        vocabulary_error: Option<String>,
        input_blocked: bool,
        vocabulary_label: Option<String>,
    ) -> Self {
        let clock = Arc::new(SystemClock::new());
        let settings = Settings::default();
        let carrier = Carrier::new(profile);
        let codec = Codec::new(lexicon.clone()).expect("reference lexicon is valid");
        let (runtime, snapshot, session_start) =
            Self::spawn_session(profile, &lexicon, &clock, &settings);
        let export_path = session_export_path(&init.data_dir);
        let catalog = Catalog::from_lexicon(&lexicon);
        let ui = Self::initial_ui(&config, &settings);
        Self::from_parts(AppParts {
            profile,
            runtime,
            snapshot,
            clock,
            carrier,
            codec,
            lexicon,
            catalog,
            init,
            config,
            vocabulary_error,
            input_blocked,
            vocabulary_label,
            settings,
            session_start,
            export_path,
            ui,
        })
    }

    /// Start the engine on the QWERTY source and take its first snapshot.
    fn spawn_session(
        profile: CarrierKind,
        lexicon: &Lexicon,
        clock: &Arc<SystemClock>,
        settings: &Settings,
    ) -> (HostHandle, EngineSnapshot, Micros) {
        let mut engine_config = engine_config(profile, settings.bpm, SOURCE_QWERTY);
        engine_config.timing = settings.timing;
        engine_config.count_in_beats = settings.count_in_beats;
        let mut engine = Engine::new(engine_config.clone(), lexicon.clone())
            .expect("reference lexicon is valid");
        engine.start(clock.now_us(), SourceCaps::qwerty());
        let runtime = SessionRuntime::new(engine, clock.clone(), SourceIdRef(SOURCE_QWERTY));
        let snapshot = runtime.snapshot();
        let runtime = HostHandle::spawn(runtime, None).expect("session worker starts");
        (runtime, snapshot, clock.now_us())
    }

    fn initial_ui(config: &UiConfig, settings: &Settings) -> UiModel {
        let mut ui = UiModel::new_default();
        ui.settings = settings.clone();
        ui.page = config.start_page.unwrap_or(settings.start_page);
        ui.system_source_input = "qwerty".into();
        ui
    }

    fn session_meta(settings: &Settings, session_start: Micros) -> SessionMeta {
        SessionMeta::new(
            SourceIdRef(SOURCE_QWERTY),
            pianosteno_midi_io::SourceKind::Qwerty,
            SourceCaps::qwerty(),
            settings.timing,
            settings.bpm,
            session_start,
            0,
        )
    }

    /// Fill the app from prepared parts. Only field moves live here so no
    /// constructor outgrows the size budget.
    fn from_parts(parts: AppParts) -> Self {
        Self::ready(PianoStenoApp {
            profile: parts.profile,
            runtime: parts.runtime,
            snapshot: parts.snapshot,
            runtime_metrics: RuntimeMetrics::default(),
            clock: parts.clock,
            carrier: parts.carrier,
            codec: parts.codec,
            lexicon: parts.lexicon,
            catalog: parts.catalog,
            doc: parts.init.doc,
            storage: parts.init.storage,
            learning: parts.init.learning,
            write_queue: parts.init.queue,
            storage_error: parts.init.error,
            vocabulary_error: parts.vocabulary_error,
            vocabulary_label: parts.vocabulary_label,
            input_blocked: parts.input_blocked,
            data_dir: parts.init.data_dir.clone(),
            records: Vec::new(),
            session_start: parts.session_start,
            generation: 0,
            qwerty: QwertySource::new(),
            qwerty_seq: 0,
            score: None,
            recovery: None,
            focused_last: true,
            focus_initialized: false,
            alsa: None,
            port_input: String::new(),
            ports: Vec::new(),
            midi_log: Vec::new(),
            export_path: parts.export_path,
            last_cell: None,
            ui: parts.ui,
            theme: crate::ui::theme::Theme::dark(),
            audio: pianosteno_audio::AudioHandle::start(),
            stats: crate::practice_metrics::PracticeStats::default(),
            meta: Self::session_meta(&parts.settings, parts.session_start),
            ime: crate::ime_client::ImeClient::new(),
            config: parts.config,
        })
    }

    /// Publish the starting volume and the ready message.
    fn ready(mut self) -> Self {
        self.audio.send(pianosteno_audio::AudioCommand::SetVolume(
            self.ui.settings.volume,
        ));
        self.ui.set_status(
            StatusKind::Info,
            "Готово. Играйте подсвеченные ноты; текст появляется после полного жеста.",
        );
        self
    }

    pub(crate) fn now(&self) -> Micros {
        self.clock.now_us()
    }

    pub(crate) fn send(&mut self, cmd: SessionCommand) {
        let mapped = match &cmd {
            SessionCommand::Retry => Some(ReplayCommand::Retry),
            SessionCommand::Reset => Some(ReplayCommand::Reset),
            SessionCommand::CancelPending => Some(ReplayCommand::CancelPending),
            SessionCommand::FinishSession => Some(ReplayCommand::FinishSession),
            SessionCommand::SetTempo { bpm } => Some(ReplayCommand::SetTempo { bpm: *bpm }),
            _ => None,
        };
        if let Some(command) = mapped {
            let seq = self.records.len() as u64;
            let t_us = self.now();
            self.records
                .push(SessionRecord::Command { t_us, seq, command });
        }
        if let Err(e) = self.runtime.send(cmd) {
            self.ui
                .set_status(StatusKind::Error, format!("session: {e}"));
        }
    }

    /// Feed one transport event through the worker. The GUI never steps the
    /// engine itself, so musical time does not depend on frame rate.
    pub(crate) fn feed_message(&mut self, now: Micros, msg: MidiMessage) {
        if self.input_blocked {
            self.ui.set_status(
                StatusKind::Error,
                "Ввод заблокирован: production-словарь не загружен.",
            );
            return;
        }
        if self.ui.system_armed {
            return;
        }
        if self.ui.paused {
            return;
        }
        if self.write_queue.is_full() {
            self.ui.set_status(
                StatusKind::Error,
                "Очередь записи заполнена: ввод остановлен, пока запись не восстановится.",
            );
            return;
        }
        let ev = TransportEvent {
            t_us: now,
            seq: Sequence(self.qwerty_seq),
            source: SourceIdRef(SOURCE_QWERTY),
            message: msg,
        };
        self.qwerty_seq += 1;
        self.records.push(SessionRecord::Midi(ev));
        if let Err(e) = self.runtime.send_step(ev) {
            self.ui
                .set_status(StatusKind::Error, format!("session: {e}"));
        }
    }

    pub(crate) fn apply_action(&mut self, action: Action) {
        let recorded = action.clone();
        let is_edit = matches!(
            action,
            Action::UndoToken | Action::DeleteGrapheme | Action::CancelPrefix
        );
        match self.apply_doc(action) {
            Ok(()) => {
                let seq = self.records.len() as u64;
                let t_us = self.now();
                self.records.push(SessionRecord::Command {
                    t_us,
                    seq,
                    command: ReplayCommand::Editor { action: recorded },
                });
                self.ui
                    .set_status(StatusKind::Info, format!("Режим: {:?}", self.doc.mode()));
                if is_edit {
                    self.invalidate_plan_for_edit("Документ изменён.");
                }
            }
            Err(e) => self
                .ui
                .set_status(StatusKind::Error, format!("action: {e}")),
        }
    }

    /// Drain every published update without blocking the frame.
    pub(crate) fn drain_worker(&mut self) {
        for update in self.runtime.poll(64) {
            self.snapshot = update.snapshot;
            if self.snapshot.recovery.is_none() {
                self.recovery = None;
            }
            self.runtime_metrics = update.metrics;
            self.apply_score(
                update.score_reset,
                update.rolled_back_to,
                update.score_delta,
            );
            self.apply(update.effects);
        }
    }

    /// Start a fresh session on `source`, joining the old worker first so two
    /// sources can never drive one engine.
    pub(crate) fn start_session(
        &mut self,
        source: SourceIdRef,
        caps: SourceCaps,
        kind: pianosteno_midi_io::SourceKind,
        rx: Option<pianosteno_midi_io::EventReceiver>,
    ) -> Result<(), String> {
        self.runtime.shutdown();
        let mut config = engine_config(self.profile, self.ui.settings.bpm, source.0);
        config.timing = self.ui.settings.timing;
        config.count_in_beats = self.ui.settings.count_in_beats;
        let mut engine = Engine::new(config, self.lexicon.clone()).map_err(|e| e.to_string())?;
        engine.start(self.now(), caps);
        let runtime = SessionRuntime::new(engine, self.clock.clone(), source);
        self.snapshot = runtime.snapshot();
        self.runtime = HostHandle::spawn(runtime, rx)?;
        self.records.clear();
        self.session_start = self.now();
        self.generation += 1;
        self.score = None;
        self.last_cell = None;
        self.recovery = None;
        self.qwerty_seq = 0;
        self.ui.plan = None;
        self.ui.plan_digits.clear();
        self.ui.off_plan = false;
        self.stats = crate::practice_metrics::PracticeStats::default();
        self.meta = SessionMeta::new(
            source,
            kind,
            caps,
            self.ui.settings.timing,
            self.ui.settings.bpm,
            self.session_start,
            self.generation,
        );
        Ok(())
    }
}

/// Prepared inputs for [`PianoStenoApp::from_parts`]: everything that needs
/// a live clock, engine or storage before the app struct can be filled.
struct AppParts {
    profile: CarrierKind,
    runtime: HostHandle,
    snapshot: EngineSnapshot,
    clock: Arc<SystemClock>,
    carrier: Carrier,
    codec: Codec,
    lexicon: Lexicon,
    catalog: Catalog,
    init: RuntimeStorage,
    config: UiConfig,
    vocabulary_error: Option<String>,
    input_blocked: bool,
    vocabulary_label: Option<String>,
    settings: Settings,
    session_start: Micros,
    export_path: String,
    ui: UiModel,
}

fn session_export_path(data_dir: &std::path::Path) -> String {
    data_dir
        .join("exports/desktop-session.mid")
        .display()
        .to_string()
}

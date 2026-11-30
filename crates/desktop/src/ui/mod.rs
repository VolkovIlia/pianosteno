//! Native UI root: page model, status, layout and the headless-testable entry.

pub mod config;
pub mod keyboard;
pub mod labels;
pub mod notation;
pub mod pages;
pub mod shell;
pub mod theme;
pub mod widgets;

use crate::catalog::CatalogEntry;
use crate::plan::Plan;
use crate::settings::Settings;
use crate::PianoStenoApp;
use eframe::egui;
use pianosteno_engine::CellObservation;
use shell::Page;
use std::path::PathBuf;
use theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Warn,
    Error,
}

impl StatusKind {
    pub fn label(self) -> &'static str {
        match self {
            StatusKind::Info => "Сведения",
            StatusKind::Warn => "Внимание",
            StatusKind::Error => "Ошибка",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusMessage {
    pub kind: StatusKind,
    pub text: String,
}

impl Default for StatusMessage {
    fn default() -> Self {
        Self {
            kind: StatusKind::Info,
            text: String::new(),
        }
    }
}

pub struct UiModel {
    pub page: Page,
    pub status: StatusMessage,
    pub settings: Settings,
    pub settings_path: Option<PathBuf>,
    pub settings_error: Option<String>,
    pub show_help: bool,
    pub paused: bool,
    pub system_armed: bool,
    pub plan: Option<Plan>,
    pub plan_digits: String,
    pub off_plan: bool,
    pub lesson: usize,
    pub catalog_query: String,
    pub catalog_hits: Vec<CatalogEntry>,
    catalog_cache: String,
    pub dict_query: String,
    pub dict_hits: Vec<CatalogEntry>,
    dict_cache: String,
    pub dict_selected: Option<CatalogEntry>,
    pub transcript_target: String,
    pub transcript_started: Option<String>,
    pub last_observed: Option<CellObservation>,
    pub metronome_beat: u32,
    pub metronome_last: f64,
    pub confirm_reset_learning: bool,
    pub confirm_clear_document: bool,
    pub system_source_input: String,
}

impl UiModel {
    pub fn new_default() -> Self {
        Self {
            page: Page::Learn,
            status: StatusMessage::default(),
            settings: Settings::default(),
            settings_path: None,
            settings_error: None,
            show_help: false,
            paused: false,
            system_armed: false,
            plan: None,
            plan_digits: String::new(),
            off_plan: false,
            lesson: 0,
            catalog_query: String::new(),
            catalog_hits: Vec::new(),
            catalog_cache: String::new(),
            dict_query: String::new(),
            dict_hits: Vec::new(),
            dict_cache: String::new(),
            dict_selected: None,
            transcript_target: String::new(),
            transcript_started: None,
            last_observed: None,
            metronome_beat: 0,
            metronome_last: 0.0,
            confirm_reset_learning: false,
            confirm_clear_document: false,
            system_source_input: "qwerty".into(),
        }
    }

    pub fn set_status(&mut self, kind: StatusKind, text: impl Into<String>) {
        self.status = StatusMessage {
            kind,
            text: text.into(),
        };
    }

    pub fn save_settings(&mut self) {
        let Some(path) = self.settings_path.clone() else {
            return;
        };
        match self.settings.save(&path) {
            Ok(()) => self.settings_error = None,
            Err(e) => self.settings_error = Some(format!("настройки не сохранены: {e}")),
        }
    }

    pub fn refresh_search(&mut self, catalog: &crate::catalog::Catalog, dictionary: bool) {
        if dictionary {
            if self.dict_cache != self.dict_query {
                self.dict_hits = catalog
                    .search(&self.dict_query, 40)
                    .into_iter()
                    .cloned()
                    .collect();
                self.dict_cache = self.dict_query.clone();
            }
        } else if self.catalog_cache != self.catalog_query {
            self.catalog_hits = catalog
                .search(&self.catalog_query, 12)
                .into_iter()
                .cloned()
                .collect();
            self.catalog_cache = self.catalog_query.clone();
        }
    }
}

impl PianoStenoApp {
    #[doc(hidden)]
    pub fn run_ui_root(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.theme = Theme::for_setting(self.ui.settings.high_contrast);
        self.theme.apply(&ctx);
        self.theme.publish(&ctx);
        if (ctx.zoom_factor() - self.ui.settings.ui_scale).abs() > 0.001 {
            ctx.set_zoom_factor(self.ui.settings.ui_scale);
        }
        ctx.all_styles_mut(|s| {
            s.animation_time = if self.ui.settings.reduced_motion {
                0.0
            } else {
                0.12
            };
        });

        self.handle_keys(&ctx);
        self.drain_worker();
        self.metronome_tick(&ctx);

        let wide = ui.available_width() >= 870.0;
        self.top_bar(ui, !wide);
        if wide {
            let width = if ui.available_width() >= 1100.0 {
                shell::SIDEBAR_WIDE
            } else {
                shell::SIDEBAR_NARROW
            };
            self.sidebar(ui, width);
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                self.page_body(ui);
                ui.add_space(16.0);
            });
        self.help_modal(&ctx);
    }

    fn page_body(&mut self, ui: &mut egui::Ui) {
        match self.ui.page {
            Page::Learn => self.page_learn(ui),
            Page::Write => self.page_write(ui),
            Page::Transcribe => self.page_transcribe(ui),
            Page::Dictionary => self.page_dictionary(ui),
            Page::Progress => self.page_progress(ui),
            Page::System => self.page_system(ui),
            Page::Settings => self.page_settings(ui),
        }
    }

    pub(crate) fn settings_now(&self) -> &Settings {
        &self.ui.settings
    }

    fn metronome_tick(&mut self, ctx: &egui::Context) {
        if !self.ui.settings.metronome || !self.ui.settings.sound || self.ui.paused {
            return;
        }
        let now = ctx.input(|i| i.time);
        let interval = 60.0 / self.ui.settings.bpm.max(1) as f64;
        if now - self.ui.metronome_last >= interval {
            self.ui.metronome_last = now;
            self.ui.metronome_beat = self.ui.metronome_beat.wrapping_add(1);
            let accent = self.ui.metronome_beat % 3 == 1;
            self.audio
                .send(pianosteno_audio::AudioCommand::Click { accent });
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(interval));
        }
    }
}

impl eframe::App for PianoStenoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.run_ui_root(ui);
    }

    /// The window surface is opaque: no wallpaper may show through unused
    /// layout space.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = Theme::for_setting(self.ui.settings.high_contrast).bg;
        [
            c.r() as f32 / 255.0,
            c.g() as f32 / 255.0,
            c.b() as f32 / 255.0,
            1.0,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_text_and_kind_are_one_unit() {
        let mut m = UiModel::new_default();
        m.set_status(StatusKind::Error, "сбой");
        assert_eq!(m.status.kind, StatusKind::Error);
        assert_eq!(m.status.text, "сбой");
    }
}

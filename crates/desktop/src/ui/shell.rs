//! Page inventory, sidebar/top bar and responsive shell.

use super::widgets::{eyebrow as eyebrow_label, pill};
use crate::PianoStenoApp;
use eframe::egui::{self, Align, Layout, RichText};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Page {
    #[default]
    Learn,
    Write,
    Transcribe,
    Dictionary,
    Progress,
    System,
    Settings,
}

pub const SIDEBAR_WIDE: f32 = 216.0;
pub const SIDEBAR_NARROW: f32 = 188.0;

impl Page {
    pub const ALL: &'static [Page] = &[
        Page::Learn,
        Page::Write,
        Page::Transcribe,
        Page::Dictionary,
        Page::Progress,
        Page::System,
        Page::Settings,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Page::Learn => "learn",
            Page::Write => "write",
            Page::Transcribe => "transcribe",
            Page::Dictionary => "dictionary",
            Page::Progress => "progress",
            Page::System => "system",
            Page::Settings => "settings",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|p| p.id() == id)
    }

    pub fn nav_label(self) -> &'static str {
        match self {
            Page::Learn => "Обучение",
            Page::Write => "Свободное письмо",
            Page::Transcribe => "Транскрипция",
            Page::Dictionary => "Словарь",
            Page::Progress => "Прогресс",
            Page::System => "Системный ввод",
            Page::Settings => "Настройки",
        }
    }

    pub fn eyebrow(self) -> &'static str {
        match self {
            Page::Learn => "Урок 01 / основы",
            Page::Write => "Свободное письмо",
            Page::Transcribe => "Текст → партитура",
            Page::Dictionary => "Справочник жестов",
            Page::Progress => "Результаты симуляции",
            Page::System => "Внешние приложения",
            Page::Settings => "Локальные настройки",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Page::Learn => "Первые слова",
            Page::Write => "Пишите музыкой",
            Page::Transcribe => "Транскрипция",
            Page::Dictionary => "Музыкальный словарь",
            Page::Progress => "Ваш прогресс",
            Page::System => "Системный ввод",
            Page::Settings => "Настройки",
        }
    }

    pub fn plays(self) -> bool {
        matches!(self, Page::Learn | Page::Write | Page::Transcribe)
    }
}

impl PianoStenoApp {
    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui, width: f32) {
        let theme = self.theme;
        egui::Panel::left("sidebar")
            .resizable(false)
            .exact_size(width)
            .frame(
                egui::Frame::new()
                    .fill(theme.side)
                    .inner_margin(egui::Margin::symmetric(12, 14)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(theme.accent)
                        .corner_radius(10)
                        .inner_margin(egui::Margin::symmetric(9, 4))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Ⅱ")
                                    .size(20.0)
                                    .strong()
                                    .color(theme.accent_ink),
                            );
                        });
                    ui.vertical(|ui| {
                        ui.label(RichText::new("PianoSteno").size(16.0).strong());
                        ui.label(
                            RichText::new("Music as language")
                                .size(11.0)
                                .color(theme.muted),
                        );
                    });
                });
                ui.add_space(14.0);
                for page in Page::ALL {
                    self.nav_row(ui, *page);
                    ui.add_space(2.0);
                }
                ui.add_space(10.0);
                super::widgets::divider(ui);
                super::widgets::small(
                    ui,
                    "Симулятор QWERTY. Не является измерением техники, ритма или силы нажатия.",
                );
            });
    }

    fn nav_row(&mut self, ui: &mut egui::Ui, page: Page) {
        let theme = self.theme;
        let active = self.ui.page == page;
        let fill = if active {
            theme.nav_active
        } else {
            egui::Color32::TRANSPARENT
        };
        let text_color = if active { theme.text } else { theme.muted };
        let response = egui::Frame::new()
            .fill(fill)
            .stroke(egui::Stroke::new(
                if active { 1.0 } else { 0.0 },
                theme.accent,
            ))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(RichText::new(page.nav_label()).size(13.5).color(text_color))
                        .selectable(false),
                );
            })
            .response
            .interact(egui::Sense::click());
        if response.clicked() || activates_focused(ui, &response) {
            self.set_page(page);
        }
        if active {
            let r = response.rect;
            ui.painter().rect_filled(
                egui::Rect::from_min_size(r.left_top(), egui::vec2(3.0, r.height())),
                2.0,
                theme.accent,
            );
        }
    }

    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui, compact_nav: bool) {
        let theme = self.theme;
        egui::Panel::top("topbar")
            .frame(
                egui::Frame::new()
                    .fill(theme.bg)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| {
                let wide_header = ui.available_width() >= 820.0;
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        eyebrow_label(ui, self.ui.page.eyebrow());
                        ui.label(RichText::new(self.ui.page.title()).size(28.0).strong());
                    });
                    if wide_header {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            self.header_pills(ui);
                        });
                    }
                });
                if !wide_header {
                    ui.horizontal_wrapped(|ui| self.header_pills(ui));
                }
                if compact_nav {
                    self.compact_nav(ui);
                }
                self.top_bar_notices(ui);
                self.status_banner(ui);
            });
    }

    fn compact_nav(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme;
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for page in Page::ALL {
                let active = self.ui.page == *page;
                let label = RichText::new(page.nav_label()).size(12.5).color(if active {
                    theme.text
                } else {
                    theme.muted
                });
                if ui.selectable_label(active, label).clicked() {
                    self.set_page(*page);
                }
            }
        });
    }

    fn top_bar_notices(&self, ui: &mut egui::Ui) {
        if let Some(error) = &self.vocabulary_error {
            super::widgets::notice(ui, super::widgets::NoticeKind::Warn, error);
        }
        if let Some(error) = &self.storage_error {
            super::widgets::notice(
                ui,
                super::widgets::NoticeKind::Error,
                &format!("Хранилище: {error}"),
            );
        }
    }

    fn status_banner(&self, ui: &mut egui::Ui) {
        let theme = self.theme;
        let color = match self.ui.status.kind {
            super::StatusKind::Info => theme.accent,
            super::StatusKind::Warn => theme.warn,
            super::StatusKind::Error => theme.err,
        };
        egui::Frame::new()
            .fill(color.gamma_multiply(0.10))
            .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.6)))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.ui.status.kind.label())
                            .size(11.0)
                            .color(color),
                    );
                    ui.label(RichText::new(&self.ui.status.text).size(13.0));
                });
            });
    }

    pub(crate) fn help_modal(&mut self, ctx: &egui::Context) {
        if !self.ui.show_help {
            return;
        }
        let theme = self.theme;
        egui::Window::new("Как сыграть ячейку")
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    "Нижний ряд Z S X D C V G B H N J M — до третьей октавы и выше. \
                     Верхний Q 2 W 3 E R 5 T 6 Y 7 U — следующая октава. На каждом шаге \
                     нажмите все подсвеченные клавиши и отпустите их. Если два звука, \
                     удерживайте первый до нажатия второго. Можно нажимать мышью для \
                     одиночных нот; аккорды — клавиатурой или мультитачем.",
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Этот пошаговый режим проверяет набор атак, но не ритм, длительность, \
                         силу нажатия или аппликатуру. Пальцы — предложение, не наблюдение.",
                    )
                    .color(theme.muted),
                );
                ui.add_space(10.0);
                if ui.button("Закрыть (Esc)").clicked() {
                    self.ui.show_help = false;
                }
            });
    }

    fn header_pills(&mut self, ui: &mut egui::Ui) {
        if ui.button("Как играть").clicked() {
            self.ui.show_help = true;
        }
        pill(ui, "R3 reference");
        pill(ui, &self.timing_label());
        pill(ui, &self.source_label());
        pill(ui, &format!("фаза {}", self.snapshot.phase));
    }

    fn timing_label(&self) -> String {
        match self.ui.settings.timing {
            pianosteno_model::TimingMode::Strict => {
                format!("строго · {} bpm", self.ui.settings.bpm)
            }
            pianosteno_model::TimingMode::Elastic => {
                format!("эластично · {} bpm", self.ui.settings.bpm)
            }
        }
    }

    fn source_label(&self) -> String {
        if self.ui.system_armed {
            "системный ввод".into()
        } else if self.alsa.is_some() {
            "ALSA".into()
        } else {
            "QWERTY (симулятор)".into()
        }
    }

    pub(crate) fn set_page(&mut self, page: Page) {
        if page == self.ui.page {
            return;
        }
        if !self.qwerty.held_pitches().is_empty() {
            self.release_all_held("");
        }
        if !self.snapshot.pending.is_empty()
            && self.snapshot.state != pianosteno_engine::EngineState::Finished
        {
            self.send(pianosteno_engine::SessionCommand::CancelPending);
            self.ui.set_status(
                super::StatusKind::Info,
                "Незавершённый токен отменён; текст сохранён.",
            );
        }
        self.audio.send(pianosteno_audio::AudioCommand::AllOff);
        self.ui.page = page;
        self.ui.save_settings();
        self.ui.set_status(
            super::StatusKind::Info,
            format!("Страница: {}", page.title()),
        );
    }
}

/// A nav row is a clickable frame; give it the keyboard activation that
/// `egui::Button` would provide, so Tab + Enter/Space reaches every page.
fn activates_focused(ui: &egui::Ui, response: &egui::Response) -> bool {
    response.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
}

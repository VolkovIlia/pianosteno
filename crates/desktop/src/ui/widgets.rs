//! Shared widgets. Every color and spacing value comes from `Theme`; pages do
//! not paint their own conventions.

use super::theme::Theme;
use eframe::egui::{self, RichText, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Warn,
    Error,
}

impl NoticeKind {
    pub fn label(self) -> &'static str {
        match self {
            NoticeKind::Info => "Сведения",
            NoticeKind::Warn => "Внимание",
            NoticeKind::Error => "Ошибка",
        }
    }
}

pub fn panel<R>(ui: &mut egui::Ui, title: Option<&str>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let theme = Theme::current(ui.ctx());
    egui::Frame::new()
        .fill(theme.panel)
        .stroke(Stroke::new(1.0, theme.line))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            if let Some(t) = title {
                ui.label(RichText::new(t).size(17.0).strong().color(theme.text));
                ui.add_space(2.0);
            }
            add(ui)
        })
        .inner
}

pub fn eyebrow(ui: &mut egui::Ui, text: &str) {
    let theme = Theme::current(ui.ctx());
    ui.label(
        RichText::new(text.to_uppercase())
            .size(11.0)
            .color(theme.muted),
    );
}

pub fn pill(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let theme = Theme::current(ui.ctx());
    egui::Frame::new()
        .fill(theme.raised)
        .stroke(Stroke::new(1.0, theme.line))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(theme.muted));
        })
        .response
}

pub fn stat_row(ui: &mut egui::Ui, label: &str, value: &str) {
    let theme = Theme::current(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.0).color(theme.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).size(14.0).strong());
        });
    });
}

/// Six step boxes; `active` is the slot being played, smaller slots are done.
pub fn beat_track(ui: &mut egui::Ui, active: Option<u32>) -> egui::Response {
    let theme = Theme::current(ui.ctx());
    let labels = ["1", "и", "2", "и", "3", "и"];
    ui.horizontal(|ui| {
        for (i, label) in labels.iter().enumerate() {
            let done = active.is_some_and(|a| (i as u32) < a);
            let is_active = active == Some(i as u32);
            let fill = if is_active {
                theme.accent.gamma_multiply(0.3)
            } else if done {
                theme.raised
            } else {
                theme.panel
            };
            let stroke = if is_active {
                Stroke::new(1.5, theme.accent)
            } else {
                Stroke::new(1.0, theme.line)
            };
            egui::Frame::new()
                .fill(fill)
                .stroke(stroke)
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("{label}{}", if done { " ✓" } else { "" }))
                            .size(12.0)
                            .color(if is_active { theme.text } else { theme.muted }),
                    );
                });
        }
    })
    .response
}

/// Two-column choice grid. Returns the clicked index; never mutates text.
pub fn choice_grid(
    ui: &mut egui::Ui,
    id: &str,
    entries: &[(String, String)],
    selected: Option<usize>,
    max: usize,
) -> Option<usize> {
    let theme = Theme::current(ui.ctx());
    let mut clicked = None;
    egui::Grid::new(id)
        .num_columns(2)
        .spacing(Vec2::new(6.0, 6.0))
        .show(ui, |ui| {
            for (i, (title, sub)) in entries.iter().take(max).enumerate() {
                let is_selected = selected == Some(i);
                let fill = if is_selected {
                    theme.accent.gamma_multiply(0.22)
                } else {
                    theme.raised
                };
                let resp = egui::Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(
                        1.0,
                        if is_selected {
                            theme.accent
                        } else {
                            theme.line
                        },
                    ))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(9, 6))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(title).size(13.0).strong());
                            ui.label(RichText::new(sub).size(11.0).color(theme.muted));
                        });
                    })
                    .response
                    .interact(egui::Sense::click());
                if resp.clicked() {
                    clicked = Some(i);
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    clicked
}

/// One-line search with an explicit action button. Returns true on action.
pub fn search_line(
    ui: &mut egui::Ui,
    id: &str,
    query: &mut String,
    placeholder: &str,
    button: &str,
    enabled: bool,
) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(query)
                .id_salt(id)
                .hint_text(placeholder)
                .desired_width(f32::INFINITY),
        );
        ui.add_enabled_ui(enabled, |ui| {
            clicked = ui.button(button).clicked();
        });
    });
    if !enabled {
        ui.label(
            RichText::new("недоступно: сначала завершите текущий жест")
                .size(11.0)
                .color(Theme::current(ui.ctx()).muted),
        );
    }
    clicked
}

pub fn metric_tile(ui: &mut egui::Ui, label: &str, value: &str, note: &str) {
    let theme = Theme::current(ui.ctx());
    egui::Frame::new()
        .fill(theme.raised)
        .stroke(Stroke::new(1.0, theme.line))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(label).size(11.0).color(theme.muted));
                ui.label(RichText::new(value).size(22.0).strong());
                ui.label(RichText::new(note).size(11.0).color(theme.muted));
            });
        });
}

pub fn notice(ui: &mut egui::Ui, kind: NoticeKind, text: &str) {
    let theme = Theme::current(ui.ctx());
    let color = match kind {
        NoticeKind::Info => theme.accent,
        NoticeKind::Warn => theme.warn,
        NoticeKind::Error => theme.err,
    };
    egui::Frame::new()
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.7)))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{}: {text}", kind.label()))
                    .size(13.0)
                    .color(color),
            );
        });
}

/// A bordered mock of a foreign application window. This is explicitly a
/// preview surface, never a real editor: nothing here receives external text.
pub fn focus_window(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    body: &str,
    armed: bool,
) -> egui::Response {
    let theme = Theme::current(ui.ctx());
    egui::Frame::new()
        .fill(theme.bg)
        .stroke(Stroke::new(
            if armed { 1.5 } else { 1.0 },
            if armed { theme.accent } else { theme.line },
        ))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).size(14.0).strong());
                    ui.label(RichText::new(subtitle).size(11.0).color(theme.muted));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    pill(
                        ui,
                        if armed {
                            "ввод разрешён"
                        } else {
                            "ввод остановлен"
                        },
                    );
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(if body.is_empty() { "—" } else { body })
                    .size(14.0)
                    .color(theme.text),
            );
        })
        .response
}

pub fn divider(ui: &mut egui::Ui) {
    let theme = Theme::current(ui.ctx());
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme.line);
}

pub fn small(ui: &mut egui::Ui, text: &str) {
    let theme = Theme::current(ui.ctx());
    ui.label(RichText::new(text).size(11.5).color(theme.muted));
}

pub fn tiled_metrics(ui: &mut egui::Ui, tiles: &[(&str, String, &str)]) {
    ui.horizontal_wrapped(|ui| {
        for (label, value, note) in tiles {
            metric_tile(ui, label, value, note);
        }
    });
}

//! Write page: exact document, prepared-gesture search, and the instrument.

use crate::settings::HintLevel;
use crate::ui::labels::literal_display;
use crate::ui::widgets::{
    choice_grid, divider, eyebrow, notice, panel, pill, search_line, small, stat_row, NoticeKind,
};
use crate::ui::{StatusKind, Theme};
use crate::PianoStenoApp;
use eframe::egui;
use pianosteno_model::Action;

impl PianoStenoApp {
    pub(crate) fn page_write(&mut self, ui: &mut egui::Ui) {
        if ui.available_width() < 900.0 {
            self.document_panel(ui);
            ui.add_space(8.0);
            self.instrument_panel(ui);
            ui.add_space(8.0);
            self.gesture_search_panel(ui);
            ui.add_space(8.0);
            self.write_feedback_panel(ui);
            return;
        }
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                self.document_panel(ui);
                ui.add_space(8.0);
                self.instrument_panel(ui);
            });
            cols[1].vertical(|ui| {
                self.gesture_search_panel(ui);
                ui.add_space(8.0);
                self.write_feedback_panel(ui);
            });
        });
    }

    fn document_panel(&mut self, ui: &mut egui::Ui) {
        let theme = Theme::current(ui.ctx());
        panel(ui, None, |ui| {
            ui.label(egui::RichText::new("Ваш документ").size(17.0).strong());
            let can_copy = !self.doc.text().is_empty();
            let can_undo = self.doc.undo_depth() > 0 && !self.pending_token();
            self.document_toolbar(ui, can_copy, can_undo);
            divider(ui);
            self.document_body(ui, &theme);
            ui.add_space(4.0);
            self.document_mode_row(ui);
            self.document_export_row(ui);
        });
    }

    fn document_toolbar(&mut self, ui: &mut egui::Ui, can_copy: bool, can_undo: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(can_copy, |ui| {
                if ui.button("Копировать").clicked() {
                    ui.ctx().copy_text(self.doc.text().to_string());
                    self.ui.set_status(StatusKind::Info, "Текст скопирован.");
                }
            });
            ui.add_enabled_ui(can_undo, |ui| {
                if ui.button("Отменить слово").clicked() {
                    self.apply_action(Action::UndoToken);
                    self.invalidate_plan_for_edit("Слово отменено.");
                }
            });
            if !can_undo {
                small(ui, "отмена недоступна: нет слов или жест не завершён");
            }
        });
    }

    fn document_body(&self, ui: &mut egui::Ui, theme: &Theme) {
        egui::Frame::new()
            .fill(theme.bg)
            .stroke(egui::Stroke::new(1.0, theme.line))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_min_height(120.0);
                ui.horizontal_wrapped(|ui| {
                    let text = self.doc.text();
                    if text.is_empty() {
                        ui.label(
                            egui::RichText::new("Документ пуст. Сыграйте жест.")
                                .size(14.0)
                                .color(theme.muted),
                        );
                    } else {
                        ui.label(egui::RichText::new(text).size(15.0).monospace());
                    }
                    ui.label(egui::RichText::new("▏").size(15.0).color(theme.accent));
                });
            });
    }

    fn document_mode_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            small(
                ui,
                &format!(
                    "ревизия {} · глубина отмены {} · режим {} · литерал {}",
                    self.doc.revision(),
                    self.doc.undo_depth(),
                    match self.doc.mode() {
                        pianosteno_model::EntryMode::Exact => "точный",
                        pianosteno_model::EntryMode::Formatted => "форматированный",
                    },
                    if self.doc.literal_mode() {
                        "вкл"
                    } else {
                        "выкл"
                    }
                ),
            );
            if ui.button("Точный").clicked() {
                self.apply_action(Action::SetMode {
                    mode: pianosteno_model::EntryMode::Exact,
                });
            }
            if ui.button("Форматированный").clicked() {
                self.apply_action(Action::SetMode {
                    mode: pianosteno_model::EntryMode::Formatted,
                });
            }
            if ui.button("Литерал").clicked() {
                self.apply_action(Action::ToggleLiteralMode);
            }
        });
    }

    fn document_export_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Сохранить текст").clicked() {
                self.save_text();
                self.ui
                    .set_status(StatusKind::Info, "Текст сохранён в data-каталог.");
            }
            if ui.button("Экспорт replay").clicked() {
                self.export_replay();
            }
            if ui.button("Экспорт MIDI").clicked() {
                self.export_midi();
            }
            small(ui, "Текст вставляет только движок; мышь и поиск не пишут.");
        });
    }

    fn gesture_search_panel(&mut self, ui: &mut egui::Ui) {
        let theme = Theme::current(ui.ctx());
        panel(
            ui,
            Some("Слово, морфема или знак"),
            |ui| {
                let pending = self.pending_token();
                let mut query = std::mem::take(&mut self.ui.catalog_query);
                let enabled = !pending && !query.trim().is_empty();
                let clicked = search_line(
                    ui,
                    "catalog-query",
                    &mut query,
                    "Например: знаю, запятая (,)",
                    "Подготовить текст",
                    enabled,
                );
                self.ui.catalog_query = query;
                if clicked && !pending {
                    let text = self.ui.catalog_query.trim().to_string();
                    self.prepare_text_plan(&text);
                }
                self.ui.refresh_search(&self.catalog, false);
                self.gesture_grid(ui, pending);
                small(ui, "Пробел вводится отдельным жестом: «Пробел» в словаре.");
                if self.ui.settings.hint_level == HintLevel::Off {
                    small(ui, "Подсказки отключены в настройках.");
                }
                if self.ui.off_plan {
                    notice(
                        ui,
                        NoticeKind::Warn,
                        "Сыграно другое; текст не исправляется автоматически.",
                    );
                }
                ui.label(
                    egui::RichText::new("Поиск только подготавливает подсказку.")
                        .size(11.0)
                        .color(theme.muted),
                );
            },
        );
    }

    fn gesture_grid(&mut self, ui: &mut egui::Ui, pending: bool) {
        let entries: Vec<(String, String)> = self
            .ui
            .catalog_hits
            .clone()
            .into_iter()
            .map(|e| {
                (
                    literal_display(&e.literal),
                    format!("{} · {:?} · ур. {}", e.code, e.kind, e.level),
                )
            })
            .collect();
        let selected = None;
        if let Some(i) = choice_grid(ui, "catalog-grid", &entries, selected, 12) {
            let entry = self.ui.catalog_hits[i].clone();
            if pending {
                self.ui
                    .set_status(StatusKind::Warn, "Сначала завершите текущий жест.");
            } else {
                self.prepare_entry_plan(&entry);
            }
        }
    }

    fn write_feedback_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Обратная связь"), |ui| {
            stat_row(
                ui,
                "Принято ячеек",
                &self.snapshot.accepted_cells.to_string(),
            );
            stat_row(
                ui,
                "Отклонено ячеек",
                &self.snapshot.rejected_cells.to_string(),
            );
            stat_row(
                ui,
                "Текстовых действий",
                &self.snapshot.text_actions.to_string(),
            );
            stat_row(
                ui,
                "Очередь записи",
                &if self.write_queue.pending.is_empty() {
                    "пуста".into()
                } else {
                    format!("{} ревизий", self.write_queue.pending.len())
                },
            );
            divider(ui);
            eyebrow(ui, "текущий жест");
            ui.label(
                egui::RichText::new(
                    self.ui
                        .plan
                        .as_ref()
                        .map(|p| literal_display(&p.text))
                        .unwrap_or_else(|| "Выберите слово, символ или фразу".into()),
                )
                .size(14.0),
            );
            if let Some((done, total, _)) = self.plan_progress() {
                pill(ui, &format!("{done} / {total} ячеек"));
            }
        });
    }
}

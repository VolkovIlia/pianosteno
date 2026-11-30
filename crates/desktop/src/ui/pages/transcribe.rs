//! Transcribe page: arbitrary text becomes an exact plan; the user plays every
//! cell. The target is never performed automatically.

use crate::ui::widgets::{divider, notice, panel, small, stat_row, NoticeKind};
use crate::ui::{StatusKind, Theme};
use crate::PianoStenoApp;
use eframe::egui;

impl PianoStenoApp {
    pub(crate) fn page_transcribe(&mut self, ui: &mut egui::Ui) {
        if ui.available_width() < 900.0 {
            self.transcript_panel(ui);
            ui.add_space(8.0);
            self.instrument_panel(ui);
            ui.add_space(8.0);
            self.transcript_progress_panel(ui);
            return;
        }
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                self.transcript_panel(ui);
                ui.add_space(8.0);
                self.instrument_panel(ui);
            });
            cols[1].vertical(|ui| {
                self.transcript_progress_panel(ui);
            });
        });
    }

    fn transcript_panel(&mut self, ui: &mut egui::Ui) {
        let theme = Theme::current(ui.ctx());
        panel(ui, Some("Текст → партитура"), |ui| {
            let pending = self.pending_token();
            let mut target = std::mem::take(&mut self.ui.transcript_target);
            ui.add(
                egui::TextEdit::multiline(&mut target)
                    .id_salt("transcribe-target")
                    .hint_text("Введите текст для точной стенографической записи")
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
            self.ui.transcript_target = target;
            let dirty = self
                .ui
                .transcript_started
                .as_ref()
                .is_some_and(|started| started != &self.ui.transcript_target);
            self.transcript_prepare_row(ui, pending, dirty);
            divider(ui);
            small(
                ui,
                "План строится из выбранного словаря и Unicode-резерва F1; текст не исправляется.",
            );
            small(
                ui,
                "Каждую ячейку играет пользователь. Автоматического исполнения нет.",
            );
            if self.ui.plan.is_none() {
                ui.label(
                    egui::RichText::new("Партитура не подготовлена.")
                        .size(13.0)
                        .color(theme.muted),
                );
            }
        });
    }

    fn transcript_prepare_row(&mut self, ui: &mut egui::Ui, pending: bool, dirty: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(
                !pending && !self.ui.transcript_target.trim().is_empty(),
                |ui| {
                    if ui.button("Подготовить партитуру").clicked() {
                        let text = self.ui.transcript_target.clone();
                        if self.prepare_text_plan(&text) {
                            self.ui.transcript_started = Some(text);
                        }
                    }
                },
            );
            if pending {
                small(ui, "недоступно: сначала завершите текущий жест");
            }
            if dirty {
                notice(
                    ui,
                    NoticeKind::Warn,
                    "Цель изменена; старый план остаётся до повторной подготовки.",
                );
            }
        });
    }

    fn transcript_progress_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Целевой текст"), |ui| {
            let theme = Theme::current(ui.ctx());
            let text = self
                .ui
                .plan
                .as_ref()
                .map(|p| p.text.clone())
                .unwrap_or_else(|| "—".into());
            let accepted = self.ui.plan_digits.len();
            let done = self
                .ui
                .plan
                .as_ref()
                .map(|p| p.literal_progress(accepted))
                .unwrap_or(0);
            let total = text.chars().count();
            self.transcript_target_display(ui, &theme, &text, done);
            ui.add_space(4.0);
            let frac = if total == 0 {
                0.0
            } else {
                done as f32 / total as f32
            };
            ui.add(egui::ProgressBar::new(frac).desired_width(ui.available_width()));
            self.transcript_progress_stats(ui, done, total);
        });
    }

    fn transcript_target_display(&self, ui: &mut egui::Ui, theme: &Theme, text: &str, done: usize) {
        ui.horizontal_wrapped(|ui| {
            for (i, ch) in text.chars().enumerate() {
                let color = if i < done {
                    theme.accent
                } else if i == done {
                    theme.warn
                } else {
                    theme.muted
                };
                ui.label(egui::RichText::new(ch.to_string()).size(20.0).color(color));
            }
        });
    }

    fn transcript_progress_stats(&mut self, ui: &mut egui::Ui, done: usize, total: usize) {
        stat_row(ui, "Символов записано", &format!("{done} / {total}"));
        if let Some((cells, total_cells, _)) = self.plan_progress() {
            stat_row(ui, "Ячеек принято", &format!("{cells} / {total_cells}"));
        }
        if self.ui.off_plan {
            notice(
                ui,
                NoticeKind::Warn,
                "Сыграно другое; текст не исправляется автоматически.",
            );
        }
        if self.recovery.is_some() {
            notice(
                ui,
                NoticeKind::Warn,
                "Есть отклонённый жест. См. «Обучение» → «Восстановление».",
            );
        }
        divider(ui);
        small(
            ui,
            "Проверка прогресса идёт по принятым ячейкам, не по нажатиям в UI.",
        );
        if ui.button("Очистить цель").clicked() {
            self.ui.transcript_target.clear();
            self.ui.transcript_started = None;
            self.ui.plan = None;
            self.ui.plan_digits.clear();
            self.ui
                .set_status(StatusKind::Info, "Цель очищена; документ сохранён.");
        }
    }
}

//! Learn page: lessons, exact target text, the instrument and honest feedback.

use crate::lessons::{Lesson, LESSONS};
use crate::ui::widgets::{divider, eyebrow, notice, panel, pill, small, stat_row, NoticeKind};
use crate::ui::{StatusKind, Theme};
use crate::PianoStenoApp;
use eframe::egui;

impl PianoStenoApp {
    pub(crate) fn page_learn(&mut self, ui: &mut egui::Ui) {
        if ui.available_width() < 900.0 {
            self.lesson_list(ui);
            ui.add_space(8.0);
            self.target_panel(ui);
            ui.add_space(8.0);
            self.instrument_panel(ui);
            ui.add_space(8.0);
            self.recovery_panel(ui);
            ui.add_space(8.0);
            self.feedback_panel(ui);
            ui.add_space(8.0);
            self.beginners_panel(ui);
            return;
        }
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                self.lesson_list(ui);
                ui.add_space(8.0);
                self.target_panel(ui);
                ui.add_space(8.0);
                self.instrument_panel(ui);
                ui.add_space(8.0);
                self.recovery_panel(ui);
            });
            cols[1].vertical(|ui| {
                self.feedback_panel(ui);
                ui.add_space(8.0);
                self.beginners_panel(ui);
            });
        });
    }

    fn lesson_list(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Уроки"), |ui| {
            for (i, lesson) in LESSONS.iter().enumerate() {
                self.lesson_row(ui, i, lesson);
            }
            small(
                ui,
                "Сертифицирован только эталонный профиль R3. Следующие уроки не заблокированы, но и не обещаны.",
            );
        });
    }

    fn lesson_row(&mut self, ui: &mut egui::Ui, i: usize, lesson: &Lesson) {
        let theme = Theme::current(ui.ctx());
        let selected = self.ui.lesson == i;
        let fill = if selected {
            theme.accent.gamma_multiply(0.16)
        } else {
            theme.raised
        };
        let response = egui::Frame::new()
            .fill(fill)
            .stroke(egui::Stroke::new(
                1.0,
                if selected { theme.accent } else { theme.line },
            ))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        eyebrow(ui, lesson.eyebrow);
                        ui.label(egui::RichText::new(lesson.title).size(14.0).strong());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        pill(ui, &format!("{:?}", lesson.stage));
                        ui.label(
                            egui::RichText::new(crate::ui::labels::literal_display(lesson.target))
                                .size(13.0)
                                .color(theme.muted),
                        );
                    });
                });
            })
            .response
            .interact(egui::Sense::click());
        if response.clicked() {
            self.prepare_lesson(i);
        }
    }

    fn target_panel(&mut self, ui: &mut egui::Ui) {
        let theme = Theme::current(ui.ctx());
        let lesson = LESSONS.get(self.ui.lesson).copied().unwrap_or(LESSONS[0]);
        let accepted = self.ui.plan_digits.len();
        let (done_chars, total_chars) = self
            .ui
            .plan
            .as_ref()
            .map(|p| (p.literal_progress(accepted), p.text.chars().count()))
            .unwrap_or((0, lesson.target.chars().count()));
        panel(ui, None, |ui| {
            self.target_header(ui, lesson, done_chars, total_chars);
            ui.add_space(6.0);
            self.target_text(ui, &theme, lesson, done_chars);
            ui.add_space(4.0);
            let frac = if total_chars == 0 {
                0.0
            } else {
                done_chars as f32 / total_chars as f32
            };
            ui.add(egui::ProgressBar::new(frac).desired_width(ui.available_width()));
            small(
                ui,
                "Сыграйте выделенные ноты. Текст появляется после полного жеста и не автодополняется.",
            );
        });
    }

    fn target_header(
        &self,
        ui: &mut egui::Ui,
        lesson: Lesson,
        done_chars: usize,
        total_chars: usize,
    ) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                eyebrow(ui, lesson.eyebrow);
                ui.label(egui::RichText::new(lesson.title).size(19.0).strong());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                pill(ui, &format!("{done_chars} / {total_chars} симв."));
            });
        });
    }

    fn target_text(&self, ui: &mut egui::Ui, theme: &Theme, lesson: Lesson, done_chars: usize) {
        ui.horizontal_wrapped(|ui| {
            let text = self
                .ui
                .plan
                .as_ref()
                .map(|p| p.text.clone())
                .unwrap_or_else(|| lesson.target.to_string());
            for (index, ch) in text.chars().enumerate() {
                let color = if index < done_chars {
                    theme.accent
                } else if index == done_chars {
                    theme.warn
                } else {
                    theme.muted
                };
                ui.label(
                    egui::RichText::new(ch.to_string())
                        .size(22.0)
                        .color(color)
                        .strong(),
                );
            }
        });
    }

    fn recovery_panel(&mut self, ui: &mut egui::Ui) {
        let Some(reason) = self.recovery.clone() else {
            return;
        };
        panel(ui, Some("Восстановление"), |ui| {
            notice(ui, NoticeKind::Warn, &format!("Жест отклонён: {reason}"));
            small(
                ui,
                "Повтор начинается с текущей позиции. Незавершённый токен не записан.",
            );
            ui.horizontal(|ui| {
                if ui.button("Повторить с текущего места").clicked() {
                    self.send(pianosteno_engine::SessionCommand::Retry);
                    self.recovery = None;
                    self.ui
                        .set_status(StatusKind::Info, "Повтор с текущего места.");
                }
                if ui.button("Отменить незавершённый токен").clicked() {
                    self.send(pianosteno_engine::SessionCommand::CancelPending);
                    self.ui
                        .set_status(StatusKind::Warn, "Токен отменён; текст сохранён.");
                }
                if ui.button("Начать заново").clicked() {
                    self.reset_exercise();
                }
            });
        });
    }

    fn feedback_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Обратная связь"), |ui| {
            let stats = self.stats.clone();
            stat_row(
                ui,
                "Верные атаки",
                &format!("{}/{}", stats.accepted, stats.attempts),
            );
            stat_row(ui, "Завершено ячеек", &stats.cells.to_string());
            stat_row(ui, "Текстовые токены", &stats.tokens.to_string());
            stat_row(
                ui,
                "Состояние",
                &format!(
                    "{} · фаза {}",
                    crate::ui::labels::engine_state_ru(self.snapshot.state),
                    self.snapshot.phase
                ),
            );
            if !self.snapshot.pending.is_empty() {
                stat_row(ui, "Ожидает", &self.snapshot.pending);
            }
            divider(ui);
            small(ui, &stats.simulator_summary());
            small(
                ui,
                "Симулятор/QWERTY не измеряет технику, ритм, динамику или аппликатуру и не обновляет аппаратные навыки.",
            );
            if let Some((med, p95)) = stats.timing_percentiles() {
                stat_row(ui, "Медиана отклонения", &format!("{med} мкс"));
                stat_row(ui, "p95 отклонения", &format!("{p95} мкс"));
            }
        });
    }

    fn beginners_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Как играть"), |ui| {
            for (n, step) in [
                "Найдите подсвеченные клавиши и номера пальцев.",
                "Если отмечены две ноты, нажмите обе до отпускания.",
                "Отпустите клавиши, чтобы перейти дальше.",
            ]
            .iter()
            .enumerate()
            {
                ui.label(
                    egui::RichText::new(format!("{}. {step}", n + 1))
                        .size(13.0)
                        .color(Theme::current(ui.ctx()).text),
                );
            }
            divider(ui);
            small(
                ui,
                "Пошаговая практика проверяет набор атак. Ритм, длительность и сила нажатия здесь не оцениваются.",
            );
            if ui.button("Открыть подсказку").clicked() {
                self.ui.show_help = true;
            }
        });
    }
}

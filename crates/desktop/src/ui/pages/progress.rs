//! Progress page: measured simulator data, hardware data only when it exists,
//! honest skill evidence, and a deterministic adaptive recommendation.

use crate::ime_client::ImeState;
use crate::ui::widgets::{
    divider, eyebrow, notice, panel, pill, small, stat_row, tiled_metrics, NoticeKind,
};
use crate::ui::{StatusKind, Theme};
use crate::PianoStenoApp;
use eframe::egui;
use pianosteno_learning::{PracticeReason, Skill};

fn now_us() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

impl PianoStenoApp {
    pub(crate) fn page_progress(&mut self, ui: &mut egui::Ui) {
        if ui.available_width() < 900.0 {
            self.simulator_tiles(ui);
            ui.add_space(8.0);
            self.skills_panel(ui);
            ui.add_space(8.0);
            self.recommendation_panel(ui);
            ui.add_space(8.0);
            self.hardware_panel(ui);
            ui.add_space(8.0);
            self.reset_panel(ui);
            return;
        }
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                self.simulator_tiles(ui);
                ui.add_space(8.0);
                self.skills_panel(ui);
            });
            cols[1].vertical(|ui| {
                self.recommendation_panel(ui);
                ui.add_space(8.0);
                self.hardware_panel(ui);
                ui.add_space(8.0);
                self.reset_panel(ui);
            });
        });
    }

    fn simulator_tiles(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Практика сегодня"), |ui| {
            eyebrow(ui, "только текущая сессия · симулятор");
            let stats = self.stats.clone();
            tiled_metrics(
                ui,
                &[
                    (
                        "Верные атаки",
                        stats
                            .accuracy()
                            .map(|a| format!("{:.0}%", a * 100.0))
                            .unwrap_or_else(|| "—".into()),
                        &format!("{} из {}", stats.accepted, stats.attempts),
                    ),
                    ("Ячейки", stats.cells.to_string(), "завершено"),
                    ("Текстовые токены", stats.tokens.to_string(), "записано"),
                    (
                        "Ожидает",
                        if self.snapshot.pending.is_empty() {
                            "—".into()
                        } else {
                            self.snapshot.pending.clone()
                        },
                        &format!("фаза {}", self.snapshot.phase),
                    ),
                ],
            );
            divider(ui);
            small(ui, &stats.simulator_summary());
            small(
                ui,
                "QWERTY и VMPK — симулятор: эти числа не являются техникой, ритмом или динамикой и не обновляют аппаратные навыки.",
            );
        });
    }

    fn hardware_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Аппаратные наблюдения"), |ui| {
            let stats = self.stats.clone();
            if stats.hardware_cells == 0 {
                notice(
                    ui,
                    NoticeKind::Info,
                    "Нет аппаратных наблюдений: подключите FP-10 или VMPK через ALSA в «Настройках».",
                );
                return;
            }
            small(ui, "только реальные MIDI-события; синтетика исключена");
            if let Some((med, p95)) = stats.timing_percentiles() {
                stat_row(ui, "Медиана отклонения", &format!("{med} мкс"));
                stat_row(ui, "p95 отклонения", &format!("{p95} мкс"));
            }
            if let Some((lo, hi)) = stats.velocity_range() {
                stat_row(ui, "Диапазон velocity", &format!("{lo}..{hi}"));
            }
            let slot_us = self.snapshot.slot_us.max(1);
            if let Some((med, q)) = stats.rhythm(slot_us) {
                stat_row(
                    ui,
                    "Ритм (медиана |откл.|)",
                    &format!("{med} мкс · {:.0}%", q * 100.0),
                );
            }
            if let Some((med, q)) = stats.chord_evenness(slot_us) {
                stat_row(
                    ui,
                    "Ровность аккорда",
                    &format!("{med} мкс · {:.0}%", q * 100.0),
                );
            }
            stat_row(ui, "Аппаратных ячеек", &stats.hardware_cells.to_string());
            small(
                ui,
                "Сила нажатия входит в свидетельство только как диапазон; динамика требует заданной цели.",
            );
        });
    }

    fn skills_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Навыки"), |ui| {
            let now = now_us();
            for skill in Skill::all() {
                let state = self.learning.get(skill).clone();
                let external = skill.requires_external_evidence();
                let (lo, hi) = state.credible_interval_95();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(skill.label()).size(13.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if external {
                            ui.label(
                                egui::RichText::new("нет подтверждённых наблюдений")
                                    .size(11.0)
                                    .color(Theme::current(ui.ctx()).warn),
                            );
                        } else if state.samples == 0 {
                            ui.label(
                                egui::RichText::new("нет данных")
                                    .size(11.0)
                                    .color(Theme::current(ui.ctx()).muted),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{:.0}% · [{:.0}–{:.0}%] · {} набл.",
                                    state.mastery() * 100.0,
                                    lo * 100.0,
                                    hi * 100.0,
                                    state.samples
                                ))
                                .size(11.0)
                                .color(Theme::current(ui.ctx()).muted),
                            );
                        }
                    });
                });
                let due = state.due_us.is_some_and(|d| d <= now);
                if due {
                    pill(ui, "пора повторить");
                }
            }
            divider(ui);
            small(
                ui,
                "Источник: MIDI-наблюдения (надёжность 0.8). Аппликатура, смены позиции и голосоведение требуют преподавателя или валидированной камеры.",
            );
        });
    }

    fn recommendation_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Рекомендация"), |ui| {
            let now = now_us();
            let items = self.learning.select_practice(now, 3);
            if items.is_empty() {
                let accuracy = self.stats.accuracy();
                if let Some(a) = accuracy {
                    ui.label(if a < 0.8 {
                        "Повторите текущий урок: доля верных атак ниже 80%."
                    } else {
                        "Можно перейти к следующему уроку: доля верных атак не ниже 80%."
                    });
                } else {
                    small(ui, "Пока нет наблюдений для рекомендации.");
                }
            } else {
                for item in &items {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(item.skill.label()).size(13.0).strong());
                        pill(
                            ui,
                            match item.reason {
                                PracticeReason::Due => "повторение",
                                PracticeReason::New => "новый навык",
                                PracticeReason::Weak => "слабый",
                            },
                        );
                        small(ui, &format!("мастерство {:.0}%", item.mastery * 100.0));
                    });
                }
            }
            divider(ui);
            if ui.button("Начать в «Обучении»").clicked() {
                let idx = crate::lessons::LESSONS
                    .iter()
                    .position(|l| l.stage == pianosteno_learning::Stage::L0)
                    .unwrap_or(0);
                self.set_page(crate::ui::shell::Page::Learn);
                self.prepare_lesson(idx);
            }
            small(
                ui,
                "Выбор детерминирован: сначала просроченные навыки, затем самый слабый новый. Перенос навыка человеку здесь не измеряется.",
            );
        });
    }

    fn reset_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Сброс"), |ui| {
            if !self.ui.confirm_reset_learning {
                if ui.button("Сбросить обучение…").clicked() {
                    self.ui.confirm_reset_learning = true;
                }
                small(
                    ui,
                    "Сбрасывается только локальное состояние обучения, не текст.",
                );
            } else {
                notice(
                    ui,
                    NoticeKind::Warn,
                    "Подтвердите: состояние навыков будет удалено. Текст сохранится.",
                );
                ui.horizontal(|ui| {
                    if ui.button("Да, сбросить навыки").clicked() {
                        self.learning = pianosteno_learning::LearningState::new("R3-C-major-v1");
                        self.save_learning();
                        self.ui.confirm_reset_learning = false;
                        self.ui
                            .set_status(StatusKind::Info, "Состояние обучения сброшено.");
                    }
                    if ui.button("Отмена").clicked() {
                        self.ui.confirm_reset_learning = false;
                    }
                });
            }
            divider(ui);
            small(
                ui,
                &format!(
                    "Системный ввод: {}",
                    match self.ime.state {
                        ImeState::Connected => "подключён",
                        ImeState::Disconnected => "не подключён",
                        ImeState::Failed => "недоступен",
                    }
                ),
            );
        });
    }
}

//! The shared instrument surface: current gesture, beat track, staff, note tags
//! and the keyboard. Learn, Write and Transcribe all embed exactly this widget;
//! no page draws a second staff or keybed.

use crate::ui::keyboard::{draw_keyboard, KeyboardState};
use crate::ui::labels::{key_label, pitch_name_ru};
use crate::ui::notation::{draw_staff, staff_text_alternative, StaffContext};
use crate::ui::widgets::{beat_track, eyebrow, pill, small};
use crate::ui::{StatusKind, Theme};
use crate::PianoStenoApp;
use eframe::egui;
use pianosteno_carrier::Cell;

impl PianoStenoApp {
    pub(crate) fn instrument_panel(&mut self, ui: &mut egui::Ui) {
        let theme = Theme::current(ui.ctx());
        let (done, total) = self
            .plan_progress()
            .map(|(a, t, _)| (a, t))
            .unwrap_or((0, 0));
        let title = self
            .ui
            .plan
            .as_ref()
            .map(|p| crate::ui::labels::literal_display(&p.text))
            .unwrap_or_else(|| "Готов к вводу".into());
        egui::Frame::new()
            .fill(theme.panel)
            .stroke(egui::Stroke::new(1.0, theme.line))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                self.instrument_header(ui, done, total, &title);
                ui.add_space(4.0);
                let active = self.active_slot();
                beat_track(ui, active);
                ui.add_space(4.0);

                let expected = self.expected_cell();
                self.instrument_staff(ui, expected.as_ref(), active);
                self.instrument_note_tags(ui, expected.as_ref(), &theme);

                ui.add_space(6.0);
                self.draw_keybed(ui);
                ui.add_space(6.0);
                self.instrument_actions(ui);
            });
    }

    fn instrument_header(&self, ui: &mut egui::Ui, done: usize, total: usize, title: &str) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                eyebrow(
                    ui,
                    &if total > 0 {
                        format!(
                            "Текущий жест · ячейка {} из {}",
                            (done + 1).min(total),
                            total
                        )
                    } else {
                        "Текущий жест".into()
                    },
                );
                ui.label(egui::RichText::new(title).size(20.0).strong());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                pill(ui, &self.phase_pill());
                if let Some(d) = self.current_digit_label() {
                    pill(ui, &format!("цифра {d}"));
                }
            });
        });
    }

    fn instrument_staff(&self, ui: &mut egui::Ui, expected: Option<&Cell>, active: Option<u32>) {
        let staff = StaffContext {
            score: self.score.as_ref(),
            expected,
            cell_index: self.snapshot.cell_index,
            active_slot: active,
            show_fingers: self.ui.settings.hint_level == crate::settings::HintLevel::Full,
        };
        draw_staff(ui, &staff);
        small(ui, &staff_text_alternative(&staff));
    }

    fn instrument_note_tags(&self, ui: &mut egui::Ui, expected: Option<&Cell>, theme: &Theme) {
        if !self.expected_keys().is_empty() && expected.is_some() {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Сейчас нажмите")
                        .size(12.0)
                        .color(theme.muted),
                );
                for (pitch, hand, finger) in self.expected_keys() {
                    let hand_label = crate::ui::labels::hand_label(hand);
                    let finger_part =
                        if self.ui.settings.hint_level == crate::settings::HintLevel::Full {
                            finger
                                .map(|f| format!(" · палец {}", f.get()))
                                .unwrap_or_default()
                        } else {
                            String::new()
                        };
                    let key_part =
                        if self.ui.settings.hint_level == crate::settings::HintLevel::Full {
                            self.keyboard_hint(&key_label(pitch, self.keybed_low()))
                                .map(|k| format!(" · {k}"))
                                .unwrap_or_default()
                        } else {
                            String::new()
                        };
                    pill(
                        ui,
                        &format!(
                            "{hand_label} {}{finger_part}{key_part}",
                            pitch_name_ru(pitch)
                        ),
                    );
                }
            });
        }
    }

    fn keyboard_hint(&self, label: &Option<&'static str>) -> Option<String> {
        label.map(|l| l.to_string())
    }

    fn keybed_low(&self) -> u8 {
        if self.ui.settings.compact_keyboard {
            (48i16 + self.qwerty.octave() as i16 * 12).clamp(21, 84) as u8
        } else {
            21
        }
    }

    pub(crate) fn active_slot(&self) -> Option<u32> {
        self.ui.plan.as_ref()?;
        match self.snapshot.state {
            pianosteno_engine::EngineState::Collecting => self
                .ui
                .last_observed
                .as_ref()
                .and_then(|o| o.observed.iter().map(|a| a.slot).max()),
            _ => Some(0),
        }
    }

    fn draw_keybed(&mut self, ui: &mut egui::Ui) {
        let mut state = KeyboardState::new(self.ui.settings.compact_keyboard, self.qwerty.octave());
        state.expected = self.expected_keys();
        state.held = self.qwerty.held_pitches().iter().map(|p| p.get()).collect();
        state.labels = true;
        let output = draw_keyboard(ui, &state);
        let now = self.now();
        if let Some(pitch) = output.pressed {
            if let Ok(p) = pianosteno_model::Pitch::new(pitch) {
                self.note_on(p, 72, now);
            }
        }
        if let Some(pitch) = output.released {
            if let Ok(p) = pianosteno_model::Pitch::new(pitch) {
                self.note_off(p, now);
            }
        }
        let theme = Theme::current(ui.ctx());
        ui.horizontal(|ui| {
            small(
                ui,
                &format!(
                    "Октава: {:+} · [ ] · диапазон {}-{}",
                    self.qwerty.octave(),
                    self.keybed_low(),
                    self.keybed_low()
                        .saturating_add(if self.ui.settings.compact_keyboard {
                            24
                        } else {
                            87
                        })
                ),
            );
            if self.ui.settings.compact_keyboard {
                ui.label(
                    egui::RichText::new("аккорды — клавиатурой или мультитачем")
                        .size(11.0)
                        .color(theme.muted),
                );
            }
        });
    }

    fn instrument_actions(&mut self, ui: &mut egui::Ui) {
        let theme = Theme::current(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            self.pause_button(ui);
            self.audition_button(ui);
            self.cancel_gesture_buttons(ui);
            self.plan_note(ui, &theme);
        });
    }

    fn pause_button(&mut self, ui: &mut egui::Ui) {
        let pause_label = if self.ui.paused {
            "Продолжить · Esc"
        } else {
            "Пауза · Esc"
        };
        if ui.button(pause_label).clicked() {
            self.toggle_pause();
        }
    }

    fn audition_button(&mut self, ui: &mut egui::Ui) {
        let audio_ready = matches!(
            self.audio.status(),
            pianosteno_audio::AudioStatus::Ready { .. }
        );
        let has_cell = self.expected_cell().is_some();
        ui.add_enabled_ui(audio_ready && has_cell, |ui| {
            if ui.button("Прослушать ячейку").clicked() {
                self.audition_current_cell();
            }
        });
        if !audio_ready {
            small(ui, "звук недоступен: см. «Настройки»");
        } else if !has_cell {
            small(ui, "нет подготовленной ячейки");
        }
    }

    fn cancel_gesture_buttons(&mut self, ui: &mut egui::Ui) {
        if ui.button("Отменить жест").clicked() {
            self.release_all_held("");
            self.send(pianosteno_engine::SessionCommand::CancelPending);
            self.ui.set_status(
                StatusKind::Warn,
                "Незавершённый жест отменён. Записанный текст сохранён.",
            );
        }
        if ui.button("Начать упражнение заново").clicked() {
            self.reset_exercise();
        }
    }

    fn plan_note(&self, ui: &mut egui::Ui, theme: &Theme) {
        if !self.ui.off_plan {
            small(ui, "Текст появляется после полного жеста.");
        } else {
            ui.label(
                egui::RichText::new("сыграно другое; текст не исправляется автоматически")
                    .size(11.0)
                    .color(theme.warn),
            );
        }
    }

    pub(crate) fn audition_current_cell(&mut self) {
        let Some(cell) = self.expected_cell() else {
            return;
        };
        let mut slots: Vec<Vec<u8>> = vec![Vec::new(); 6];
        for (i, p) in cell.right.iter().enumerate() {
            if i < slots.len() {
                slots[i].push(*p);
            }
        }
        for slot in &cell.left_attacks {
            if let Some(s) = slots.get_mut(*slot as usize) {
                s.push(cell.bass);
            }
        }
        let slot_us = self.snapshot.slot_us.max(1);
        self.audio
            .send(pianosteno_audio::AudioCommand::PlaySequence { slots, slot_us });
        self.ui.set_status(
            StatusKind::Info,
            "Прослушивание: синтез, без записи в движок.",
        );
    }
}

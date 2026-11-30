//! Settings page: every control is wired to real state; unavailable actions are
//! disabled with their reason.

use crate::settings::HintLevel;
use crate::ui::widgets::{divider, eyebrow, notice, panel, small, stat_row, NoticeKind};
use crate::ui::{StatusKind, Theme};
use crate::PianoStenoApp;
use eframe::egui;
use pianosteno_model::{Action, TimingMode};

impl PianoStenoApp {
    pub(crate) fn page_settings(&mut self, ui: &mut egui::Ui) {
        if ui.available_width() < 900.0 {
            self.settings_source_panel(ui);
            ui.add_space(8.0);
            self.settings_timing_panel(ui);
            ui.add_space(8.0);
            self.settings_sound_panel(ui);
            ui.add_space(8.0);
            self.settings_display_panel(ui);
            ui.add_space(8.0);
            self.settings_data_panel(ui);
            return;
        }
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                self.settings_source_panel(ui);
                ui.add_space(8.0);
                self.settings_timing_panel(ui);
                ui.add_space(8.0);
                self.settings_sound_panel(ui);
            });
            cols[1].vertical(|ui| {
                self.settings_display_panel(ui);
                ui.add_space(8.0);
                self.settings_data_panel(ui);
            });
        });
    }

    fn settings_source_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Источник MIDI"), |ui| {
            let alsa_active = self.alsa.is_some();
            stat_row(
                ui,
                "Текущий",
                if alsa_active {
                    "ALSA (реальный порт)"
                } else {
                    "QWERTY (симулятор)"
                },
            );
            small(
                ui,
                "Смена источника останавливает старую сессию, запускает новую и сохраняет текст.",
            );
            let changed = self.settings_source_controls(ui);
            for port in &self.ports {
                small(ui, port);
            }
            if let Some(session) = &self.alsa {
                let _ = session;
                small(
                    ui,
                    "ALSA-сессия активна; локальный монитор не включён (звук даёт инструмент).",
                );
            }
            if changed {
                self.ui.save_settings();
            }
            divider(ui);
            self.settings_midi_log(ui);
            small(
                ui,
                "Ошибки портов и драйвера показываются здесь и в верхней строке состояния.",
            );
        });
    }

    fn settings_source_controls(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let alsa_active = self.alsa.is_some();
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.port_input);
            if ui.button("Порты").clicked() {
                self.list_ports();
            }
            if ui.button("Подключить ALSA").clicked() {
                self.connect_alsa();
                changed = true;
            }
            if ui
                .add_enabled(alsa_active, egui::Button::new("Отключить"))
                .clicked()
            {
                self.disconnect_alsa();
                changed = true;
            }
        });
        changed
    }

    fn settings_midi_log(&self, ui: &mut egui::Ui) {
        ui.collapsing("Последние события", |ui| {
            if self.midi_log.is_empty() {
                small(ui, "Событий ещё не было.");
            }
            egui::ScrollArea::vertical()
                .max_height(140.0)
                .show(ui, |ui| {
                    for line in self.midi_log.iter().rev().take(40) {
                        ui.label(egui::RichText::new(line).size(11.0).monospace());
                    }
                });
        });
    }

    fn settings_timing_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Темп и сетка"), |ui| {
            let changed = self.settings_timing_controls(ui);
            small(
                ui,
                "Смена темпа/сетки перезапускает музыкальную сессию на границе; текст сохраняется.",
            );
            if changed {
                self.apply_engine_settings();
                self.ui.save_settings();
            }
            if self.ui.settings.count_in_beats > 0 && self.ui.settings.metronome {
                small(ui, "Отсчёт активен и слышен через метроном.");
            }
        });
    }

    fn settings_timing_controls(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let mut bpm = self.ui.settings.bpm;
        ui.horizontal(|ui| {
            ui.label("Темп прослушивания");
            if ui
                .add(
                    egui::DragValue::new(&mut bpm)
                        .range(30..=200)
                        .suffix(" bpm"),
                )
                .changed()
            {
                self.ui.settings.bpm = bpm;
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Сетка");
            let mut strict = self.ui.settings.timing == TimingMode::Strict;
            if ui.radio_value(&mut strict, false, "Эластичная").changed() {
                self.ui.settings.timing = TimingMode::Elastic;
                changed = true;
            }
            if ui.radio_value(&mut strict, true, "Строгая").changed() {
                self.ui.settings.timing = TimingMode::Strict;
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Отсчёт перед первой ячейкой");
            let mut beats = self.ui.settings.count_in_beats as u32;
            if ui
                .add(egui::DragValue::new(&mut beats).range(0..=4))
                .changed()
            {
                self.ui.settings.count_in_beats = beats as u8;
                changed = true;
            }
            small(ui, "слышимые доли: 1 2 3 4");
        });
        changed
    }

    fn settings_sound_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Звук и подсказки"), |ui| {
            let audio_ready = matches!(
                self.audio.status(),
                pianosteno_audio::AudioStatus::Ready { .. }
            );
            let mut changed = self.settings_sound_toggle(ui, audio_ready);
            changed |= self.settings_volume_controls(ui, audio_ready);
            changed |= self.settings_metronome_controls(ui, audio_ready);
            changed |= self.settings_hint_controls(ui);
            changed |= self.settings_compact_controls(ui);
            if changed {
                self.ui.save_settings();
            }
        });
    }

    fn settings_sound_toggle(&mut self, ui: &mut egui::Ui, audio_ready: bool) -> bool {
        let mut changed = false;
        let mut sound = self.ui.settings.sound;
        if ui
            .checkbox(&mut sound, "Звук (синтезированный тембр)")
            .changed()
        {
            self.ui.settings.sound = sound;
            changed = true;
        }
        if !audio_ready {
            notice(
                ui,
                NoticeKind::Warn,
                &format!("Звук недоступен: {:?}", self.audio.status()),
            );
            small(
                ui,
                "Переключатель звука и «Прослушать» отключены, пока backend недоступен.",
            );
        }
        changed
    }

    fn settings_volume_controls(&mut self, ui: &mut egui::Ui, audio_ready: bool) -> bool {
        let mut changed = false;
        ui.add_enabled_ui(audio_ready && self.ui.settings.sound, |ui| {
            let mut volume = self.ui.settings.volume;
            if ui
                .add(
                    egui::Slider::new(&mut volume, 0.0..=1.0)
                        .text("Громкость")
                        .show_value(true),
                )
                .changed()
            {
                self.ui.settings.volume = volume;
                self.audio
                    .send(pianosteno_audio::AudioCommand::SetVolume(volume));
                changed = true;
            }
            if ui.button("Проверить звук").clicked() {
                self.audio.send(pianosteno_audio::AudioCommand::NoteOn {
                    pitch: 60,
                    velocity: 72,
                });
                self.audio
                    .send(pianosteno_audio::AudioCommand::NoteOff { pitch: 60 });
            }
        });
        changed
    }

    fn settings_metronome_controls(&mut self, ui: &mut egui::Ui, audio_ready: bool) -> bool {
        let mut changed = false;
        let mut metronome = self.ui.settings.metronome;
        if ui
            .add_enabled(
                audio_ready && self.ui.settings.sound,
                egui::Checkbox::new(&mut metronome, "Метроном"),
            )
            .changed()
        {
            self.ui.settings.metronome = metronome;
            changed = true;
        }
        if !(audio_ready && self.ui.settings.sound) {
            small(ui, "метроном требует включённого звука");
        }
        changed
    }

    fn settings_hint_controls(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label("Подсказки");
            let mut level = self.ui.settings.hint_level;
            egui::ComboBox::from_id_salt("hint-level")
                .selected_text(level.label())
                .show_ui(ui, |ui| {
                    for l in [HintLevel::Full, HintLevel::NotesOnly, HintLevel::Off] {
                        if ui.selectable_value(&mut level, l, l.label()).clicked() {
                            self.ui.settings.hint_level = level;
                            changed = true;
                        }
                    }
                });
        });
        small(ui, "Полные подсказки: ноты, пальцы и клавиши. Это прогрессивное сокращение, не адаптивность.");
        changed
    }

    fn settings_compact_controls(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let mut compact = self.ui.settings.compact_keyboard;
        if ui
            .checkbox(&mut compact, "Компактная клавиатура (2 октавы)")
            .changed()
        {
            self.ui.settings.compact_keyboard = compact;
            changed = true;
        }
        changed
    }

    fn settings_display_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Интерфейс"), |ui| {
            let mut changed = false;
            let mut scale = self.ui.settings.ui_scale;
            if ui
                .add(egui::Slider::new(&mut scale, 0.75..=2.0).text("Масштаб UI"))
                .changed()
            {
                self.ui.settings.ui_scale = scale;
                changed = true;
            }
            let mut hc = self.ui.settings.high_contrast;
            if ui.checkbox(&mut hc, "Высокий контраст").changed() {
                self.ui.settings.high_contrast = hc;
                changed = true;
            }
            let mut rm = self.ui.settings.reduced_motion;
            if ui.checkbox(&mut rm, "Меньше анимации").changed() {
                self.ui.settings.reduced_motion = rm;
                changed = true;
            }
            changed |= self.settings_start_page_control(ui);
            if changed {
                self.ui.save_settings();
            }
            small(
                ui,
                "Экранный диктор не проверялся: accesskit включён, но проход AT-SPI не выполнялся.",
            );
        });
    }

    fn settings_start_page_control(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let mut start = self.ui.settings.start_page;
        ui.horizontal(|ui| {
            ui.label("Стартовая страница");
            egui::ComboBox::from_id_salt("start-page")
                .selected_text(start.title())
                .show_ui(ui, |ui| {
                    for page in crate::ui::shell::Page::ALL {
                        if ui
                            .selectable_value(&mut start, *page, page.title())
                            .clicked()
                        {
                            self.ui.settings.start_page = start;
                            changed = true;
                        }
                    }
                });
        });
        changed
    }

    fn settings_data_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Данные и сброс"), |ui| {
            let theme = Theme::current(ui.ctx());
            eyebrow(ui, "каталог данных");
            ui.label(
                egui::RichText::new(self.data_dir.display().to_string())
                    .size(12.0)
                    .monospace()
                    .color(theme.muted),
            );
            self.settings_data_path_controls(ui);
            divider(ui);
            self.settings_data_export_row(ui);
            divider(ui);
            self.settings_data_clear_controls(ui);
            divider(ui);
            stat_row(
                ui,
                "Очередь записи",
                &format!("{} ревизий", self.write_queue.pending.len()),
            );
            if let Some(err) = &self.storage_error {
                notice(ui, NoticeKind::Error, err);
            }
        });
    }

    fn settings_data_path_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("Копировать путь").clicked() {
                ui.ctx().copy_text(self.data_dir.display().to_string());
                self.ui.set_status(StatusKind::Info, "Путь скопирован.");
            }
            if ui.button("Открыть каталог").clicked() {
                match std::process::Command::new("xdg-open")
                    .arg(&self.data_dir)
                    .spawn()
                {
                    Ok(_) => self.ui.set_status(StatusKind::Info, "Каталог открыт."),
                    Err(e) => self.ui.set_status(StatusKind::Error, format!("open: {e}")),
                }
            }
        });
    }

    fn settings_data_export_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Экспорт текста").clicked() {
                self.save_text();
            }
            if ui.button("Экспорт replay").clicked() {
                self.export_replay();
            }
            if ui.button("Экспорт MIDI").clicked() {
                self.export_midi();
            }
        });
    }

    fn settings_data_clear_controls(&mut self, ui: &mut egui::Ui) {
        if !self.ui.confirm_clear_document {
            if ui.button("Очистить документ…").clicked() {
                self.ui.confirm_clear_document = true;
            }
            small(
                ui,
                "Очистка документа — явное действие с подтверждением, никогда не автоматическое.",
            );
        } else {
            notice(
                ui,
                NoticeKind::Error,
                "Подтвердите: текст документа будет удалён безвозвратно. Обучение не затрагивается.",
            );
            ui.horizontal(|ui| {
                if ui.button("Да, очистить документ").clicked() {
                    self.apply_action(Action::SetDocument {
                        text: String::new(),
                    });
                    self.ui.confirm_clear_document = false;
                    self.ui.set_status(StatusKind::Warn, "Документ очищен.");
                }
                if ui.button("Отмена").clicked() {
                    self.ui.confirm_clear_document = false;
                }
            });
        }
    }
}

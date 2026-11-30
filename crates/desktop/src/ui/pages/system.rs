//! System input page: real service state over the read-only UI role. When no
//! adapter or context exists every control is disabled with the exact reason.

use crate::ime_client::ImeState;
use crate::ui::widgets::{
    divider, eyebrow, focus_window, notice, panel, pill, small, stat_row, NoticeKind,
};
use crate::ui::StatusKind;
use crate::PianoStenoApp;
use eframe::egui;

impl PianoStenoApp {
    pub(crate) fn page_system(&mut self, ui: &mut egui::Ui) {
        self.ime.poll();
        if ui.available_width() < 900.0 {
            self.system_service_panel(ui);
            ui.add_space(8.0);
            self.system_context_panel(ui);
            ui.add_space(8.0);
            self.system_install_panel(ui);
            return;
        }
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                self.system_service_panel(ui);
                ui.add_space(8.0);
                self.system_context_panel(ui);
            });
            cols[1].vertical(|ui| {
                self.system_install_panel(ui);
            });
        });
    }

    fn system_service_panel(&mut self, ui: &mut egui::Ui) {
        panel(
            ui,
            Some("Служба системного ввода"),
            |ui| {
                self.service_connection_stats(ui);
                self.service_buttons(ui);
                divider(ui);
                self.service_input_state(ui);
            },
        );
    }

    fn service_connection_stats(&self, ui: &mut egui::Ui) {
        stat_row(
            ui,
            "Соединение",
            match self.ime.state {
                ImeState::Connected => "подключено",
                ImeState::Disconnected => "не подключено",
                ImeState::Failed => "ошибка",
            },
        );
        if let Some(err) = &self.ime.error {
            notice(ui, NoticeKind::Warn, err);
        }
        if let Some(n) = self.ime.service_nonce {
            stat_row(ui, "service nonce", &n.to_string());
        }
        if let Some(state) = self.ime.service_state {
            stat_row(ui, "Состояние службы", &format!("{state:?}"));
        }
        stat_row(
            ui,
            "Сокет",
            &crate::ime_client::ImeClient::socket_path()
                .display()
                .to_string(),
        );
    }

    fn service_buttons(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("Подключиться / обновить").clicked() {
                self.ime.connect_default();
                self.ime.poll();
                self.ui.set_status(
                    StatusKind::Info,
                    match self.ime.state {
                        ImeState::Connected => "Служба IME подключена (только чтение).",
                        _ => "Служба IME недоступна; см. команды справа.",
                    },
                );
            }
            if ui.button("Отключиться").clicked() {
                self.ime.disconnect();
            }
        });
    }

    fn service_input_state(&self, ui: &mut egui::Ui) {
        eyebrow(ui, "состояние ввода");
        stat_row(ui, "Фокус", &format!("эпоха {}", self.ime.focus_epoch));
        stat_row(
            ui,
            "Режим",
            if self.ime.armed {
                "включён"
            } else {
                "остановлен"
            },
        );
        stat_row(
            ui,
            "Источник",
            if self.ime.source.is_empty() {
                "—"
            } else {
                &self.ime.source
            },
        );
        stat_row(
            ui,
            "Ожидает",
            if self.ime.pending.is_empty() {
                "—"
            } else {
                &self.ime.pending
            },
        );
        stat_row(
            ui,
            "Доставка",
            crate::ui::labels::delivery_ru(self.ime.delivery),
        );
        if !self.ime.message.is_empty() {
            notice(ui, NoticeKind::Info, &self.ime.message);
        }
    }

    fn system_context_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Активное приложение"), |ui| {
            self.context_source_controls(ui);
            divider(ui);
            self.context_status(ui);
            self.context_arm_controls(ui);
            divider(ui);
            self.context_notes(ui);
        });
    }

    fn context_source_controls(&mut self, ui: &mut egui::Ui) {
        let configured = if self.ime.source.is_empty() {
            "qwerty".to_string()
        } else {
            self.ime.source.clone()
        };
        let mut source = std::mem::take(&mut self.ui.system_source_input);
        ui.horizontal(|ui| {
            ui.label("Источник службы");
            ui.add(egui::TextEdit::singleline(&mut source).desired_width(140.0));
        });
        self.ui.system_source_input = source;
        let can_set = !self.ime.armed && self.ime.state == ImeState::Connected;
        ui.add_enabled_ui(can_set, |ui| {
            if ui.button("Применить источник").clicked() {
                let s = self.ui.system_source_input.clone();
                match self.ime.set_source(&s) {
                    Ok(()) => {
                        self.ui
                            .set_status(StatusKind::Info, format!("Источник: {s}"));
                    }
                    Err(e) => {
                        self.ui.set_status(StatusKind::Error, e);
                    }
                }
            }
        });
        if !can_set {
            small(ui, "недоступно: служба не подключена или ввод включён");
        }
        small(
            ui,
            &format!("Сейчас в службе: {configured}. Допустим только qwerty: ALSA открывает сама служба."),
        );
    }

    fn context_status(&self, ui: &mut egui::Ui) {
        let has_context = self.ime.context_active || self.ime.armed;
        if has_context {
            focus_window(
                ui,
                &format!(
                    "{}{}",
                    if self.ime.program.is_empty() {
                        "Активный контекст".to_string()
                    } else {
                        self.ime.program.clone()
                    },
                    if self.ime.context_secure {
                        " · защищённое поле"
                    } else {
                        ""
                    }
                ),
                if self.ime.armed {
                    "Ввод разрешён службой"
                } else {
                    "Ввод остановлен"
                },
                &format!(
                    "ожидает: {} · фаза {}",
                    if self.ime.pending.is_empty() {
                        "—"
                    } else {
                        &self.ime.pending
                    },
                    self.ime.phase
                ),
                self.ime.armed,
            );
        } else {
            notice(
                ui,
                NoticeKind::Info,
                "Нет активного контекста: адаптер Fcitx не подключён к этой сессии.",
            );
        }
    }

    fn context_arm_controls(&mut self, ui: &mut egui::Ui) {
        let has_context = self.ime.context_active || self.ime.armed;
        let can_arm = self.ime.state == ImeState::Connected
            && has_context
            && self.ime.context_active
            && self.ime.context_editable
            && !self.ime.context_secure
            && !self.ime.armed;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(can_arm, |ui| {
                if ui.button("Включить ввод").clicked() {
                    if let Err(e) = self.ime.arm() {
                        self.ui.set_status(StatusKind::Error, e);
                    } else {
                        self.ui.system_armed = true;
                        self.release_all_held("");
                        self.send(pianosteno_engine::SessionCommand::CancelPending);
                        self.ui.set_status(
                            StatusKind::Warn,
                            "Системный ввод включён: локальный документ больше не получает текст.",
                        );
                    }
                }
            });
            ui.add_enabled_ui(self.ime.armed, |ui| {
                if ui.button("Остановить ввод").clicked() {
                    if let Err(e) = self.ime.disarm() {
                        self.ui.set_status(StatusKind::Error, e);
                    }
                    self.ui.system_armed = false;
                    self.ui.set_status(
                        StatusKind::Info,
                        "Системный ввод остановлен; локальный ввод восстановлен.",
                    );
                }
            });
        });
        if !can_arm {
            small(
                ui,
                "недоступно: нужен активный редактируемый контекст без защиты и подключённая служба",
            );
        }
    }

    fn context_notes(&self, ui: &mut egui::Ui) {
        small(
            ui,
            "Внешняя отмена и удаление не поддерживаются: редактор владеет своей историей.",
        );
        small(
            ui,
            "Неизвестная доставка останавливает ввод без автоповтора.",
        );
    }

    fn system_install_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Установка и запуск"), |ui| {
            eyebrow(ui, "без прав root");
            small(
                ui,
                "Сборка адаптера: scripts/build-fcitx5-addon.sh (SDK извлекается в .deps, без установки пакетов).",
            );
            small(
                ui,
                "Установка: scripts/install-ime-user.sh --prefix ~/.local [--write-env].",
            );
            small(
                ui,
                "Запуск: systemctl --user enable --now pianosteno-ime.service",
            );
            small(
                ui,
                "Fcitx должен быть выбран в KDE KWin; на Hyprland живая проверка не выполнялась.",
            );
            divider(ui);
            if ui.button("Скопировать путь сокета").clicked() {
                ui.ctx().copy_text(
                    crate::ime_client::ImeClient::socket_path()
                        .display()
                        .to_string(),
                );
                self.ui
                    .set_status(StatusKind::Info, "Путь сокета скопирован.");
            }
            pill(ui, "живая проверка LibreOffice/Word: NOT_RUN");
        });
    }
}

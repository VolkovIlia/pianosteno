//! Dictionary page: real lexicon search, entry detail, audition and planning.

use crate::catalog::CatalogEntry;
use crate::ui::labels::literal_display;
use crate::ui::widgets::{divider, eyebrow, panel, pill, search_line, small, stat_row};
use crate::ui::{StatusKind, Theme};
use crate::PianoStenoApp;
use eframe::egui;

impl PianoStenoApp {
    pub(crate) fn page_dictionary(&mut self, ui: &mut egui::Ui) {
        if ui.available_width() < 900.0 {
            self.dictionary_search(ui);
            ui.add_space(8.0);
            self.dictionary_detail(ui);
            return;
        }
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                self.dictionary_search(ui);
            });
            cols[1].vertical(|ui| {
                self.dictionary_detail(ui);
            });
        });
    }

    fn dictionary_search(&mut self, ui: &mut egui::Ui) {
        panel(ui, Some("Поиск жеста"), |ui| {
            let mut query = std::mem::take(&mut self.ui.dict_query);
            search_line(
                ui,
                "dict-query",
                &mut query,
                "Введите слово, символ или код",
                "Найти",
                true,
            );
            self.ui.dict_query = query;
            self.ui.refresh_search(&self.catalog, true);
            ui.add_space(4.0);
            for hit in self.ui.dict_hits.clone() {
                self.dictionary_hit_row(ui, hit);
            }
            small(
                ui,
                &format!(
                    "Словарь: {} записей из загруженного набора. Пустой запрос показывает первые 40.",
                    self.catalog.len()
                ),
            );
        });
    }

    fn dictionary_hit_row(&mut self, ui: &mut egui::Ui, hit: CatalogEntry) {
        let theme = Theme::current(ui.ctx());
        let selected = self
            .ui
            .dict_selected
            .as_ref()
            .map(|s| s.code == hit.code)
            .unwrap_or(false);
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
            .inner_margin(egui::Margin::symmetric(9, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(literal_display(&hit.literal))
                            .size(14.0)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{} · {:?}", hit.code, hit.kind))
                                .size(11.0)
                                .color(theme.muted),
                        );
                    });
                });
            })
            .response
            .interact(egui::Sense::click());
        if response.clicked() {
            self.ui.dict_selected = Some(hit);
        }
    }

    fn dictionary_detail(&mut self, ui: &mut egui::Ui) {
        let Some(entry) = self.ui.dict_selected.clone() else {
            panel(ui, Some("Карточка жеста"), |ui| {
                small(ui, "Выберите запись слева.");
            });
            return;
        };
        panel(ui, Some("Карточка жеста"), |ui| {
            self.dictionary_detail_header(ui, &entry);
            divider(ui);
            self.dictionary_detail_body(ui, &entry);
            divider(ui);
            if ui.button("Использовать в письме").clicked() && self.prepare_entry_plan(&entry)
            {
                self.set_page(crate::ui::shell::Page::Write);
                self.ui.set_status(
                    StatusKind::Info,
                    "Жест подготовлен. Текст появится после исполнения.",
                );
            }
            pill(ui, "поиск не пишет текст");
        });
    }

    fn dictionary_detail_header(&self, ui: &mut egui::Ui, entry: &CatalogEntry) {
        eyebrow(ui, &format!("код {}", entry.code));
        ui.label(
            egui::RichText::new(literal_display(&entry.literal))
                .size(24.0)
                .strong(),
        );
        stat_row(ui, "Вид", &format!("{:?}", entry.kind));
        stat_row(ui, "Уровень", &entry.level.to_string());
        stat_row(ui, "Ячеек", &(entry.code.chars().count()).to_string());
    }

    fn dictionary_detail_body(&mut self, ui: &mut egui::Ui, entry: &CatalogEntry) {
        if entry.kind == pianosteno_model::TokenKind::Control {
            small(
                ui,
                "Управляющий жест: вставляет действие, а не музыкальную ноту.",
            );
        } else {
            self.dictionary_cell_notes(ui, entry);
            self.dictionary_audition(ui, entry);
        }
    }

    fn dictionary_cell_notes(&self, ui: &mut egui::Ui, entry: &CatalogEntry) {
        let phase = self.snapshot.phase;
        match pianosteno_stenocode::parse_outline(&entry.code) {
            Ok(digits) => {
                let carrier = &self.carrier;
                let mut phase_now = phase;
                for (i, d) in digits.iter().enumerate() {
                    let phase = pianosteno_model::Phase::new(phase_now).unwrap();
                    if let Ok(cell) = carrier.cell(phase, *d) {
                        let notes: Vec<String> = cell
                            .onsets()
                            .onsets()
                            .iter()
                            .map(|o| {
                                format!(
                                    "{}:{}",
                                    o.slot.0,
                                    crate::ui::labels::pitch_name_ru(o.pitch.get())
                                )
                            })
                            .collect();
                        ui.label(
                            egui::RichText::new(format!(
                                "ячейка {} · фаза {} · {}",
                                i + 1,
                                phase_now,
                                notes.join(" ")
                            ))
                            .size(12.0)
                            .monospace(),
                        );
                    }
                    phase_now = (phase_now + 1) % 4;
                }
            }
            Err(e) => small(ui, &format!("Код не разобран: {e}")),
        }
    }

    fn dictionary_audition(&mut self, ui: &mut egui::Ui, entry: &CatalogEntry) {
        let audio_ready = matches!(
            self.audio.status(),
            pianosteno_audio::AudioStatus::Ready { .. }
        );
        ui.add_enabled_ui(audio_ready, |ui| {
            if ui.button("Прослушать").clicked() {
                self.prepare_entry_plan(entry);
                self.audition_current_cell();
                self.ui
                    .set_status(StatusKind::Info, "Прослушивание: звук, без записи.");
            }
        });
        if !audio_ready {
            small(ui, "звук недоступен");
        }
    }
}

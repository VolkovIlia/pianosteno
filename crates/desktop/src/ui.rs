//! egui frame: panel composition and per-panel widget groups.

use crate::PianoStenoApp;
use eframe::egui;

impl eframe::App for PianoStenoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_keys(&ctx);
        self.drain_alsa();
        let now = self.now();
        let fx = self.engine.tick(now);
        self.apply(fx);

        self.top_panel(ui);
        self.text_panel(ui, &ctx);
        self.midi_panel(ui);
        self.central_panel(ui);
    }
}

impl PianoStenoApp {
    fn top_panel(&self, ui: &mut egui::Ui) {
        egui::Panel::top("top").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("PianoSteno");
                ui.separator();
                ui.label(format!("profile {} · {} bpm", self.profile, self.bpm));
                ui.separator();
                let snap = self.engine.snapshot();
                ui.label(format!(
                    "state {:?} · phase {} · cell {}",
                    snap.state, snap.phase, snap.cell_index
                ));
                if !snap.pending.is_empty() {
                    ui.label(format!("pending {}", snap.pending));
                }
                ui.separator();
                ui.label("source: in-focus QWERTY (synthetic velocity, fingers unknown)");
            });
        });
    }

    fn text_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::Panel::left("text")
            .resizable(true)
            .default_size(360.0)
            .show(ui, |ui| {
                ui.heading("Document (exact UTF-8)");
                self.text_action_row(ui, ctx);
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(self.doc.text()).monospace())
                                .wrap(),
                        );
                    });
                ui.separator();
                ui.label(format!(
                    "revision {} · undo depth {}",
                    self.doc.revision(),
                    self.doc.undo_depth()
                ));
                self.hint_panel(ui);
            });
    }

    fn text_action_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            if ui.button("Copy").clicked() {
                ctx.copy_text(self.doc.text().to_string());
            }
            if ui.button("Reset music").clicked() {
                self.reset_music();
            }
            if ui.button("Undo token").clicked() {
                if let Err(e) = self.doc.apply(pianosteno_model::Action::UndoToken) {
                    self.status = format!("undo: {e}");
                }
            }
            if ui.button("Backspace").clicked() {
                if let Err(e) = self.doc.apply(pianosteno_model::Action::DeleteGrapheme) {
                    self.status = format!("delete: {e}");
                }
            }
            if ui.button("Finish UI").clicked() {
                let fx = self.engine.finish_session();
                self.apply(fx);
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Save text").clicked() {
                self.save_text();
            }
            if ui.button("Export replay").clicked() {
                self.export_replay();
            }
            if ui.button("Exact").clicked() {
                self.apply_action(pianosteno_model::Action::SetMode {
                    mode: pianosteno_model::EntryMode::Exact,
                });
            }
            if ui.button("Formatted").clicked() {
                self.apply_action(pianosteno_model::Action::SetMode {
                    mode: pianosteno_model::EntryMode::Formatted,
                });
            }
            if ui.button("Literal").clicked() {
                self.apply_action(pianosteno_model::Action::ToggleLiteralMode);
            }
        });
    }

    fn hint_panel(&self, ui: &mut egui::Ui) {
        if !self.hints.is_empty() {
            ui.collapsing("Available outlines (hint only)", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(140.0)
                    .show(ui, |ui| {
                        for h in &self.hints {
                            ui.label(h);
                        }
                    });
            });
        }
    }

    fn midi_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::right("midi")
            .resizable(true)
            .default_size(290.0)
            .show(ui, |ui| {
                ui.heading("MIDI");
                ui.label("ALSA (VMPK or FP-10)");
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.port_input);
                    if ui.button("Connect").clicked() {
                        self.connect_alsa();
                    }
                });
                if ui.button("List ports").clicked() {
                    self.list_ports();
                }
                for p in &self.ports {
                    ui.label(p);
                }
                self.alsa_status(ui);
                ui.separator();
                ui.label("Recent events");
                egui::ScrollArea::vertical()
                    .max_height(160.0)
                    .show(ui, |ui| {
                        for l in self.midi_log.iter().rev().take(20) {
                            ui.label(egui::RichText::new(l).monospace());
                        }
                    });
                ui.separator();
                self.recovery_status(ui);
                ui.separator();
                self.practice_panel(ui);
            });
    }

    fn alsa_status(&mut self, ui: &mut egui::Ui) {
        if self.alsa.is_some() {
            ui.colored_label(egui::Color32::GREEN, "ALSA session active");
            if ui.button("Disconnect").clicked() {
                if let Some(mut s) = self.alsa.take() {
                    s.stop();
                }
                self.alsa_rx = None;
                self.status = "ALSA disconnected".into();
            }
        }
    }

    fn recovery_status(&mut self, ui: &mut egui::Ui) {
        ui.label(if let Some(r) = &self.recovery {
            format!("Recovery: {r}")
        } else {
            "No recovery pending".into()
        });
        if self.recovery.is_some() && ui.button("Retry grid at now").clicked() {
            let now = self.now();
            let fx = self.engine.retry(now);
            self.apply(fx);
            self.recovery = None;
        }
    }

    fn central_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            self.tempo_controls(ui);
            ui.separator();
            self.draw_keyboard(ui);
            ui.separator();
            self.draw_current_cell(ui);
            ui.separator();
            ui.label(egui::RichText::new(&self.status).monospace());
            ui.label("No audio is synthesized. The instrument or VMPK produces the sound; this window only observes MIDI. QWERTY velocity is simulated and fingers are not observed.");
        });
    }

    fn tempo_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("BPM");
            let mut bpm = self.bpm;
            if ui
                .add(egui::DragValue::new(&mut bpm).range(30..=200))
                .changed()
            {
                self.bpm = bpm;
            }
            if ui.button("Apply tempo/profile").clicked() {
                self.rebuild_engine();
            }
            if ui.button("Export MIDI").clicked() {
                self.export_midi();
            }
        });
    }
}

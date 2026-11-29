//! Practice scheduler panel.

use crate::PianoStenoApp;
use eframe::egui;

impl PianoStenoApp {
    pub(crate) fn practice_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Practice");
        for line in self.practice_lines() {
            ui.label(line);
        }
        if ui.button("Record observed session").clicked() {
            self.record_session_evidence();
        }
        if ui.button("Save learning").clicked() {
            self.save_learning();
            self.status = "learning state saved".into();
        }
        ui.label("Technique skills (fingering, posture, voice leading) require teacher/camera evidence; MIDI never upgrades them.");
        ui.separator();
        ui.label(format!(
            "entry mode {:?} · literal {}",
            self.doc.mode(),
            self.doc.literal_mode()
        ));
    }
}

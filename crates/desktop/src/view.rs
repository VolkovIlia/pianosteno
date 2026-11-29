//! Current-cell note readout for the central panel.

use crate::PianoStenoApp;
use eframe::egui;

impl PianoStenoApp {
    pub(crate) fn draw_current_cell(&self, ui: &mut egui::Ui) {
        let snap = self.engine.snapshot();
        ui.horizontal(|ui| {
            ui.label(format!("phase {}", snap.phase));
            let (label, function) =
                pianosteno_engine::phase_label(pianosteno_model::Phase(snap.phase));
            ui.label(format!("{label} ({function:?})"));
            if let Some(c) = self.last_cell {
                ui.label(format!("last cell {c}"));
            }
        });
        match &self.score {
            Some(score) => {
                for l in self.cell_note_lines(score, snap.cell_index) {
                    ui.label(egui::RichText::new(l).monospace());
                }
            }
            None => {
                ui.label(
                    "Play the first cell: bass at the start, then the arpeggiated right hand.",
                );
            }
        }
    }

    fn cell_note_lines(&self, score: &pianosteno_model::Score, cell_index: u64) -> Vec<String> {
        let last = (score.cell_count() as u64).saturating_sub(1);
        let cell = cell_index.min(last);
        let mut lines: Vec<String> = score
            .notes
            .iter()
            .filter(|n| n.slot as u64 / score.slots_per_cell as u64 == cell)
            .map(format_note)
            .collect();
        if lines.is_empty() {
            lines.push("No notes in the current cell.".into());
        }
        lines
    }
}

fn format_note(n: &pianosteno_model::ScoreNote) -> String {
    format!(
        "{} {} {} finger {} role {:?}",
        n.pitch,
        pianosteno_model::Pitch::new(n.pitch).unwrap().name(),
        match n.hand {
            pianosteno_model::Hand::Left => "LH",
            pianosteno_model::Hand::Right => "RH",
        },
        n.finger
            .map(|f| f.get().to_string())
            .unwrap_or_else(|| "?".into()),
        n.role
    )
}

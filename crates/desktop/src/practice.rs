//! Learning-state persistence and honest practice summaries.
//!
//! Simulator/QWERTY sessions never update `LearningState`: only real MIDI
//! observations reach `apply_learning` (see `practice_metrics`).

use crate::ui::StatusKind;
use crate::PianoStenoApp;

impl PianoStenoApp {
    pub(crate) fn save_learning(&mut self) {
        let json = match self.learning.to_json() {
            Ok(j) => j,
            Err(e) => {
                self.ui
                    .set_status(StatusKind::Error, format!("learning JSON: {e}"));
                return;
            }
        };
        if let Some(s) = &self.storage {
            if let Err(e) = s.save_learning_json("R3", &json, "now") {
                self.ui
                    .set_status(StatusKind::Error, format!("learning save: {e}"));
            }
        }
    }
}

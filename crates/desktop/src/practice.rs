//! Practice evidence and scheduler UI helpers.

use crate::PianoStenoApp;
use pianosteno_learning::{EvidenceSource, Skill};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

impl PianoStenoApp {
    pub(crate) fn record_session_evidence(&mut self) {
        let total = self.session_accepted + self.session_rejected;
        if total == 0 {
            self.status = "no observed cells yet".into();
            return;
        }
        let q = self.session_accepted as f64 / total as f64;
        let now = now_us();
        let mut errors = Vec::new();
        for skill in [Skill::PitchAccuracy, Skill::Rhythm] {
            if let Err(e) =
                self.learning
                    .observe(skill, q, EvidenceSource::MidiObserved, now, Some(self.bpm))
            {
                errors.push(e.to_string());
            }
        }
        self.session_accepted = 0;
        self.session_rejected = 0;
        self.save_learning();
        self.status = if errors.is_empty() {
            format!(
                "recorded {}% cell acceptance for pitch/rhythm",
                (q * 100.0).round()
            )
        } else {
            format!("practice: {}", errors.join("; "))
        };
    }

    pub(crate) fn save_learning(&mut self) {
        let json = match self.learning.to_json() {
            Ok(j) => j,
            Err(e) => {
                self.status = format!("learning JSON: {e}");
                return;
            }
        };
        if let Some(s) = &self.storage {
            if let Err(e) = s.save_learning_json("R3", &json, "now") {
                self.status = format!("learning save: {e}");
            }
        }
    }

    pub(crate) fn practice_lines(&self) -> Vec<String> {
        let now = now_us();
        let due = self.learning.due(now);
        let mut out = Vec::new();
        out.push(format!(
            "cells: {} accepted / {} rejected this session",
            self.session_accepted, self.session_rejected
        ));
        for s in self.learning.weakest().into_iter().take(4) {
            out.push(format!(
                "{}: {:.0}% ({} samples)",
                s.skill.label(),
                s.mastery() * 100.0,
                s.samples
            ));
        }
        if !due.is_empty() {
            out.push(format!("{} skill(s) due for review", due.len()));
        }
        out
    }
}

//! Measured practice observations. Simulator evidence is displayed but never
//! upgrades a technique skill; hardware evidence updates only the skills the
//! observation can actually support (pitch, rhythm, chord evenness).

use pianosteno_engine::{CellObservation, EngineEffect};
use pianosteno_learning::{EvidenceSource, LearningState, Skill};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PracticeStats {
    pub attempts: u64,
    pub accepted: u64,
    pub rejected: u64,
    pub cells: u64,
    pub tokens: u64,
    pub hardware_cells: u64,
    residuals_us: Vec<i64>,
    spreads_us: Vec<u64>,
    velocities: Vec<u8>,
}

impl PracticeStats {
    pub fn on_effect(&mut self, effect: &EngineEffect) {
        match effect {
            EngineEffect::CellAccepted { .. } => {
                self.attempts += 1;
                self.accepted += 1;
                self.cells += 1;
            }
            EngineEffect::CellRejected { .. } => {
                self.attempts += 1;
                self.rejected += 1;
            }
            EngineEffect::Text { .. } => self.tokens += 1,
            _ => {}
        }
    }

    /// Record one accepted-cell observation. Returns the per-skill qualities
    /// that hardware evidence supports; empty for synthetic sources.
    pub fn on_observation(&mut self, obs: &CellObservation) -> Vec<(Skill, f64)> {
        let mut slot_times: Vec<(u32, u64)> = Vec::with_capacity(obs.observed.len());
        for a in &obs.observed {
            let nominal = obs.origin_us + a.slot as u64 * obs.slot_us;
            self.residuals_us.push(a.t_us as i64 - nominal as i64);
            self.velocities.push(a.velocity);
            slot_times.push((a.slot, a.t_us));
        }
        // Chord spread: widest gap among attacks quantized to the same slot.
        slot_times.sort_unstable();
        let mut i = 0;
        while i < slot_times.len() {
            let slot = slot_times[i].0;
            let mut j = i;
            while j < slot_times.len() && slot_times[j].0 == slot {
                j += 1;
            }
            if j - i > 1 {
                let spread = slot_times[j - 1].1 - slot_times[i].1;
                self.spreads_us.push(spread);
            }
            i = j;
        }
        if obs.caps.synthetic {
            return Vec::new();
        }
        self.hardware_cells += 1;
        // An observation exists only for a cell that matched its expected
        // signature, so pitch accuracy for this sample is 1.0.
        let mut out = vec![(Skill::PitchAccuracy, 1.0)];
        if let Some((_, q)) = rhythm_quality(&self.residuals_us, obs.slot_us) {
            out.push((Skill::Rhythm, q));
        }
        if let Some((_, q)) = chord_quality(&self.spreads_us, obs.slot_us) {
            out.push((Skill::ChordEvenness, q));
        }
        out
    }

    pub fn rhythm(&self, slot_us: u64) -> Option<(u64, f64)> {
        rhythm_quality(&self.residuals_us, slot_us)
    }

    pub fn chord_evenness(&self, slot_us: u64) -> Option<(u64, f64)> {
        chord_quality(&self.spreads_us, slot_us)
    }

    /// Median and 95th percentile of absolute timing residuals.
    pub fn timing_percentiles(&self) -> Option<(u64, u64)> {
        if self.residuals_us.is_empty() {
            return None;
        }
        let mut v: Vec<u64> = self.residuals_us.iter().map(|r| r.unsigned_abs()).collect();
        v.sort_unstable();
        let med = v[v.len() / 2];
        let p95 = v[(v.len() * 95 / 100).min(v.len() - 1)];
        Some((med, p95))
    }

    pub fn velocity_range(&self) -> Option<(u8, u8)> {
        if self.velocities.is_empty() {
            return None;
        }
        Some((
            *self.velocities.iter().min().unwrap(),
            *self.velocities.iter().max().unwrap(),
        ))
    }

    pub fn accuracy(&self) -> Option<f64> {
        (self.attempts > 0).then(|| self.accepted as f64 / self.attempts as f64)
    }

    /// One line for the UI, always labelled with the source class.
    pub fn simulator_summary(&self) -> String {
        format!(
            "симулятор/QWERTY; не техника · атаки {}/{} · ячейки {} · токены {}",
            self.accepted, self.attempts, self.cells, self.tokens
        )
    }
}

/// `1 - median_abs_deviation / max(15 ms, slot/4)`, clamped to [0,1].
pub fn rhythm_quality(residuals: &[i64], slot_us: u64) -> Option<(u64, f64)> {
    if residuals.is_empty() {
        return None;
    }
    let mut v: Vec<u64> = residuals.iter().map(|r| r.unsigned_abs()).collect();
    v.sort_unstable();
    let med = v[v.len() / 2];
    let tolerance = 15_000u64.max(slot_us / 4);
    let q = (1.0 - med as f64 / tolerance as f64).clamp(0.0, 1.0);
    Some((med, q))
}

/// `1 - median_spread / max(15 ms, slot/4)`, clamped to [0,1].
pub fn chord_quality(spreads: &[u64], slot_us: u64) -> Option<(u64, f64)> {
    if spreads.is_empty() {
        return None;
    }
    let mut v = spreads.to_vec();
    v.sort_unstable();
    let med = v[v.len() / 2];
    let tolerance = 15_000u64.max(slot_us / 4);
    let q = (1.0 - med as f64 / tolerance as f64).clamp(0.0, 1.0);
    Some((med, q))
}

/// Apply the hardware-supported qualities to a learning state. Synthetic
/// observations never reach this function.
pub fn apply_learning(
    learning: &mut LearningState,
    updates: &[(Skill, f64)],
    now_us: u64,
    bpm: u16,
) -> Vec<String> {
    let mut errors = Vec::new();
    for (skill, q) in updates {
        if let Err(e) =
            learning.observe(*skill, *q, EvidenceSource::MidiObserved, now_us, Some(bpm))
        {
            errors.push(e.to_string());
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianosteno_engine::ObservedAttack;
    use pianosteno_model::{GestureSignature, QuantizedOnset, SourceCaps};

    fn obs(synthetic: bool) -> CellObservation {
        CellObservation {
            cell: 0,
            phase: 0,
            digit: 0,
            expected: GestureSignature::new(vec![
                QuantizedOnset::new(0, 60).unwrap(),
                QuantizedOnset::new(0, 48).unwrap(),
            ]),
            observed: vec![
                ObservedAttack {
                    slot: 0,
                    pitch: 60,
                    t_us: 1_000_000,
                    velocity: 80,
                },
                ObservedAttack {
                    slot: 0,
                    pitch: 48,
                    t_us: 1_012_000,
                    velocity: 70,
                },
            ],
            origin_us: 1_000_000,
            slot_us: 236_111,
            caps: if synthetic {
                SourceCaps::qwerty()
            } else {
                SourceCaps::hardware()
            },
        }
    }

    #[test]
    fn simulator_observations_never_produce_skill_updates() {
        let mut stats = PracticeStats::default();
        assert!(stats.on_observation(&obs(true)).is_empty());
        assert_eq!(stats.hardware_cells, 0);
        assert_eq!(stats.chord_evenness(236_111).unwrap().0, 12_000);
    }

    #[test]
    fn hardware_observations_cover_only_supported_skills() {
        let mut stats = PracticeStats::default();
        let updates = stats.on_observation(&obs(false));
        let skills: Vec<Skill> = updates.iter().map(|(s, _)| *s).collect();
        assert!(skills.contains(&Skill::PitchAccuracy));
        assert!(skills.contains(&Skill::Rhythm));
        assert!(skills.contains(&Skill::ChordEvenness));
        assert!(!skills.contains(&Skill::DynamicControl));
        assert!(!skills.contains(&Skill::Articulation));
        assert!(!skills.contains(&Skill::ScaleFingering));
        assert_eq!(stats.hardware_cells, 1);
        assert_eq!(stats.velocity_range(), Some((70, 80)));
    }

    #[test]
    fn quality_is_clamped_and_degrades_with_error() {
        assert_eq!(rhythm_quality(&[0, 0, 0], 200_000).unwrap().1, 1.0);
        assert_eq!(rhythm_quality(&[100_000], 200_000).unwrap().1, 0.0);
        assert_eq!(chord_quality(&[0], 200_000).unwrap().1, 1.0);
        assert!(chord_quality(&[1_000], 200_000).unwrap().1 > 0.9);
        assert!(rhythm_quality(&[], 1).is_none());
        assert!(chord_quality(&[], 1).is_none());
    }

    #[test]
    fn a_rejected_cell_counts_as_an_attempt_not_a_cell() {
        let mut stats = PracticeStats::default();
        stats.on_effect(&EngineEffect::CellRejected {
            cell: 0,
            phase: 0,
            reason: pianosteno_engine::RejectReason::AlreadyFinished,
            observed: String::new(),
        });
        assert_eq!((stats.attempts, stats.accepted, stats.rejected), (1, 0, 1));
        assert_eq!(stats.accuracy(), Some(0.0));
    }
}

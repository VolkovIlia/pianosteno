//! Score materialization: performable notes from cells with declared fingers.

use crate::engine::spec_for;
use crate::{Engine, EngineConfig};
use pianosteno_carrier::Cell;
use pianosteno_model::{Hand, Meter, NoteRole, ProfileId, Result, Score, ScoreNote, Voice};
use pianosteno_stenocode::Lexicon;

impl Engine {
    /// Build a performable score from materialized cells with declared fingers.
    pub fn score_from_cells(&self, cells: &[Cell]) -> Result<Score> {
        let spec = spec_for(self.config.carrier);
        let slots = self.carrier.slots_per_cell() as u32;
        let mut notes = Vec::new();
        for (ci, cell) in cells.iter().enumerate() {
            let base = ci as u32 * slots;
            notes.extend(self.right_hand_notes(cell, base, slots)?);
            notes.extend(self.left_hand_notes(cell, base, slots)?);
        }
        let score = Score {
            schema_version: 1,
            profile_id: ProfileId::new(spec.id.0.clone()),
            key: spec.key,
            meter: Meter {
                beats: spec.meter.beats,
                beat_type: spec.meter.beat_type,
            },
            bpm: self.config.bpm,
            slots_per_cell: slots,
            notes,
        };
        score.validate_basic()?;
        Ok(score)
    }

    /// Right hand: duration until the next onset in the same cell or the end.
    fn right_hand_notes(&self, cell: &Cell, base: u32, slots: u32) -> Result<Vec<ScoreNote>> {
        let mut rh: Vec<(u32, u8)> = cell
            .right
            .iter()
            .enumerate()
            .map(|(s, p)| (s as u32, *p))
            .collect();
        rh.sort_unstable();
        let mut notes = Vec::new();
        for (i, (slot, pitch)) in rh.iter().enumerate() {
            let end = rh.get(i + 1).map(|(s, _)| *s).unwrap_or(slots);
            let dur = (end.saturating_sub(*slot)).max(1);
            let mut n = ScoreNote::new(
                *pitch,
                base + slot,
                dur,
                Hand::Right,
                Voice::Upper,
                NoteRole::ChordTone,
            )?;
            if let Some(f) = self.carrier.rh_finger(cell.phase, *pitch) {
                n = n.with_finger(pianosteno_model::Finger::new(f)?);
            }
            n = n.with_harmony(self.carrier.phase(cell.phase).function);
            notes.push(n);
        }
        Ok(notes)
    }

    /// Left hand: bass attacks until the next attack or the cell end.
    fn left_hand_notes(&self, cell: &Cell, base: u32, slots: u32) -> Result<Vec<ScoreNote>> {
        let mut attacks = cell.left_attacks.clone();
        attacks.sort_unstable();
        let mut notes = Vec::new();
        for (i, slot) in attacks.iter().enumerate() {
            let end = attacks.get(i + 1).copied().unwrap_or(slots as u8) as u32;
            let dur = (end.saturating_sub(*slot as u32)).max(1);
            let mut n = ScoreNote::new(
                cell.bass,
                base + *slot as u32,
                dur,
                Hand::Left,
                Voice::Bass,
                NoteRole::Bass,
            )?;
            n = n.with_finger(pianosteno_model::Finger::new(
                self.carrier.phase(cell.phase).lh_finger,
            )?);
            n = n.with_harmony(self.carrier.phase(cell.phase).function);
            notes.push(n);
        }
        Ok(notes)
    }
}

/// Build a 2/4 or 3/4 score's notes from a carrier digit stream.
pub fn score_for_digits(
    config: &EngineConfig,
    lexicon: Lexicon,
    digits: &str,
) -> Result<(Engine, Vec<Cell>, Score)> {
    let engine = Engine::new(config.clone(), lexicon)?;
    let cells = engine.cells_for_digits(digits)?;
    let score = engine.score_from_cells(&cells)?;
    Ok((engine, cells, score))
}

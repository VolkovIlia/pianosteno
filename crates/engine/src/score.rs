//! Score materialization: performable notes from cells with declared fingers.
//!
//! The free functions take the carrier and profile explicitly so an owner
//! without an `Engine` (the desktop worker, a report, a test) can materialize
//! the same notes without owning session state.

use crate::engine::spec_for;
use crate::{Engine, EngineConfig};
use pianosteno_carrier::{Carrier, CarrierKind, Cell};
use pianosteno_model::{
    Digit, Hand, Meter, NoteRole, Phase, ProfileId, ProfileSpec, Result, Score, ScoreNote, Voice,
};
use pianosteno_stenocode::{Codec, Lexicon};

impl Engine {
    /// Build a performable score from materialized cells with declared fingers.
    pub fn score_from_cells(&self, cells: &[Cell]) -> Result<Score> {
        notes_from_cells(
            &self.carrier,
            &spec_for(self.config.carrier),
            self.config.bpm,
            cells,
        )
    }

    /// Notes for one accepted cell, appended in slot order. `cell_index` is the
    /// absolute cell position; `digit` is the accepted digit.
    pub fn cell_score_notes(&self, cell_index: u64, digit: u8) -> Result<(Vec<ScoreNote>, u32)> {
        let slots = self.carrier.slots_per_cell() as u32;
        let phase = Phase((cell_index % 4) as u8);
        let digit = Digit::new(digit)?;
        let cell = self.carrier.cell(phase, digit)?;
        let base = u32::try_from(cell_index)
            .ok()
            .and_then(|i| i.checked_mul(slots))
            .ok_or_else(|| pianosteno_model::Error::Carrier("cell index overflow".into()))?;
        let mut notes = right_hand_notes(&self.carrier, cell, base, slots)?;
        notes.extend(left_hand_notes(&self.carrier, cell, base, slots)?);
        Ok((notes, slots))
    }

    pub fn empty_score(&self) -> Score {
        let spec = spec_for(self.config.carrier);
        Score {
            schema_version: 1,
            profile_id: ProfileId::new(spec.id.0.clone()),
            key: spec.key,
            meter: Meter {
                beats: spec.meter.beats,
                beat_type: spec.meter.beat_type,
            },
            bpm: self.config.bpm,
            slots_per_cell: self.carrier.slots_per_cell() as u32,
            notes: Vec::new(),
        }
    }
}

fn notes_from_cells(
    carrier: &Carrier,
    spec: &ProfileSpec,
    bpm: u16,
    cells: &[Cell],
) -> Result<Score> {
    let slots = carrier.slots_per_cell() as u32;
    let mut notes = Vec::new();
    for (ci, cell) in cells.iter().enumerate() {
        let base = ci as u32 * slots;
        notes.extend(right_hand_notes(carrier, cell, base, slots)?);
        notes.extend(left_hand_notes(carrier, cell, base, slots)?);
    }
    let score = Score {
        schema_version: 1,
        profile_id: ProfileId::new(spec.id.0.clone()),
        key: spec.key,
        meter: Meter {
            beats: spec.meter.beats,
            beat_type: spec.meter.beat_type,
        },
        bpm,
        slots_per_cell: slots,
        notes,
    };
    score.validate_basic()?;
    Ok(score)
}

/// Right hand: duration until the next onset in the same cell or the end.
fn right_hand_notes(
    carrier: &Carrier,
    cell: &Cell,
    base: u32,
    slots: u32,
) -> Result<Vec<ScoreNote>> {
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
        if let Some(f) = carrier.rh_finger(cell.phase, *pitch) {
            n = n.with_finger(pianosteno_model::Finger::new(f)?);
        }
        n = n.with_harmony(carrier.phase(cell.phase).function);
        notes.push(n);
    }
    Ok(notes)
}

/// Left hand: bass attacks until the next attack or the cell end.
fn left_hand_notes(
    carrier: &Carrier,
    cell: &Cell,
    base: u32,
    slots: u32,
) -> Result<Vec<ScoreNote>> {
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
            carrier.phase(cell.phase).lh_finger,
        )?);
        n = n.with_harmony(carrier.phase(cell.phase).function);
        notes.push(n);
    }
    Ok(notes)
}

/// Materialize a digit stream into cells without an engine.
pub fn cells_for_digits(kind: CarrierKind, digits: &str) -> Result<Vec<Cell>> {
    Carrier::new(kind).cells_from_digits(digits)
}

/// Materialize a full score without an engine.
pub fn score_for_cells(kind: CarrierKind, bpm: u16, cells: &[Cell]) -> Result<Score> {
    notes_from_cells(&Carrier::new(kind), &spec_for(kind), bpm, cells)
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

/// Outlines available for hints. Read-only: no session state is consulted.
pub fn hints_from_codec(codec: &Codec, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    for (code, literal) in codec.literals() {
        if !literal.is_empty() {
            out.push(format!("{code} {literal}"));
        }
        if out.len() >= limit {
            break;
        }
    }
    out
}

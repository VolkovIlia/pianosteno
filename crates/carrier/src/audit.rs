//! Exhaustive single-edit audit over the declared mutation model.

use crate::types::{Carrier, LEFTEST_MIDI, RIGHTEST_MIDI};
use pianosteno_model::{GestureSignature, Pitch, QuantizedOnset, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutationAudit {
    pub rejected_single_note_deletions: u64,
    pub rejected_single_note_insertions: u64,
    pub rejected_same_slot_pitch_substitutions: u64,
    pub rejected_single_note_slot_shifts: u64,
    pub undetected_single_note_slot_shifts: u64,
}

#[derive(Default)]
struct Counts {
    deleted: u64,
    added: u64,
    substituted: u64,
    shifted: u64,
    undetected_shift: u64,
}

impl Carrier {
    /// Exhaustive single-edit audit over the declared mutation model. The
    /// counts are evidence, not a completeness claim over human performance.
    pub fn mutation_audit(&self) -> Result<MutationAudit> {
        let mut counts = Counts::default();
        for p in 0..4usize {
            for c in &self.book[p] {
                let onsets = cell_onsets(c);
                self.audit_cell(p, &onsets, &mut counts);
            }
        }
        Ok(MutationAudit {
            rejected_single_note_deletions: counts.deleted,
            rejected_single_note_insertions: counts.added,
            rejected_same_slot_pitch_substitutions: counts.substituted,
            rejected_single_note_slot_shifts: counts.shifted,
            undetected_single_note_slot_shifts: counts.undetected_shift,
        })
    }

    /// Deletions, substitutions, and slot shifts for every note of one cell,
    /// then the insertion sweep over all slots.
    fn audit_cell(&self, p: usize, onsets: &[(u32, u8)], counts: &mut Counts) {
        let slots = self.slots_per_cell() as u32;
        for (i, &(slot, pitch)) in onsets.iter().enumerate() {
            let rem: Vec<(u32, u8)> = onsets
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, v)| *v)
                .collect();
            self.audit_removal(p, slot, pitch, &rem, counts);
            self.audit_shift(p, slot, pitch, &rem, slots, counts);
        }
        self.audit_insertions(p, onsets, slots, counts);
    }

    /// One note deleted and every same-slot pitch replacement.
    fn audit_removal(
        &self,
        p: usize,
        slot: u32,
        pitch: u8,
        rem: &[(u32, u8)],
        counts: &mut Counts,
    ) {
        if !self.contains_signature(p, rem) {
            counts.deleted += 1;
        }
        for replacement in LEFTEST_MIDI..=RIGHTEST_MIDI {
            if replacement == pitch {
                continue;
            }
            let mut v = rem.to_vec();
            v.push((slot, replacement));
            v.sort_unstable();
            if !self.contains_signature(p, &v) {
                counts.substituted += 1;
            }
        }
    }

    /// Move one note's onset to every other slot.
    fn audit_shift(
        &self,
        p: usize,
        slot: u32,
        pitch: u8,
        rem: &[(u32, u8)],
        slots: u32,
        counts: &mut Counts,
    ) {
        for other in 0..slots {
            if other == slot {
                continue;
            }
            let mut v = rem.to_vec();
            v.push((other, pitch));
            v.sort_unstable();
            if self.contains_signature(p, &v) {
                counts.undetected_shift += 1;
            } else {
                counts.shifted += 1;
            }
        }
    }

    /// Add one pitch at every slot.
    fn audit_insertions(&self, p: usize, onsets: &[(u32, u8)], slots: u32, counts: &mut Counts) {
        for slot in 0..slots {
            for pitch in LEFTEST_MIDI..=RIGHTEST_MIDI {
                let mut v = onsets.to_vec();
                v.push((slot, pitch));
                v.sort_unstable();
                if !self.contains_signature(p, &v) {
                    counts.added += 1;
                }
            }
        }
    }

    fn contains_signature(&self, phase: usize, onsets: &[(u32, u8)]) -> bool {
        let sig = GestureSignature::new(
            onsets
                .iter()
                .map(|(s, n)| QuantizedOnset {
                    slot: pianosteno_model::Slot(*s),
                    pitch: Pitch::new(*n).expect("audit pitches are valid MIDI"),
                })
                .collect(),
        );
        self.lookup[phase].contains_key(&sig)
    }
}

/// Sorted `(slot, pitch)` view of a cell, cross-checked against its canonical
/// signature.
fn cell_onsets(c: &crate::types::Cell) -> Vec<(u32, u8)> {
    let mut onsets: Vec<(u32, u8)> = c
        .right
        .iter()
        .enumerate()
        .map(|(i, n)| (i as u32, *n))
        .collect();
    onsets.extend(c.left_attacks.iter().map(|s| (*s as u32, c.bass)));
    onsets.sort_unstable();
    debug_assert_eq!(
        GestureSignature::new(
            onsets
                .iter()
                .map(|(s, n)| QuantizedOnset {
                    slot: pianosteno_model::Slot(*s),
                    pitch: Pitch::new(*n).unwrap(),
                })
                .collect()
        ),
        c.onsets()
    );
    onsets
}

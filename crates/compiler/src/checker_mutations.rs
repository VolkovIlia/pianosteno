//! Independent recomputation of the mutation audit from observable onsets.

use super::voice::onsets;
use super::CheckReport;
use crate::bundle::{CellSnapshot, DictionaryBundle};
use std::collections::HashSet;

const SLOTS: u32 = 6;

#[derive(Default)]
struct Counts {
    deletions: u64,
    insertions: u64,
    substitutions: u64,
    shifts: u64,
    undetected: u64,
}

pub(super) fn verify_mutation_audit(
    book: &[Vec<&CellSnapshot>],
    per_phase: &[HashSet<Vec<(u32, u8)>>],
    b: &DictionaryBundle,
    r: &mut CheckReport,
) {
    let c = recompute(book, per_phase);
    r.counts.rejected_deletions = c.deletions;
    r.counts.rejected_insertions = c.insertions;
    r.counts.rejected_substitutions = c.substitutions;
    r.counts.rejected_shifts = c.shifts;
    r.counts.undetected_shifts = c.undetected;
    let m = &b.mutation_audit;
    if m.rejected_single_note_deletions != c.deletions
        || m.rejected_single_note_insertions != c.insertions
        || m.rejected_same_slot_pitch_substitutions != c.substitutions
        || m.rejected_single_note_slot_shifts != c.shifts
        || m.undetected_single_note_slot_shifts != c.undetected
    {
        r.add(
            "mutations",
            format!(
                "stored audit {:?} disagrees with independent recompute del={} ins={} sub={} shift={} undet={}",
                m, c.deletions, c.insertions, c.substitutions, c.shifts, c.undetected
            ),
        );
    }
}

fn recompute(book: &[Vec<&CellSnapshot>], per_phase: &[HashSet<Vec<(u32, u8)>>]) -> Counts {
    let mut c = Counts::default();
    for p in 0..4usize {
        for cell in &book[p] {
            let on = onsets(cell);
            let lookup = &per_phase[p];
            for (i, &(slot, pitch)) in on.iter().enumerate() {
                note_variants(&on, i, (slot, pitch), lookup, &mut c);
            }
            count_insertions(&on, lookup, &mut c);
        }
    }
    c
}

fn note_variants(
    on: &[(u32, u8)],
    i: usize,
    (slot, pitch): (u32, u8),
    lookup: &HashSet<Vec<(u32, u8)>>,
    c: &mut Counts,
) {
    let rem: Vec<(u32, u8)> = on
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != i)
        .map(|(_, v)| *v)
        .collect();
    let mut sig = rem.clone();
    sig.sort_unstable();
    if !lookup.contains(&sig) {
        c.deletions += 1;
    }
    for rep in 21u8..=108 {
        if rep == pitch {
            continue;
        }
        let mut v = rem.clone();
        v.push((slot, rep));
        v.sort_unstable();
        if !lookup.contains(&v) {
            c.substitutions += 1;
        }
    }
    for other in 0..SLOTS {
        if other == slot {
            continue;
        }
        let mut v = rem.clone();
        v.push((other, pitch));
        v.sort_unstable();
        if lookup.contains(&v) {
            c.undetected += 1;
        } else {
            c.shifts += 1;
        }
    }
}

fn count_insertions(on: &[(u32, u8)], lookup: &HashSet<Vec<(u32, u8)>>, c: &mut Counts) {
    for slot in 0..SLOTS {
        for pitch in 21u8..=108 {
            let mut v = on.to_vec();
            v.push((slot, pitch));
            v.sort_unstable();
            if !lookup.contains(&v) {
                c.insertions += 1;
            }
        }
    }
}

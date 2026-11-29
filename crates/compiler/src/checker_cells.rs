//! Cell graph checks: identity, per-phase coverage, hand shape and pitch
//! membership, plus orchestration of voice-leading and mutation audits.

use super::voice;
use super::CheckReport;
use crate::bundle::{CellSnapshot, DictionaryBundle};
use std::collections::HashSet;

const CHORDS: [&[u8]; 4] = [&[0, 4, 7], &[5, 9, 0], &[7, 11, 2], &[0, 4, 7]];

pub(super) fn verify_cells(b: &DictionaryBundle, r: &mut CheckReport) {
    r.mark("cell_graph");
    r.mark("voice_leading");
    r.mark("mutations");
    if b.cells.len() != 64 {
        r.add(
            "cell_graph",
            format!("expected 64 cells, got {}", b.cells.len()),
        );
    }
    r.counts.cells = b.cells.len();
    let mut per_phase: Vec<HashSet<Vec<(u32, u8)>>> = vec![HashSet::new(); 4];
    let mut book: Vec<Vec<&CellSnapshot>> = vec![Vec::new(); 4];
    for c in &b.cells {
        index_cell(c, &mut book, &mut per_phase, r);
    }
    check_phase_coverage(&book, &per_phase, r);
    voice::verify_voice_leading(&book, r);
    check_hamming(r);
    super::mutations::verify_mutation_audit(&book, &per_phase, b, r);
    r.counts.unique_cells = per_phase.iter().map(|s| s.len()).sum();
}

fn index_cell<'a>(
    c: &'a CellSnapshot,
    book: &mut [Vec<&'a CellSnapshot>],
    per_phase: &mut [HashSet<Vec<(u32, u8)>>],
    r: &mut CheckReport,
) {
    if c.phase >= 4 || c.digit >= 16 {
        r.add(
            "cell_graph",
            format!("cell identity out of range {}/{}", c.phase, c.digit),
        );
        return;
    }
    book[c.phase as usize].push(c);
    if !per_phase[c.phase as usize].insert(voice::onsets(c)) {
        r.add(
            "cell_graph",
            format!("duplicate observable signature in phase {}", c.phase),
        );
    }
    check_cell_shape(c, r);
}

fn check_cell_shape(c: &CellSnapshot, r: &mut CheckReport) {
    let id = format!("cell {}/{}", c.phase, c.digit);
    if c.left_attacks.first() != Some(&0) {
        r.add("cell_graph", format!("{id} lacks bass at slot 0"));
    }
    if c.left_attacks.windows(2).any(|w| w[0] >= w[1]) {
        r.add("cell_graph", format!("{id} bass attacks not increasing"));
    }
    if c.right.is_empty() {
        r.add("cell_graph", format!("{id} has no RH notes"));
        return;
    }
    check_hand_range(c, &id, r);
    for p in c.right.iter().chain(std::iter::once(&c.bass)) {
        if !CHORDS[c.phase as usize].contains(&(p % 12)) {
            r.add("cell_graph", format!("{id} pitch {p} outside phase chord"));
        }
    }
}

fn check_hand_range(c: &CellSnapshot, id: &str, r: &mut CheckReport) {
    let min = *c.right.iter().min().unwrap();
    let max = *c.right.iter().max().unwrap();
    if c.bass >= min || max > 108 {
        r.add("cell_graph", format!("{id} hand order/range"));
    }
    if max.saturating_sub(min) > 9 {
        r.add("cell_graph", format!("{id} RH span > 9"));
    }
}

fn check_phase_coverage(
    book: &[Vec<&CellSnapshot>],
    per_phase: &[HashSet<Vec<(u32, u8)>>],
    r: &mut CheckReport,
) {
    for (p, row) in book.iter().enumerate() {
        if row.len() != 16 {
            r.add("cell_graph", format!("phase {p} has {} cells", row.len()));
        }
        if per_phase[p].len() != 16 {
            r.add(
                "cell_graph",
                format!("phase {p} has {} unique signatures", per_phase[p].len()),
            );
        }
    }
}

fn check_hamming(r: &mut CheckReport) {
    // Hamming distance from the digit bits.
    let bits = |d: u8| {
        let a = (d >> 3) & 1;
        let bb = (d >> 2) & 1;
        let c = (d >> 1) & 1;
        let e = d & 1;
        [a, bb, c, e, a ^ bb ^ e, a ^ c ^ e, bb ^ c ^ e]
    };
    let mut min = 7u8;
    for i in 0..16u8 {
        for j in (i + 1)..16u8 {
            let a = bits(i);
            let bb = bits(j);
            min = min.min(a.iter().zip(bb.iter()).filter(|(x, y)| x != y).count() as u8);
        }
    }
    if min != 3 {
        r.add(
            "cell_graph",
            format!("R3 Hamming distance {min}, expected 3"),
        );
    }
}

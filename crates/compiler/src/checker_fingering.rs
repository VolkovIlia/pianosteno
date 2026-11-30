//! Fingering certificate checks: every step and every one of the 1024 graph
//! edges is recomputed from the carrier, never trusted from the file.

use super::CheckReport;
use crate::bundle::DictionaryBundle;
use pianosteno_carrier::Carrier;
use pianosteno_engine::{Engine, EngineConfig};
use pianosteno_fingering::{
    edge_witness, witness, CellKey, EdgeTransition, HandProfile, WitnessStep,
};
use pianosteno_model::{Digit, Hand, Phase, RuleSeverity, Score};
use std::collections::BTreeSet;

const TIMING_EPSILON: f64 = 1e-6;

pub(super) fn verify_fingering(b: &DictionaryBundle, r: &mut CheckReport) {
    r.mark("fingering");
    if b.fingering.steps.is_empty() {
        r.add("fingering", "empty fingering certificate");
        return;
    }
    if !b.fingering.unknown_finger_observation {
        r.add(
            "fingering",
            "certificate claims actual finger observation; MIDI cannot provide it",
        );
    }
    r.counts.fingerprint_steps = b.fingering.steps.len();

    check_steps(&b.fingering.steps, r);
    if b.fingering.profile_id != b.profile_id {
        r.add(
            "fingering",
            format!(
                "fingerprint profile {} does not match {}",
                b.fingering.profile_id, b.profile_id
            ),
        );
    }

    // The stored hand model must be the calibrated one, so recomputation has a
    // reference rather than a claim.
    let profile = HandProfile::adult_medium();
    if b.fingering.profile != profile {
        r.add(
            "fingering",
            "stored hand profile is not the calibrated adult-medium model",
        );
        return;
    }
    if b.fingering.certified_bpm == 0 || b.fingering.certified_bpm > b.metrics.bpm {
        r.add(
            "fingering",
            format!(
                "certified tempo {} is outside 1..={}",
                b.fingering.certified_bpm, b.metrics.bpm
            ),
        );
    }

    let carrier = Carrier::new(b.carrier);
    let Ok(engine) = Engine::new(
        EngineConfig::strict(b.carrier, b.fingering.certified_bpm),
        b.lexicon.clone(),
    ) else {
        r.add(
            "fingering",
            "cannot construct an engine for the certificate",
        );
        return;
    };
    let slot_us = engine.slot_us();

    // Path: the 64 cells in order, recomputed.
    match path_score(&carrier, &engine) {
        Ok(score) => match witness(&score, &profile) {
            Ok(reference) => {
                if reference.steps.len() != b.fingering.steps.len() {
                    r.add(
                        "fingering",
                        format!(
                            "path has {} steps, recomputed {}",
                            b.fingering.steps.len(),
                            reference.steps.len()
                        ),
                    );
                } else {
                    for (i, (stored, fresh)) in b
                        .fingering
                        .steps
                        .iter()
                        .zip(reference.steps.iter())
                        .enumerate()
                    {
                        compare_step(i, stored, fresh, r);
                    }
                }
                if (reference.total_cost - b.fingering.total_cost).abs() > TIMING_EPSILON {
                    r.add(
                        "fingering",
                        format!(
                            "path cost {} != recomputed {}",
                            b.fingering.total_cost, reference.total_cost
                        ),
                    );
                }
            }
            Err(e) => r.add(
                "fingering",
                format!("path is infeasible when recomputed: {e}"),
            ),
        },
        Err(e) => r.add("fingering", format!("cannot rebuild the path score: {e}")),
    }

    // Edges: exactly the 1024 `(phase, digit) -> ((phase+1)%4, digit)` pairs.
    let mut seen: BTreeSet<(CellKey, CellKey)> = BTreeSet::new();
    for edge in &b.fingering.edges {
        if !seen.insert((edge.from, edge.to)) {
            r.add(
                "fingering",
                format!("duplicate edge {:?} -> {:?}", edge.from, edge.to),
            );
        }
        if (edge.from.phase + 1) % 4 != edge.to.phase
            || edge.from.phase > 3
            || edge.from.digit > 15
            || edge.to.digit > 15
        {
            r.add(
                "fingering",
                format!("edge {:?} -> {:?} is not a phase step", edge.from, edge.to),
            );
            continue;
        }
        let (Ok(from_digit), Ok(to_digit)) =
            (Digit::new(edge.from.digit), Digit::new(edge.to.digit))
        else {
            r.add(
                "fingering",
                format!("edge {edge:?} has an out-of-range digit"),
            );
            continue;
        };
        let (Ok(from), Ok(to)) = (
            carrier.cell(Phase(edge.from.phase), from_digit),
            carrier.cell(Phase(edge.to.phase), to_digit),
        ) else {
            r.add("fingering", format!("edge {edge:?} is not a carrier cell"));
            continue;
        };
        let Ok(score) = engine.score_from_cells(&[from.clone(), to.clone()]) else {
            r.add("fingering", format!("cannot score edge {:?}", edge.from));
            continue;
        };
        match edge_witness(edge.from, edge.to, &score, &profile, slot_us) {
            Ok(fresh) => compare_edge(edge.from, edge.to, &edge.transitions, &fresh.transitions, r),
            Err(e) => r.add(
                "fingering",
                format!("edge {:?} -> {:?} is infeasible: {e}", edge.from, edge.to),
            ),
        }
    }
    if b.fingering.edges.len() != 1024 {
        r.add(
            "fingering",
            format!(
                "certificate carries {} edges, expected 1024",
                b.fingering.edges.len()
            ),
        );
    }
    if seen.len() != 1024 {
        r.add(
            "fingering",
            format!("{} distinct edges, expected 1024", seen.len()),
        );
    }
    let _ = RuleSeverity::Hard; // keep the shared severity vocabulary linked
}

fn path_score(carrier: &Carrier, engine: &Engine) -> pianosteno_model::Result<Score> {
    let mut cells = Vec::with_capacity(64);
    for phase in 0..4u8 {
        for digit in 0..16u8 {
            cells.push(carrier.cell(Phase(phase), Digit::new(digit)?)?.clone());
        }
    }
    engine.score_from_cells(&cells)
}

fn check_steps(steps: &[WitnessStep], r: &mut CheckReport) {
    for (i, s) in steps.iter().enumerate() {
        if s.fingers.len() != s.pitches.len() || s.pitches.is_empty() {
            r.add("fingering", format!("step {i} finger/pitch cardinality"));
            continue;
        }
        let set: BTreeSet<u8> = s.fingers.iter().copied().collect();
        if set.len() != s.fingers.len() || s.fingers.iter().any(|f| !(1..=5).contains(f)) {
            r.add(
                "fingering",
                format!("step {i} fingers not injective in 1..=5"),
            );
        }
        let ordered = match s.hand {
            Hand::Right => s.fingers.windows(2).all(|w| w[0] < w[1]),
            Hand::Left => s.fingers.windows(2).all(|w| w[0] > w[1]),
        };
        if !ordered {
            r.add(
                "fingering",
                format!("step {i} violates monotone hand order"),
            );
        }
    }
}

fn compare_step(index: usize, stored: &WitnessStep, fresh: &WitnessStep, r: &mut CheckReport) {
    if stored.hand != fresh.hand
        || stored.slot != fresh.slot
        || stored.duration_slots != fresh.duration_slots
        || stored.pitches != fresh.pitches
        || stored.fingers != fresh.fingers
    {
        r.add(
            "fingering",
            format!("step {index} differs from recomputation"),
        );
        return;
    }
    if (stored.estimated_ms_from_previous - fresh.estimated_ms_from_previous).abs() > TIMING_EPSILON
        || (stored.assignment_cost - fresh.assignment_cost).abs() > TIMING_EPSILON
    {
        r.add(
            "fingering",
            format!("step {index} timing or cost differs from recomputation"),
        );
    }
}

fn compare_edge(
    from: CellKey,
    to: CellKey,
    stored: &[EdgeTransition],
    fresh: &[EdgeTransition],
    r: &mut CheckReport,
) {
    if stored.len() != fresh.len() {
        r.add(
            "fingering",
            format!(
                "edge {from:?} -> {to:?} has {} transitions, recomputed {}",
                stored.len(),
                fresh.len()
            ),
        );
        return;
    }
    for (i, (a, b)) in stored.iter().zip(fresh.iter()).enumerate() {
        if a.hand != b.hand
            || a.from_slot != b.from_slot
            || a.to_slot != b.to_slot
            || a.from_pitches != b.from_pitches
            || a.to_pitches != b.to_pitches
            || a.from_fingers != b.from_fingers
            || a.to_fingers != b.to_fingers
        {
            r.add(
                "fingering",
                format!("edge {from:?} -> {to:?} transition {i} differs"),
            );
            continue;
        }
        if (a.required_ms - b.required_ms).abs() > TIMING_EPSILON
            || (a.available_ms - b.available_ms).abs() > TIMING_EPSILON
        {
            r.add(
                "fingering",
                format!("edge {from:?} -> {to:?} transition {i} timing differs"),
            );
        }
        if a.required_ms > a.available_ms {
            r.add(
                "fingering",
                format!("edge {from:?} -> {to:?} transition {i} exceeds its time budget"),
            );
        }
        if a.from_pitches.len() != a.from_fingers.len() || a.to_pitches.len() != a.to_fingers.len()
        {
            r.add(
                "fingering",
                format!("edge {from:?} -> {to:?} transition {i} finger cardinality"),
            );
        }
    }
}

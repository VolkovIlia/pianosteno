//! Timed chords, transition feasibility, and the certified witness path.

use crate::assignment::assignments;
use crate::geometry::HandProfile;
use pianosteno_model::{Error, Finger, Hand, Result, Score, ScoreNote};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimedChord {
    pub slot: u32,
    pub duration_slots: u32,
    pub pitches: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WitnessStep {
    pub hand: Hand,
    pub slot: u32,
    pub duration_slots: u32,
    pub pitches: Vec<u8>,
    pub fingers: Vec<u8>,
    /// Comfort cost of this chord's assignment under the declared hand model.
    pub assignment_cost: f64,
    pub estimated_ms_from_previous: f64,
}

/// One cell of the carrier graph, addressed by harmonic phase and digit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CellKey {
    pub phase: u8,
    pub digit: u8,
}

/// One hand transition inside a two-cell edge, with its measured timing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeTransition {
    pub hand: Hand,
    pub from_slot: u32,
    pub to_slot: u32,
    pub from_pitches: Vec<u8>,
    pub to_pitches: Vec<u8>,
    pub from_fingers: Vec<u8>,
    pub to_fingers: Vec<u8>,
    pub required_ms: f64,
    pub available_ms: f64,
}

/// Every transition of the two-cell score `from -> to`, in slot order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeWitness {
    pub from: CellKey,
    pub to: CellKey,
    pub transitions: Vec<EdgeTransition>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FingeringCertificate {
    pub profile_id: String,
    pub hand_profile: String,
    pub model_version: String,
    /// The full hand model, so the verifier can recompute without guessing.
    pub profile: HandProfile,
    /// Highest tempo at which all 1024 edges are feasible.
    pub certified_bpm: u16,
    pub steps: Vec<WitnessStep>,
    /// All 1024 `(phase, digit) -> ((phase+1) % 4, digit)` edges.
    pub edges: Vec<EdgeWitness>,
    pub total_cost: f64,
    pub unknown_finger_observation: bool,
    pub warnings: Vec<String>,
}

impl FingeringCertificate {
    pub fn all_finger_pairs(&self) -> Vec<(u8, u8)> {
        self.steps
            .iter()
            .flat_map(|s| s.fingers.windows(2).map(|w| (w[0], w[1])))
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Handed {
    Right,
    Left,
}

#[cfg(test)]
pub(crate) fn groups_for_tests(score: &Score, hand: Hand) -> Vec<TimedChord> {
    groups(score, hand)
}

#[cfg(test)]
pub(crate) fn slot_us_for_tests(score: &Score) -> Result<u64> {
    slot_us_inner(score)
}

fn groups(score: &Score, hand: Hand) -> Vec<TimedChord> {
    let mut map: BTreeMap<u32, (u32, Vec<u8>)> = BTreeMap::new();
    for n in &score.notes {
        if n.hand != hand {
            continue;
        }
        let e = map.entry(n.slot).or_insert((n.duration_slots, Vec::new()));
        e.0 = e.0.max(n.duration_slots);
        e.1.push(n.pitch);
    }
    map.into_iter()
        .map(|(slot, (duration_slots, mut pitches))| {
            pitches.sort_unstable();
            pitches.dedup();
            TimedChord {
                slot,
                duration_slots,
                pitches,
            }
        })
        .collect()
}

fn slot_us_inner(score: &Score) -> Result<u64> {
    if score.slots_per_cell == 0 || score.bpm == 0 {
        return Err(Error::Validation("zero tempo denominator".into()));
    }
    let num = 60_000_000u64 * score.meter.beats as u64;
    let den = score.bpm as u64 * score.slots_per_cell as u64;
    let us = num / den;
    if us == 0 {
        return Err(Error::Validation("slot shorter than 1us".into()));
    }
    Ok(us)
}

/// Measured timing of one hand transition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionDetail {
    pub required_ms: f64,
    pub available_ms: f64,
    pub feasible: bool,
}

fn transition_ms(
    prev: &WitnessStep,
    next: &WitnessStep,
    slot_us: u64,
    profile: &HandProfile,
) -> Result<(f64, bool)> {
    let detail = transition_detail(prev, next, slot_us, profile)?;
    Ok((detail.required_ms, detail.feasible))
}

/// Full timing detail, used by the certificate and its verifier.
pub fn transition_detail(
    prev: &WitnessStep,
    next: &WitnessStep,
    slot_us: u64,
    profile: &HandProfile,
) -> Result<TransitionDetail> {
    let nominal_release_slot =
        prev.slot as f64 + prev.duration_slots as f64 * profile.articulation_release_fraction;
    let release_us = (nominal_release_slot * slot_us as f64) as u64;
    let onset_us = next.slot as u64 * slot_us;
    if (onset_us as i64) < (release_us as i64) {
        return Err(Error::Validation("overlapping hands on one hand".into()));
    }
    let available_ms = (onset_us.saturating_sub(release_us)) as f64 / 1000.0;
    let mut required = profile.prepare_ms;
    let mut shared = false;
    let mut movement = 0.0f64;
    for (i, p) in prev.pitches.iter().enumerate() {
        let f = Finger::new(prev.fingers[i])?;
        if let Some(j) = next.pitches.iter().position(|q| q == p) {
            let g = Finger::new(next.fingers[j])?;
            shared = true;
            if f == g {
                required = required.max(profile.repeated_note_gap_ms);
            } else {
                let a = profile.geometry.key(*p)?.x_mm;
                let b = profile.geometry.key(next.pitches[j])?.x_mm;
                movement = movement.max((a - b).abs() / profile.travel_speed_mm_per_ms);
            }
        }
    }
    if !shared {
        movement = movement.max(stationary_or_reposition(prev, next, profile)?);
    }
    required += movement;
    Ok(TransitionDetail {
        required_ms: required,
        available_ms,
        feasible: required <= available_ms,
    })
}

/// Zero if both chords fit inside one calibrated hand span, otherwise the
/// reposition charge. This is deliberately a model, not an anatomical claim.
fn stationary_or_reposition(
    prev: &WitnessStep,
    next: &WitnessStep,
    profile: &HandProfile,
) -> Result<f64> {
    let mut all: Vec<u8> = prev.pitches.clone();
    all.extend(next.pitches.iter().copied());
    let low = *all.iter().min().unwrap();
    let high = *all.iter().max().unwrap();
    if profile.geometry.span_mm(low, high)? > profile.max_span_mm {
        Ok(profile.reposition_ms)
    } else {
        Ok(0.0)
    }
}

/// Build a certified fingering path for a score. Returns an error if any
/// simultaneous chord or transition is infeasible in the declared model.
pub fn witness(score: &Score, profile: &HandProfile) -> Result<FingeringCertificate> {
    score.validate_basic()?;
    let su = slot_us_inner(score)?;
    let mut steps: Vec<WitnessStep> = Vec::new();
    let mut total_cost = 0.0;
    for hand in [Hand::Right, Hand::Left] {
        let (hand_steps, hand_cost) = witness_hand(score, hand, profile, su)?;
        steps.extend(hand_steps);
        total_cost += hand_cost;
    }
    steps.sort_by_key(|s| (s.slot, s.hand as u8));
    Ok(certificate(score, profile, steps, total_cost))
}

/// Documented transition model, shared with the bundle verifier.
pub fn transition_cost(
    prev: &WitnessStep,
    next: &WitnessStep,
    profile: &HandProfile,
    slot_us: u64,
) -> Result<(f64, bool)> {
    let detail = transition_detail(prev, next, slot_us, profile)?;
    Ok((detail.required_ms, detail.feasible))
}

#[derive(Debug, Clone)]
struct State {
    step: WitnessStep,
    cost: f64,
    /// Index into the previous layer, or `NO_PREDECESSOR` for the first chord.
    prev: usize,
}

const NO_PREDECESSOR: usize = usize::MAX;

/// Viterbi path for one hand. Public so the edge certificate can reuse the same
/// DP without duplicating the model.
pub fn hand_path(
    score: &Score,
    hand: Hand,
    profile: &HandProfile,
    slot_us: u64,
) -> Result<(Vec<WitnessStep>, f64)> {
    witness_hand(score, hand, profile, slot_us)
}

/// Slot length in microseconds for a score. Public for the verifier.
pub fn slot_us(score: &Score) -> Result<u64> {
    slot_us_inner(score)
}

/// One edge of the carrier graph: every hand transition of the two-cell score.
pub fn edge_witness(
    from: CellKey,
    to: CellKey,
    score: &Score,
    profile: &HandProfile,
    slot_us: u64,
) -> Result<EdgeWitness> {
    let mut transitions = Vec::new();
    for hand in [Hand::Right, Hand::Left] {
        let (steps, _) = hand_path(score, hand, profile, slot_us)?;
        for pair in steps.windows(2) {
            let detail = transition_detail(&pair[0], &pair[1], slot_us, profile)?;
            transitions.push(EdgeTransition {
                hand,
                from_slot: pair[0].slot,
                to_slot: pair[1].slot,
                from_pitches: pair[0].pitches.clone(),
                to_pitches: pair[1].pitches.clone(),
                from_fingers: pair[0].fingers.clone(),
                to_fingers: pair[1].fingers.clone(),
                required_ms: detail.required_ms,
                available_ms: detail.available_ms,
            });
        }
    }
    Ok(EdgeWitness {
        from,
        to,
        transitions,
    })
}

/// Viterbi over chord assignments: every feasible predecessor is considered, so
/// a locally cheap assignment that dead-ends cannot hide a valid global path.
fn witness_hand(
    score: &Score,
    hand: Hand,
    profile: &HandProfile,
    slot_us: u64,
) -> Result<(Vec<WitnessStep>, f64)> {
    let chords = groups(score, hand);
    if chords.is_empty() {
        return Ok((Vec::new(), 0.0));
    }
    let mut layers: Vec<Vec<State>> = Vec::with_capacity(chords.len());
    for (index, chord) in chords.iter().enumerate() {
        let mut layer: Vec<State> = Vec::new();
        for a in assignments(&chord.pitches, hand, profile, 32)? {
            let fingers: Vec<u8> = chord
                .pitches
                .iter()
                .map(|p| a.finger_on(*p).expect("assignment covers pitches").get())
                .collect();
            let mut step = WitnessStep {
                hand,
                slot: chord.slot,
                duration_slots: chord.duration_slots,
                pitches: chord.pitches.clone(),
                fingers,
                assignment_cost: a.cost,
                estimated_ms_from_previous: 0.0,
            };
            if index == 0 {
                step.estimated_ms_from_previous = profile.prepare_ms;
                layer.push(State {
                    step,
                    cost: a.cost + profile.prepare_ms / 1000.0,
                    prev: NO_PREDECESSOR,
                });
                continue;
            }
            let mut best: Option<(f64, usize, f64)> = None;
            for (prev_index, prev) in layers[index - 1].iter().enumerate() {
                // An overlapping or unreachable transition is infeasible for
                // this pair; another predecessor may still work.
                let Ok((ms, ok)) = transition_ms(&prev.step, &step, slot_us, profile) else {
                    continue;
                };
                if !ok {
                    continue;
                }
                let total = prev.cost + a.cost + ms / 1000.0;
                if best.map(|(c, _, _)| total < c).unwrap_or(true) {
                    best = Some((total, prev_index, ms));
                }
            }
            let Some((cost, prev, ms)) = best else {
                continue;
            };
            step.estimated_ms_from_previous = ms;
            layer.push(State { step, cost, prev });
        }
        if layer.is_empty() {
            return Err(Error::Validation(format!(
                "infeasible {hand:?} chord {index} at slot {} under {}",
                chord.slot, profile.id
            )));
        }
        layers.push(layer);
    }
    let last = layers.last().expect("at least one layer");
    let (mut index, total) = last
        .iter()
        .enumerate()
        .min_by(|a, b| {
            a.1.cost
                .partial_cmp(&b.1.cost)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, s)| (i, s.cost))
        .expect("non-empty layer");
    let mut steps: Vec<WitnessStep> = Vec::with_capacity(layers.len());
    let mut layer_index = layers.len() - 1;
    loop {
        let state = &layers[layer_index][index];
        steps.push(state.step.clone());
        if state.prev == NO_PREDECESSOR {
            break;
        }
        index = state.prev;
        layer_index -= 1;
    }
    steps.reverse();
    Ok((steps, total))
}

fn certificate(
    score: &Score,
    profile: &HandProfile,
    steps: Vec<WitnessStep>,
    total_cost: f64,
) -> FingeringCertificate {
    let mut warnings =
        vec!["MIDI does not observe the actual finger; this is a proposed witness".to_string()];
    if steps.iter().any(|s| {
        s.pitches
            .iter()
            .any(|p| profile.geometry.key(*p).map(|k| k.black).unwrap_or(false))
    }) {
        warnings.push("black-key geometry used; verify comfort during calibration".into());
    }
    FingeringCertificate {
        profile_id: score.profile_id.0.clone(),
        hand_profile: profile.id.clone(),
        model_version: profile.version.clone(),
        profile: profile.clone(),
        certified_bpm: score.bpm,
        steps,
        edges: Vec::new(),
        total_cost,
        unknown_finger_observation: true,
        warnings,
    }
}

/// DP variant returning K-best alternatives per chord. The certificate path is
/// still a tree backpointer; this helper exposes alternative costs for UI.
pub fn k_best_costs(
    score: &Score,
    profile: &HandProfile,
    hand: Hand,
    k: usize,
) -> Result<Vec<f64>> {
    let groups = groups(score, hand);
    let su = slot_us_inner(score)?;
    let mut states: Vec<(WitnessStep, f64)> = Vec::new();
    for g in groups {
        let assigns = assignments(&g.pitches, hand, profile, 16)?;
        let mut next: Vec<(WitnessStep, f64)> = Vec::new();
        for a in assigns {
            let fingers: Vec<u8> = g
                .pitches
                .iter()
                .map(|p| a.finger_on(*p).expect("assignment").get())
                .collect();
            let step = WitnessStep {
                hand,
                slot: g.slot,
                duration_slots: g.duration_slots,
                pitches: g.pitches.clone(),
                fingers,
                assignment_cost: a.cost,
                estimated_ms_from_previous: 0.0,
            };
            if states.is_empty() {
                next.push((step, a.cost));
            } else {
                for (prev, pcost) in &states {
                    if let Ok((ms, ok)) = transition_ms(prev, &step, su, profile) {
                        if ok {
                            next.push((step.clone(), pcost + a.cost + ms / 1000.0));
                        }
                    }
                }
            }
        }
        next.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        next.truncate(k.max(1));
        states = next;
    }
    Ok(states.into_iter().map(|(_, c)| c).collect())
}

/// Convenience: the score note's declared finger, if any, for UI comparison.
pub fn declared_fingers(score: &Score) -> Vec<(u32, u8, Option<u8>)> {
    score
        .notes
        .iter()
        .map(|n: &ScoreNote| (n.slot, n.pitch, n.finger.map(|f| f.get())))
        .collect()
}

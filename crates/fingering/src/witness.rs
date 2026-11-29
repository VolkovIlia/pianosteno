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
    pub estimated_ms_from_previous: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FingeringCertificate {
    pub profile_id: String,
    pub hand_profile: String,
    pub model_version: String,
    pub steps: Vec<WitnessStep>,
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

fn slot_us(score: &Score) -> Result<u64> {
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

fn transition_ms(
    prev: &WitnessStep,
    next: &WitnessStep,
    slot_us: u64,
    profile: &HandProfile,
) -> Result<(f64, bool)> {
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
    Ok((required, required <= available_ms))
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
    let su = slot_us(score)?;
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

fn witness_hand(
    score: &Score,
    hand: Hand,
    profile: &HandProfile,
    slot_us: u64,
) -> Result<(Vec<WitnessStep>, f64)> {
    let mut steps = Vec::new();
    let mut prev_step: Option<WitnessStep> = None;
    let mut total_cost = 0.0;
    for g in groups(score, hand) {
        let (step, cost) =
            best_step(&g, hand, profile, prev_step.as_ref(), slot_us)?.ok_or_else(|| {
                Error::Validation(format!(
                    "infeasible transition for {hand:?} at slot {} under {}",
                    g.slot, profile.id
                ))
            })?;
        total_cost += cost;
        prev_step = Some(step.clone());
        steps.push(step);
    }
    Ok((steps, total_cost))
}

/// Cheapest feasible assignment for one chord, given the previous step.
fn best_step(
    g: &TimedChord,
    hand: Hand,
    profile: &HandProfile,
    prev_step: Option<&WitnessStep>,
    slot_us: u64,
) -> Result<Option<(WitnessStep, f64)>> {
    let mut best: Option<(WitnessStep, f64)> = None;
    for a in assignments(&g.pitches, hand, profile, 8)? {
        let fingers: Vec<u8> = g
            .pitches
            .iter()
            .map(|p| a.finger_on(*p).expect("assignment covers pitches").get())
            .collect();
        let mut step = WitnessStep {
            hand,
            slot: g.slot,
            duration_slots: g.duration_slots,
            pitches: g.pitches.clone(),
            fingers,
            estimated_ms_from_previous: 0.0,
        };
        let (ms, ok) = match prev_step {
            Some(prev) => transition_ms(prev, &step, slot_us, profile)?,
            None => (profile.prepare_ms, true),
        };
        if !ok {
            continue;
        }
        step.estimated_ms_from_previous = ms;
        let total = a.cost + ms / 1000.0;
        if best.as_ref().map(|(_, c)| total < *c).unwrap_or(true) {
            best = Some((step, total));
        }
    }
    Ok(best)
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
        steps,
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
    let su = slot_us(score)?;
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

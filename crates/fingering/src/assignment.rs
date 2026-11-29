//! Feasible injective finger assignments for one simultaneous chord.

use crate::geometry::{HandProfile, KeyPosition};
use pianosteno_model::{Error, Finger, Hand, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assignment {
    pub hand: Hand,
    /// Ascending pitch -> finger.
    pub fingers: BTreeMap<u8, Finger>,
    pub cost: f64,
}

impl Assignment {
    pub fn finger_on(&self, pitch: u8) -> Option<Finger> {
        self.fingers.get(&pitch).copied()
    }
}

/// Generate feasible injective assignments for one simultaneous set.
/// Monotone order: RH fingers increase with pitch; LH fingers decrease.
pub fn assignments(
    pitches: &[u8],
    hand: Hand,
    profile: &HandProfile,
    limit: usize,
) -> Result<Vec<Assignment>> {
    let Some((sorted, positions)) = prepare(pitches, profile)? else {
        return Ok(Vec::new());
    };
    // Choose ordered k-tuples of distinct fingers.
    let permutations =
        enumerate_permutations(sorted.len(), limit.saturating_mul(16).clamp(64, 512));
    let mut out = Vec::new();
    for perm in permutations {
        if !monotone(hand, &perm) {
            continue;
        }
        if let Some(assignment) = build_assignment(&sorted, &positions, &perm, hand, profile)? {
            out.push(assignment);
        }
    }
    finalize(out, limit, &sorted, hand, profile)
}

/// Validate and canonicalize the chord, returning its key positions.
/// `None` means the chord is empty and needs no assignment.
fn prepare(pitches: &[u8], profile: &HandProfile) -> Result<Option<(Vec<u8>, Vec<KeyPosition>)>> {
    if pitches.is_empty() {
        return Ok(None);
    }
    if pitches.len() > 5 {
        return Err(Error::Validation(format!(
            "{} notes on one hand exceeds five fingers",
            pitches.len()
        )));
    }
    let mut sorted = pitches.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.len() != pitches.len() {
        return Err(Error::Validation(
            "duplicate pitch in one hand chord".into(),
        ));
    }
    let positions: Vec<KeyPosition> = sorted
        .iter()
        .map(|p| profile.geometry.key(*p))
        .collect::<Result<_>>()?;
    let span = positions.last().unwrap().x_mm - positions[0].x_mm;
    if span > profile.max_span_mm {
        return Err(Error::Validation(format!(
            "chord span {span:.1}mm exceeds hand profile {} ({:.1}mm)",
            profile.id, profile.max_span_mm
        )));
    }
    Ok(Some((sorted, positions)))
}

/// All ordered k-tuples of distinct fingers, capped at `limit`.
fn enumerate_permutations(k: usize, limit: usize) -> Vec<Vec<u8>> {
    fn rec(
        k: usize,
        used: &mut [bool; 6],
        current: &mut Vec<u8>,
        out: &mut Vec<Vec<u8>>,
        limit: usize,
    ) {
        if out.len() >= limit {
            return;
        }
        if current.len() == k {
            out.push(current.clone());
            return;
        }
        for f in 1..=5u8 {
            if used[f as usize] {
                continue;
            }
            used[f as usize] = true;
            current.push(f);
            rec(k, used, current, out, limit);
            current.pop();
            used[f as usize] = false;
        }
    }
    let mut out = Vec::new();
    rec(
        k,
        &mut [false; 6],
        &mut Vec::with_capacity(k),
        &mut out,
        limit,
    );
    out
}

fn monotone(hand: Hand, perm: &[u8]) -> bool {
    match hand {
        Hand::Right => perm.windows(2).all(|w| w[0] < w[1]),
        Hand::Left => perm.windows(2).all(|w| w[0] > w[1]),
    }
}

/// One concrete assignment, or `None` if the hand model rejects it.
fn build_assignment(
    sorted: &[u8],
    positions: &[KeyPosition],
    perm: &[u8],
    hand: Hand,
    profile: &HandProfile,
) -> Result<Option<Assignment>> {
    let mut fingers = BTreeMap::new();
    let mut cost = 0.0;
    for (i, p) in sorted.iter().enumerate() {
        let f = Finger::new(perm[i])?;
        let black = positions[i].black;
        if black && f.get() == 1 && !profile.thumb_black_allowed {
            return Ok(None);
        }
        fingers.insert(*p, f);
        if black {
            cost += 0.5;
        }
    }
    let Some(interval) = interval_cost(&fingers, sorted, positions, profile) else {
        return Ok(None);
    };
    Ok(Some(Assignment {
        hand,
        fingers,
        cost: cost + interval,
    }))
}

/// Sum of squared normalized distance from each pair's comfortable midpoint.
/// `None` if any pair is outside its reach interval.
fn interval_cost(
    fingers: &BTreeMap<u8, Finger>,
    sorted: &[u8],
    positions: &[KeyPosition],
    profile: &HandProfile,
) -> Option<f64> {
    let mut cost = 0.0;
    for i in 0..sorted.len() {
        for j in (i + 1)..sorted.len() {
            let a = fingers[&sorted[i]];
            let b = fingers[&sorted[j]];
            let dist = positions[j].x_mm - positions[i].x_mm;
            let r = profile.reach(a, b);
            if dist < r.min_mm || dist > r.max_mm {
                return None;
            }
            let mid = (r.min_mm + r.max_mm) / 2.0;
            let half = (r.max_mm - r.min_mm).max(1.0) / 2.0;
            cost += ((dist - mid).abs() / half).powi(2);
        }
    }
    Some(cost)
}

fn finalize(
    mut out: Vec<Assignment>,
    limit: usize,
    sorted: &[u8],
    hand: Hand,
    profile: &HandProfile,
) -> Result<Vec<Assignment>> {
    out.sort_by(|a, b| {
        a.cost
            .partial_cmp(&b.cost)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out.truncate(limit);
    if out.is_empty() {
        return Err(Error::Validation(format!(
            "no feasible {} assignment for pitches {sorted:?} under {}",
            match hand {
                Hand::Left => "LH",
                Hand::Right => "RH",
            },
            profile.id
        )));
    }
    Ok(out)
}

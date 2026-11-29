//! Conservative piano geometry and fingering witness.
//!
//! MIDI cannot observe fingers. A witness is a *proposed* certified assignment
//! under a declared hand model; it is never evidence that the performer used it.
//! Hard reach/occupancy/timing failures reject the path; comfort is a cost.

use pianosteno_model::{Error, Finger, Hand, Result, Score, ScoreNote};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Physical piano key layout. Defaults match a standard full-size piano; the
/// model is calibratable and does not derive reach from MIDI semitones alone.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KeyGeometry {
    pub white_width_mm: f64,
    pub black_width_mm: f64,
    pub black_y_offset_mm: f64,
}

impl Default for KeyGeometry {
    fn default() -> Self {
        KeyGeometry {
            white_width_mm: 23.5,
            black_width_mm: 13.7,
            black_y_offset_mm: 25.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KeyPosition {
    pub pitch: u8,
    pub x_mm: f64,
    pub black: bool,
}

const WHITE_BEFORE: [u8; 12] = [0, 1, 1, 2, 2, 3, 4, 4, 5, 5, 6, 6];
const BLACK: [bool; 12] = [
    false, true, false, true, false, false, true, false, true, false, true, false,
];

impl KeyGeometry {
    pub fn key(&self, pitch: u8) -> Result<KeyPosition> {
        if pitch > 127 {
            return Err(Error::InvalidPitch(pitch));
        }
        let pc = (pitch % 12) as usize;
        let octave = (pitch / 12) as f64;
        let white_index = octave * 7.0 + WHITE_BEFORE[pc] as f64;
        let black = BLACK[pc];
        let x = if black {
            white_index * self.white_width_mm
        } else {
            white_index * self.white_width_mm + self.white_width_mm / 2.0
        };
        Ok(KeyPosition {
            pitch,
            x_mm: x,
            black,
        })
    }

    pub fn span_mm(&self, low: u8, high: u8) -> Result<f64> {
        Ok(self.key(high)?.x_mm - self.key(low)?.x_mm)
    }
}

/// Stable finger pair index 1..=5. The diagonal is unused.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Reach {
    pub min_mm: f64,
    pub max_mm: f64,
}

/// Calibrated hand model. Defaults are deliberately moderate; a user/teacher
/// can shrink them. There is no "force maximum stretch" mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HandProfile {
    pub id: String,
    pub geometry: KeyGeometry,
    pub max_span_mm: f64,
    /// [finger_from][finger_to], symmetric. Index 0 unused.
    pub reach_mm: [[Reach; 6]; 6],
    pub travel_speed_mm_per_ms: f64,
    pub prepare_ms: f64,
    pub reposition_ms: f64,
    pub repeated_note_gap_ms: f64,
    /// Fraction of a notated duration after which the key is assumed released
    /// for the next attack. Conservative articulation, not acoustic truth.
    pub articulation_release_fraction: f64,
    pub thumb_black_allowed: bool,
    pub version: String,
}

impl HandProfile {
    pub fn adult_medium() -> Self {
        let r = |min, max| Reach {
            min_mm: min,
            max_mm: max,
        };
        let mut reach = [[r(0.0, 0.0); 6]; 6];
        let pairs = [
            (1, 2, 12.0, 55.0),
            (1, 3, 18.0, 78.0),
            (1, 4, 20.0, 100.0),
            (1, 5, 22.0, 125.0),
            (2, 3, 10.0, 55.0),
            (2, 4, 12.0, 85.0),
            (2, 5, 15.0, 105.0),
            (3, 4, 8.0, 45.0),
            (3, 5, 10.0, 60.0),
            (4, 5, 8.0, 50.0),
        ];
        for (a, b, lo, hi) in pairs {
            reach[a][b] = r(lo, hi);
            reach[b][a] = r(lo, hi);
        }
        HandProfile {
            id: "adult-medium-v1".into(),
            geometry: KeyGeometry::default(),
            max_span_mm: 165.0,
            reach_mm: reach,
            travel_speed_mm_per_ms: 1.0,
            prepare_ms: 20.0,
            reposition_ms: 90.0,
            repeated_note_gap_ms: 40.0,
            articulation_release_fraction: 0.85,
            thumb_black_allowed: false,
            version: "1".into(),
        }
    }

    pub fn adult_small() -> Self {
        let mut p = Self::adult_medium();
        p.id = "adult-small-v1".into();
        p.max_span_mm = 145.0;
        for i in 1..=5 {
            for j in 1..=5 {
                p.reach_mm[i][j].max_mm *= 0.9;
            }
        }
        p
    }

    pub fn child_safe() -> Self {
        let mut p = Self::adult_medium();
        p.id = "child-safe-v1".into();
        p.max_span_mm = 115.0;
        for i in 1..=5 {
            for j in 1..=5 {
                p.reach_mm[i][j].max_mm *= 0.75;
            }
        }
        p.travel_speed_mm_per_ms = 0.75;
        p
    }

    pub fn reach(&self, a: Finger, b: Finger) -> Reach {
        let (i, j) = (a.get() as usize, b.get() as usize);
        let r = self.reach_mm[i.max(j)][i.min(j)];
        if i == j {
            Reach {
                min_mm: 0.0,
                max_mm: 0.0,
            }
        } else {
            r
        }
    }
}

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
    if pitches.is_empty() {
        return Ok(Vec::new());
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
    if positions.last().unwrap().x_mm - positions[0].x_mm > profile.max_span_mm {
        return Err(Error::Validation(format!(
            "chord span {:.1}mm exceeds hand profile {} ({:.1}mm)",
            positions.last().unwrap().x_mm - positions[0].x_mm,
            profile.id,
            profile.max_span_mm
        )));
    }
    let mut out = Vec::new();
    let fingers: Vec<u8> = (1..=5).collect();
    // Choose ordered k-tuples of distinct fingers.
    let mut current = Vec::with_capacity(sorted.len());
    fn rec(
        k: usize,
        fingers: &[u8],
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
        for f in fingers {
            if used[*f as usize] {
                continue;
            }
            used[*f as usize] = true;
            current.push(*f);
            rec(k, fingers, used, current, out, limit);
            current.pop();
            used[*f as usize] = false;
        }
    }
    let mut permutations = Vec::new();
    rec(
        sorted.len(),
        &fingers,
        &mut [false; 6],
        &mut current,
        &mut permutations,
        limit.saturating_mul(16).clamp(64, 512),
    );
    for perm in permutations {
        // Map ordered pitches to this finger order. The permutation is the
        // finger assigned to each ascending pitch.
        let monotone = match hand {
            Hand::Right => perm.windows(2).all(|w| w[0] < w[1]),
            Hand::Left => perm.windows(2).all(|w| w[0] > w[1]),
        };
        if !monotone {
            continue;
        }
        let mut fingers_map = BTreeMap::new();
        let mut cost = 0.0;
        let mut feasible = true;
        for (i, p) in sorted.iter().enumerate() {
            let f = Finger::new(perm[i])?;
            let pos = profile.geometry.key(*p)?;
            if pos.black && f.get() == 1 && !profile.thumb_black_allowed {
                feasible = false;
                break;
            }
            fingers_map.insert(*p, f);
            cost += if pos.black { 0.5 } else { 0.0 };
        }
        if !feasible {
            continue;
        }
        for i in 0..sorted.len() {
            for j in (i + 1)..sorted.len() {
                let a = fingers_map[&sorted[i]];
                let b = fingers_map[&sorted[j]];
                let dist = positions[j].x_mm - positions[i].x_mm;
                let r = profile.reach(a, b);
                if dist < r.min_mm || dist > r.max_mm {
                    feasible = false;
                    break;
                }
                // Cost: closeness to the middle of the comfortable interval.
                let mid = (r.min_mm + r.max_mm) / 2.0;
                let half = (r.max_mm - r.min_mm).max(1.0) / 2.0;
                cost += ((dist - mid).abs() / half).powi(2);
            }
            if !feasible {
                break;
            }
        }
        if feasible {
            out.push(Assignment {
                hand,
                fingers: fingers_map,
                cost,
            });
        }
    }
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
    _prev_release_slot: u32,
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
        // If both chords fit inside one calibrated hand span, the hand stays
        // put and different fingers prepare. Otherwise a hand reposition is
        // charged. This is deliberately a model, not an anatomical claim.
        let mut all: Vec<u8> = prev.pitches.clone();
        all.extend(next.pitches.iter().copied());
        let low = *all.iter().min().unwrap();
        let high = *all.iter().max().unwrap();
        let span = profile.geometry.span_mm(low, high)?;
        if span > profile.max_span_mm {
            movement = movement.max(profile.reposition_ms);
        }
    }
    required += movement;
    Ok((required, required <= available_ms))
}

/// Build a certified fingering path for a score. Returns an error if any
/// simultaneous chord or transition is infeasible in the declared model.
pub fn witness(score: &Score, profile: &HandProfile) -> Result<FingeringCertificate> {
    score.validate_basic()?;
    let su = slot_us(score)?;
    let mut steps: Vec<WitnessStep> = Vec::new();
    let mut total_cost = 0.0;
    for hand in [Hand::Right, Hand::Left] {
        let groups = groups(score, hand);
        let mut prev_step: Option<WitnessStep> = None;
        let mut prev_release = 0u32;
        for g in groups {
            let assigns = assignments(&g.pitches, hand, profile, 8)?;
            let mut best: Option<(WitnessStep, f64)> = None;
            for a in assigns {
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
                let (ms, ok) = if let Some(prev) = &prev_step {
                    let (ms, ok) = transition_ms(prev, &step, prev_release, su, profile)?;
                    (ms, ok)
                } else {
                    (profile.prepare_ms, true)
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
            let (step, cost) = best.ok_or_else(|| {
                Error::Validation(format!(
                    "infeasible transition for {:?} at slot {} under {}",
                    hand, g.slot, profile.id
                ))
            })?;
            total_cost += cost;
            prev_release = step.slot + step.duration_slots;
            prev_step = Some(step.clone());
            steps.push(step);
        }
    }
    steps.sort_by_key(|s| (s.slot, s.hand as u8));
    let mut warnings =
        vec!["MIDI does not observe the actual finger; this is a proposed witness".to_string()];
    if steps.iter().any(|s| {
        s.pitches
            .iter()
            .any(|p| profile.geometry.key(*p).map(|k| k.black).unwrap_or(false))
    }) {
        warnings.push("black-key geometry used; verify comfort during calibration".into());
    }
    Ok(FingeringCertificate {
        profile_id: score.profile_id.0.clone(),
        hand_profile: profile.id.clone(),
        model_version: profile.version.clone(),
        steps,
        total_cost,
        unknown_finger_observation: true,
        warnings,
    })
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
                    let rel = prev.slot + prev.duration_slots;
                    if let Ok((ms, ok)) = transition_ms(prev, &step, rel, su, profile) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use pianosteno_model::{Key, Meter, NoteRole, ProfileId, Voice};

    fn score_with(notes: Vec<ScoreNote>) -> Score {
        Score {
            schema_version: 1,
            profile_id: ProfileId::new("test"),
            key: Key::C,
            meter: Meter {
                beats: 2,
                beat_type: 4,
            },
            bpm: 72,
            slots_per_cell: 4,
            notes,
        }
    }

    fn note(p: u8, slot: u32, dur: u32, hand: Hand) -> ScoreNote {
        ScoreNote::new(
            p,
            slot,
            dur,
            hand,
            if hand == Hand::Right {
                Voice::Upper
            } else {
                Voice::Bass
            },
            NoteRole::ChordTone,
        )
        .unwrap()
    }

    #[test]
    fn geometry_is_ordered_and_black_keys_are_centered() {
        let g = KeyGeometry::default();
        assert!(g.key(60).unwrap().x_mm < g.key(62).unwrap().x_mm);
        assert!(!g.key(60).unwrap().black);
        assert!(g.key(61).unwrap().black);
        let boundary = (g.key(60).unwrap().x_mm + g.key(62).unwrap().x_mm) / 2.0;
        assert!((g.key(61).unwrap().x_mm - boundary).abs() < 1e-9);
    }

    #[test]
    fn six_notes_on_one_hand_rejected() {
        let p = HandProfile::adult_medium();
        let e = assignments(&[60, 61, 62, 63, 64, 65], Hand::Right, &p, 8);
        assert!(e.is_err());
    }

    #[test]
    fn impossible_span_rejected() {
        let p = HandProfile::adult_small();
        let e = assignments(&[48, 72], Hand::Right, &p, 8);
        assert!(e.is_err());
    }

    #[test]
    fn monotone_fingers_for_each_hand() {
        let p = HandProfile::adult_medium();
        let r = assignments(&[60, 64, 67], Hand::Right, &p, 8).unwrap();
        for a in r {
            let fs: Vec<u8> = a.fingers.values().map(|f| f.get()).collect();
            assert!(fs.windows(2).all(|w| w[0] < w[1]));
        }
        let l = assignments(&[48, 52, 55], Hand::Left, &p, 8).unwrap();
        for a in l {
            let fs: Vec<u8> = a.fingers.values().map(|f| f.get()).collect();
            assert!(fs.windows(2).all(|w| w[0] > w[1]));
        }
    }

    #[test]
    fn thumb_on_black_key_rejected_by_default() {
        let p = HandProfile::adult_medium();
        let a = assignments(&[61], Hand::Right, &p, 8).unwrap();
        assert!(a.iter().all(|x| x.finger_on(61).unwrap().get() != 1));
        let mut p2 = p;
        p2.thumb_black_allowed = true;
        let a = assignments(&[61], Hand::Right, &p2, 8).unwrap();
        assert!(a.iter().any(|x| x.finger_on(61).unwrap().get() == 1));
    }

    #[test]
    fn witness_path_for_reference_scale() {
        let s = score_with(vec![
            note(60, 0, 1, Hand::Right),
            note(62, 1, 1, Hand::Right),
            note(64, 2, 1, Hand::Right),
            note(65, 3, 1, Hand::Right),
        ]);
        let cert = witness(&s, &HandProfile::adult_medium()).unwrap();
        assert_eq!(cert.steps.len(), 4);
        assert!(cert.unknown_finger_observation);
    }

    #[test]
    fn too_fast_transition_is_infeasible() {
        let mut s = score_with(vec![
            note(60, 0, 1, Hand::Right),
            note(67, 1, 1, Hand::Right),
        ]);
        s.bpm = 400; // one slot = 75ms; hand repositioning needs 120ms
        let e = witness(&s, &HandProfile::adult_medium());
        assert!(e.is_err());
    }

    #[test]
    fn all_reference_chords_have_witnesses() {
        let mut notes = Vec::new();
        for (slot, pitches) in [
            (0u32, vec![48, 60, 64, 67]),
            (2, vec![53, 60, 65, 69]),
            (4, vec![55, 59, 62, 67]),
            (6, vec![48, 60, 64, 67]),
        ] {
            for (i, p) in pitches.into_iter().enumerate() {
                let hand = if i == 0 { Hand::Left } else { Hand::Right };
                notes.push(note(p, slot, 2, hand));
            }
        }
        let s = score_with(notes);
        let hp = HandProfile::adult_medium();
        let cert = witness(&s, &hp).unwrap_or_else(|e| panic!("witness: {e}"));
        assert!(cert.steps.len() >= 8);
    }
}

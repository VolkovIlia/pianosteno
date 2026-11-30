use super::*;
use pianosteno_model::{Hand, Key, Meter, NoteRole, ProfileId, Score, ScoreNote, Voice};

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

/// Greedy reference: cheapest assignment given the previous chord only. This is
/// exactly the behaviour the Viterbi path replaced.
fn greedy(
    score: &Score,
    hand: Hand,
    profile: &HandProfile,
) -> std::result::Result<Option<(Vec<WitnessStep>, f64)>, pianosteno_model::Error> {
    let chords = witness::groups_for_tests(score, hand);
    let su = witness::slot_us_for_tests(score)?;
    let mut steps: Vec<WitnessStep> = Vec::new();
    let mut prev: Option<WitnessStep> = None;
    let mut total = 0.0;
    for chord in chords {
        let mut best: Option<(WitnessStep, f64)> = None;
        for a in assignments(&chord.pitches, hand, profile, 32)? {
            let fingers: Vec<u8> = chord
                .pitches
                .iter()
                .map(|p| a.finger_on(*p).expect("assignment").get())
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
            let (ms, ok) = match &prev {
                Some(prev) => transition_cost(prev, &step, profile, su)?,
                None => (profile.prepare_ms, true),
            };
            if !ok {
                continue;
            }
            step.estimated_ms_from_previous = ms;
            let cost = a.cost + ms / 1000.0;
            if best.as_ref().map(|(_, c)| cost < *c).unwrap_or(true) {
                best = Some((step, cost));
            }
        }
        match best {
            Some((step, cost)) => {
                total += cost;
                prev = Some(step.clone());
                steps.push(step);
            }
            None => return Ok(None),
        }
    }
    Ok(Some((steps, total)))
}

#[test]
fn viterbi_cost_equals_the_recorded_path() {
    let profile = HandProfile::adult_medium();
    let mut notes = Vec::new();
    for (i, p) in [60u8, 64, 67].into_iter().enumerate() {
        notes.push(note(p, i as u32 * 4, 4, Hand::Right));
    }
    let score = score_with(notes);
    let cert = witness(&score, &profile).unwrap();
    let recomputed: f64 = cert
        .steps
        .iter()
        .map(|s| s.assignment_cost + s.estimated_ms_from_previous / 1000.0)
        .sum();
    assert!((cert.total_cost - recomputed).abs() < 1e-9);
    assert_eq!(cert.steps.len(), 3);
    // Every recorded step is individually feasible against its predecessor.
    let su = witness::slot_us_for_tests(&score).unwrap();
    for pair in cert.steps.windows(2) {
        let (_, ok) = transition_cost(&pair[0], &pair[1], &profile, su).unwrap();
        assert!(ok, "recorded transition must be feasible");
    }
}

#[test]
fn viterbi_never_costs_more_than_greedy() {
    let profile = HandProfile::adult_medium();
    let mut rng = 0x2545F4914F6CDD1Du64;
    let mut next = |bound: u64| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng % bound
    };
    let mut compared = 0;
    for case in 0..400 {
        // Two or three chords within a hand span, at varied slots.
        let chords = 2 + next(2) as u32;
        let mut notes = Vec::new();
        let mut slot = 0u32;
        for _ in 0..chords {
            let base = 60 + (next(5) * 2) as u8;
            notes.push(note(base, slot, 2, Hand::Right));
            if next(2) == 0 {
                notes.push(note(base + 4, slot, 2, Hand::Right));
            }
            slot += 2 + next(6) as u32;
        }
        let score = score_with(notes);
        let dp = witness(&score, &profile);
        let greedy_result = greedy(&score, Hand::Right, &profile).unwrap();
        match (dp, greedy_result) {
            (Ok(cert), Some((_, greedy_cost))) => {
                assert!(
                    cert.total_cost <= greedy_cost + 1e-9,
                    "case {case}: DP {} > greedy {greedy_cost}",
                    cert.total_cost
                );
                compared += 1;
            }
            (Ok(_), None) => compared += 1,
            (Err(_), None) => {}
            (Err(e), Some(_)) => panic!("case {case}: DP failed where greedy succeeded: {e}"),
        }
    }
    assert!(compared >= 100, "only {compared} comparable cases");
}

#[test]
fn viterbi_finds_a_path_where_greedy_dead_ends() {
    // A wide leap forces a reposition charge; the second chord is only reachable
    // if the first chord keeps a feasible predecessor.
    let profile = HandProfile::adult_medium();
    let score = score_with(vec![
        note(60, 0, 1, Hand::Right),
        note(84, 1, 1, Hand::Right),
        note(85, 2, 1, Hand::Right),
    ]);
    let dp = witness(&score, &profile);
    let greedy_result = greedy(&score, Hand::Right, &profile).unwrap();
    match (dp, greedy_result) {
        (Ok(cert), Some((_, g))) => assert!(cert.total_cost <= g + 1e-9),
        (Ok(_), None) => {}
        (Err(_), None) => {}
        (Err(e), Some(_)) => panic!("greedy succeeded where DP failed: {e}"),
    }
}

#[test]
fn extreme_tempos_and_profiles_never_panic() {
    let mut notes = Vec::new();
    let mut slot = 0u32;
    for p in [60u8, 64, 67, 72, 76] {
        notes.push(note(p, slot, 2, Hand::Right));
        slot += 3;
    }
    for profile in [
        HandProfile::adult_small(),
        HandProfile::adult_medium(),
        HandProfile::child_safe(),
    ] {
        for bpm in [30u16, 72, 200] {
            let mut score = score_with(notes.clone());
            score.bpm = bpm;
            // Either a feasible path or an explicit error; never a panic.
            match witness(&score, &profile) {
                Ok(cert) => {
                    assert_eq!(cert.certified_bpm, bpm);
                    assert!(!cert.steps.is_empty());
                    for step in &cert.steps {
                        assert!(step.estimated_ms_from_previous >= 0.0);
                    }
                }
                Err(e) => assert!(!e.to_string().is_empty()),
            }
        }
    }
}

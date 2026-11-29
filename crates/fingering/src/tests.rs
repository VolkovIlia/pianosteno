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

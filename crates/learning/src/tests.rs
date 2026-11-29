use super::*;

#[test]
fn midi_cannot_claim_fingering() {
    let mut s = LearningState::new("R3");
    assert!(s
        .observe(
            Skill::ScaleFingering,
            0.9,
            EvidenceSource::MidiObserved,
            0,
            None
        )
        .is_err());
    assert!(s
        .observe(Skill::ScaleFingering, 0.9, EvidenceSource::Teacher, 0, None)
        .is_ok());
}

#[test]
fn simulator_cannot_update_technique() {
    let mut s = LearningState::new("R3");
    assert!(s
        .observe(
            Skill::PitchAccuracy,
            0.9,
            EvidenceSource::Simulator,
            0,
            None
        )
        .is_err());
}

#[test]
fn success_lengthens_interval_and_raises_mastery() {
    let mut s = LearningState::new("R3");
    let before = s.get(Skill::Rhythm).mastery();
    let i0 = s.get(Skill::Rhythm).interval_us;
    s.observe(
        Skill::Rhythm,
        0.9,
        EvidenceSource::MidiObserved,
        10,
        Some(72),
    )
    .unwrap();
    assert!(s.get(Skill::Rhythm).mastery() > before);
    assert!(s.get(Skill::Rhythm).interval_us > i0);
    assert_eq!(s.get(Skill::Rhythm).max_comfortable_bpm, Some(72));
}

#[test]
fn failure_resets_interval() {
    let mut s = LearningState::new("R3");
    for i in 0..3 {
        s.observe(Skill::Rhythm, 0.95, EvidenceSource::MidiObserved, i, None)
            .unwrap();
    }
    s.observe(Skill::Rhythm, 0.2, EvidenceSource::MidiObserved, 10, None)
        .unwrap();
    assert_eq!(s.get(Skill::Rhythm).interval_us, 86_400_000_000);
}

#[test]
fn scheduler_is_deterministic() {
    let mut s = LearningState::new("R3");
    s.observe(Skill::Rhythm, 0.9, EvidenceSource::MidiObserved, 0, None)
        .unwrap();
    let a = s.select_practice(10 * 86_400_000_000, 3);
    let b = s.select_practice(10 * 86_400_000_000, 3);
    assert_eq!(a, b);
    assert!(!a.is_empty());
}

#[test]
fn credible_interval_narrows() {
    let mut s = LearningState::new("R3");
    let (a0, b0) = s.get(Skill::Rhythm).credible_interval_95();
    for i in 0..20 {
        s.observe(Skill::Rhythm, 0.9, EvidenceSource::MidiObserved, i, None)
            .unwrap();
    }
    let (a1, b1) = s.get(Skill::Rhythm).credible_interval_95();
    assert!(b1 - a1 < b0 - a0);
}

#[test]
fn json_roundtrip() {
    let mut s = LearningState::new("R3");
    s.observe(
        Skill::Rhythm,
        0.9,
        EvidenceSource::MidiObserved,
        42,
        Some(80),
    )
    .unwrap();
    let j = s.to_json().unwrap();
    assert_eq!(LearningState::from_json(&j).unwrap(), s);
}

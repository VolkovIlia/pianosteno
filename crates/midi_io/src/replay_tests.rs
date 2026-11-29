use super::*;
#[test]
fn fixture_is_deterministic_and_well_formed() {
    let cells: Vec<_> = (0..4)
        .map(|_| AuthorizedCell {
            right: vec![60, 64, 67, 64, 60, 64],
            left_attacks: vec![0, 1],
            bass: 48,
        })
        .collect();
    let cfg = ReplayBuildConfig {
        jitter_us: 30_000,
        seed: 7,
        ..Default::default()
    };
    let a = fixture_from_cells(&cells, 6, &cfg).unwrap();
    let b = fixture_from_cells(&cells, 6, &cfg).unwrap();
    assert_eq!(a.events, b.events);
    assert!(a.events.len() > 8);
    assert!(a.events.iter().all(|e| e.t_us.0 >= a.header.origin_us));
}

#[test]
fn jsonl_roundtrip_preserves_events() {
    let cells: Vec<_> = (0..4)
        .map(|_| AuthorizedCell {
            right: vec![60, 64, 67, 64],
            left_attacks: vec![0],
            bass: 48,
        })
        .collect();
    let f = fixture_from_cells(&cells, 4, &ReplayBuildConfig::default()).unwrap();
    let s = f.to_jsonl().unwrap();
    let g = ReplayFixture::from_reader(std::io::Cursor::new(s)).unwrap();
    assert_eq!(f.events.len(), g.events.len());
    assert_eq!(f.end_us, g.end_us);
}

#[test]
fn malformed_replay_is_rejected() {
    let bad = r#"{"kind":"midi","t_us":0,"seq":0,"source_id":"x","bytes":[144,60,64]}"#;
    assert!(ReplayFixture::from_reader(std::io::Cursor::new(bad)).is_err());
    let no_end = r#"{"kind":"header","schema_version":1,"session":"s","profile_id":"p","codebook_sha256":"","lexicon_sha256":"","source":"replay","synthetic":true,"start_state":0,"bpm_milli":72000,"origin_us":0,"clock":"fixed"}"#;
    assert!(ReplayFixture::from_reader(std::io::Cursor::new(no_end)).is_err());
}

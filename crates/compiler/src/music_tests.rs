use super::*;

fn piece() -> MusicPiece {
    MusicPiece {
        schema_version: 1,
        piece_id: "p1".into(),
        composer: "Test".into(),
        title: "T".into(),
        source: "OpenScore Lieder Corpus".into(),
        license: "CC0-1.0".into(),
        source_url: "u".into(),
        divisions: 480,
        parts: BTreeMap::from([("P1".into(), "Piano".into())]),
        notes: vec![
            MusicNote {
                part: "P1".into(),
                staff: 1,
                voice: "1".into(),
                onset: 0,
                duration: 480,
                pitch: 60,
                chord: false,
            },
            MusicNote {
                part: "P1".into(),
                staff: 1,
                voice: "1".into(),
                onset: 480,
                duration: 480,
                pitch: 62,
                chord: false,
            },
            MusicNote {
                part: "P1".into(),
                staff: 1,
                voice: "1".into(),
                onset: 480,
                duration: 480,
                pitch: 65,
                chord: true,
            },
        ],
    }
}

#[test]
fn validates_notes_and_stats() {
    let p = piece();
    validate_piece(&p).unwrap();
    let m = MusicManifest {
        schema_version: 1,
        source: "OpenScore Lieder Corpus".into(),
        repo: "r".into(),
        revision: "rev".into(),
        license: "CC0-1.0".into(),
        retrieved_at: "d".into(),
        transformation: "t".into(),
        pieces: vec![],
    };
    let s = stats(&m, &[p]);
    assert_eq!(s.notes, 3);
    assert_eq!(s.chord_notes, 1);
    assert_eq!(s.stepwise_motion, 1);
    assert_eq!(s.min_pitch, 60);
    assert_eq!(s.max_pitch, 65);
}

#[test]
fn rejects_wrong_license_or_empty() {
    let mut p = piece();
    p.license = "CC-BY".into();
    assert!(validate_piece(&p).is_err());
    let mut p = piece();
    p.notes.clear();
    assert!(validate_piece(&p).is_err());
}

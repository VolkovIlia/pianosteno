use super::*;
use pianosteno_model::{Hand, Meter, NoteRole, ScoreNote, Voice};

fn tiny_score() -> Score {
    Score {
        schema_version: 1,
        profile_id: pianosteno_model::ProfileId::new("test"),
        key: pianosteno_model::Key::C,
        meter: Meter::new(2, 4).unwrap(),
        bpm: 72,
        slots_per_cell: 4,
        notes: vec![
            ScoreNote::new(48, 0, 4, Hand::Left, Voice::Bass, NoteRole::Bass).unwrap(),
            ScoreNote::new(60, 0, 1, Hand::Right, Voice::Upper, NoteRole::ChordTone).unwrap(),
            ScoreNote::new(64, 1, 1, Hand::Right, Voice::Upper, NoteRole::ChordTone).unwrap(),
            ScoreNote::new(67, 2, 1, Hand::Right, Voice::Upper, NoteRole::ChordTone).unwrap(),
            ScoreNote::new(64, 3, 1, Hand::Right, Voice::Upper, NoteRole::ChordTone).unwrap(),
        ],
    }
}

#[test]
fn score_roundtrip_via_smf() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("x.mid");
    write_score_smf(&tiny_score(), &p).unwrap();
    let data = read_smf(&p).unwrap();
    assert_eq!(data.ppq, 480);
    assert_eq!(data.events.len(), 10);
    let notes: Vec<_> = data
        .events
        .iter()
        .filter(|e| matches!(e.message, OurMessage::NoteOn { .. }))
        .collect();
    assert_eq!(notes.len(), 5);
    let first = notes.iter().min_by_key(|e| e.t_us).unwrap();
    assert_eq!(first.t_us, Micros(0));
}

#[test]
fn note_on_zero_from_file_is_normalized() {
    // Minimal SMF: one track, note-on vel 0, end.
    let bytes: &[u8] = &[
        b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 0, 96, b'M', b'T', b'r', b'k', 0, 0, 0, 12,
        0x00, 0x90, 60, 0, 0x60, 0xFF, 0x2F, 0x00, 0, 0, 0, 0,
    ];
    // Track length is corrected below by constructing with midly instead.
    let _ = bytes;
    let mut smf = Smf {
        header: Header::new(Format::SingleTrack, Timing::Metrical(u15::new(96))),
        tracks: Vec::new(),
    };
    let track = vec![
        TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Midi {
                channel: u4::new(0),
                message: MidiMessage::NoteOn {
                    key: u7::new(60),
                    vel: u7::new(0),
                },
            },
        },
        TrackEvent {
            delta: u28::new(96),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        },
    ];
    smf.tracks.push(track);
    let mut out = Vec::new();
    smf.write(&mut out).unwrap();
    let data = read_smf_bytes(&out).unwrap();
    assert!(matches!(data.events[0].message, OurMessage::NoteOff { .. }));
}

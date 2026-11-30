//! Replay schema-2 round trips through the production decode path.
//!
//! Each case builds a timeline, serializes it as JSONL, then compares the
//! decoded document with an independent in-process run of the same timeline.

use pianosteno_carrier::CarrierKind;
use pianosteno_editor::Document;
use pianosteno_engine::{events_for_cells, Engine, EngineConfig, EngineEffect, EngineState};
use pianosteno_midi_io::replay::{
    encode_message_bytes, Performance, ReplayCommand, ReplayCommandLine, ReplayEndLine,
    ReplayFixture, ReplayHeader, ReplayLine, ReplayMidiLine, TimelineStep, REPLAY_SCHEMA_VERSION,
};
use pianosteno_midi_io::TransportEvent;
use pianosteno_model::{Micros, Sequence, SourceCaps, SourceIdRef, TimingMode};
use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};
use std::path::{Path, PathBuf};

const BPM: u16 = 72;
const KIND: CarrierKind = CarrierKind::R3;
const TEXT: &str = "я не знаю. И ещё.";

fn lexicon() -> Lexicon {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/frequency_sample.tsv"
    ))
    .unwrap();
    Lexicon::reference_from_rows(&parse_frequency_tsv(&text)).unwrap()
}

fn lexicon_file(dir: &Path) -> PathBuf {
    let path = dir.join("lexicon.json");
    std::fs::write(&path, serde_json::to_vec(&lexicon()).unwrap()).unwrap();
    path
}

fn header(timing: TimingMode) -> ReplayHeader {
    ReplayHeader {
        schema_version: REPLAY_SCHEMA_VERSION,
        session: "roundtrip".into(),
        profile_id: KIND.profile_id().into(),
        codebook_sha256: pianosteno_carrier::Carrier::new(KIND)
            .content_hash()
            .unwrap()
            .to_hex(),
        lexicon_sha256: lexicon().content_hash().unwrap().to_hex(),
        source: "source-0".into(),
        source_kind: pianosteno_midi_io::SourceKind::Replay,
        synthetic: true,
        caps: Some(SourceCaps::replay()),
        start_state: 0,
        bpm_milli: BPM as u32 * 1000,
        origin_us: 0,
        clock: "fixed".into(),
        timing,
        decode_mode: pianosteno_stenocode::DecodeMode::V1,
        performance: Performance::Actual,
        generation: 0,
    }
}

struct Session {
    header: ReplayHeader,
    steps: Vec<(u64, TimelineStep)>,
    seq: u64,
}

impl Session {
    fn new(timing: TimingMode) -> Self {
        Self {
            header: header(timing),
            steps: Vec::new(),
            seq: 0,
        }
    }

    fn events(&mut self, evs: &[TransportEvent], shift: i64) {
        for ev in evs {
            let mut ev = *ev;
            ev.t_us = Micros((ev.t_us.0 as i64 + shift).max(0) as u64);
            ev.seq = Sequence(self.seq);
            ev.source = SourceIdRef(0);
            self.seq += 1;
            self.steps.push((ev.t_us.0, TimelineStep::Midi(ev)));
        }
    }

    fn command(&mut self, t_us: u64, command: ReplayCommand) {
        self.steps.push((t_us, TimelineStep::Command(command)));
    }

    fn lines(&self) -> Vec<ReplayLine> {
        let mut lines = vec![ReplayLine::Header(self.header.clone())];
        let mut cmd_seq = 0u64;
        for (t, step) in &self.steps {
            match step {
                TimelineStep::Midi(ev) => lines.push(ReplayLine::Midi(ReplayMidiLine {
                    t_us: *t,
                    seq: ev.seq.0,
                    source_id: "source-0".into(),
                    bytes: encode_message_bytes(&ev.message).unwrap(),
                })),
                TimelineStep::Command(command) => {
                    lines.push(ReplayLine::Command(ReplayCommandLine {
                        t_us: *t,
                        seq: cmd_seq,
                        command: command.clone(),
                    }));
                    cmd_seq += 1;
                }
            }
        }
        let end = self.steps.last().map(|(t, _)| *t).unwrap_or(0) + 1_000_000;
        lines.push(ReplayLine::End(ReplayEndLine { t_us: end, seq: 0 }));
        lines
    }

    fn write(&self, path: &Path) {
        let mut text = String::new();
        for line in self.lines() {
            text.push_str(&serde_json::to_string(&line).unwrap());
            text.push('\n');
        }
        std::fs::write(path, text).unwrap();
    }

    fn absorb(fx: Vec<EngineEffect>, doc: &mut Document, all: &mut Vec<EngineEffect>) {
        for e in &fx {
            if let EngineEffect::Text { action, .. } = e {
                doc.apply(action.clone()).unwrap();
            }
        }
        all.extend(fx);
    }

    fn direct(&self) -> (String, String, bool) {
        let lex = lexicon();
        let mut config = EngineConfig::strict(KIND, BPM);
        config.timing = self.header.timing;
        config.decode_mode = self.header.decode_mode;
        config.source_filter = Some(0);
        let mut engine = Engine::new(config.clone(), lex.clone()).unwrap();
        engine.start(Micros(self.header.origin_us), self.header.caps.unwrap());
        let mut doc = Document::new();
        let mut fx: Vec<EngineEffect> = Vec::new();
        for (t, step) in &self.steps {
            Self::absorb(engine.tick(Micros(*t)), &mut doc, &mut fx);
            match step {
                TimelineStep::Midi(ev) => {
                    Self::absorb(engine.step(*ev), &mut doc, &mut fx);
                }
                TimelineStep::Command(ReplayCommand::Retry) => {
                    Self::absorb(engine.retry(Micros(*t)), &mut doc, &mut fx);
                }
                TimelineStep::Command(ReplayCommand::Reset) => {
                    Self::absorb(engine.reset(Micros(*t)), &mut doc, &mut fx);
                }
                TimelineStep::Command(ReplayCommand::CancelPending) => {
                    Self::absorb(engine.cancel_pending(), &mut doc, &mut fx);
                }
                TimelineStep::Command(ReplayCommand::FinishSession) => {
                    Self::absorb(engine.finish_session(), &mut doc, &mut fx);
                }
                TimelineStep::Command(ReplayCommand::SetTempo { bpm }) => {
                    config.bpm = *bpm;
                    let caps = engine.snapshot().caps;
                    let mut rebuilt = Engine::new(config.clone(), lex.clone()).unwrap();
                    Self::absorb(rebuilt.start(Micros(*t), caps), &mut doc, &mut fx);
                    engine = rebuilt;
                }
                TimelineStep::Command(ReplayCommand::Editor { action }) => {
                    doc.apply(action.clone()).unwrap();
                }
                TimelineStep::Command(other) => {
                    panic!("unsupported in the direct driver: {other:?}")
                }
            }
        }
        Self::absorb(
            engine.tick(Micros(
                self.steps.last().map(|(t, _)| *t).unwrap_or(0) + 5_000_000,
            )),
            &mut doc,
            &mut fx,
        );
        let finished = engine.state() == EngineState::Finished;
        (
            doc.text().to_string(),
            doc.content_hash().to_hex(),
            finished,
        )
    }
}

fn cell_groups(text: &str) -> (Vec<Vec<TransportEvent>>, usize) {
    cell_groups_at(text, BPM)
}

fn cell_groups_at(text: &str, bpm: u16) -> (Vec<Vec<TransportEvent>>, usize) {
    let lex = lexicon();
    let codec = Codec::new(lex).unwrap();
    let digits = codec.encode(text).unwrap();
    let cells = pianosteno_carrier::Carrier::new(KIND)
        .cells_from_digits(&digits)
        .unwrap();
    let slots = KIND.slots_per_cell();
    let cell_us = (30_000_000u64 / bpm as u64) * slots as u64;
    let mut groups: Vec<Vec<TransportEvent>> = vec![Vec::new(); cells.len()];
    for ev in events_for_cells(&cells, slots, bpm, 0, 7) {
        let idx = (ev.t_us.0 / cell_us) as usize;
        groups[idx.min(cells.len() - 1)].push(ev);
    }
    (groups, cell_us as usize)
}

fn play(
    session: &mut Session,
    groups: &[Vec<TransportEvent>],
    from: usize,
    to: usize,
    at: u64,
    cell_us: usize,
) {
    let shift = at as i64 - (from * cell_us) as i64;
    for group in groups.iter().take(to).skip(from) {
        session.events(group, shift);
    }
}

fn bogus_cell(t: u64) -> [TransportEvent; 2] {
    let channel = pianosteno_model::Channel::new(0).unwrap();
    let key = pianosteno_model::Pitch::new(21).unwrap();
    [
        TransportEvent {
            t_us: Micros(t),
            seq: Sequence(0),
            source: SourceIdRef(0),
            message: pianosteno_model::MidiMessage::NoteOn {
                channel,
                key,
                velocity: pianosteno_model::Velocity::new(64).unwrap(),
            },
        },
        TransportEvent {
            t_us: Micros(t + 350_000),
            seq: Sequence(0),
            source: SourceIdRef(0),
            message: pianosteno_model::MidiMessage::NoteOff {
                channel,
                key,
                velocity: pianosteno_model::Velocity::new(0).unwrap(),
            },
        },
    ]
}

#[test]
fn v2_elastic_recovery_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let lex_path = lexicon_file(dir.path());
    let (groups, cell_us) = cell_groups(TEXT);
    let mut s = Session::new(TimingMode::Elastic);

    play(&mut s, &groups, 0, 2, 0, cell_us);
    s.events(&bogus_cell(2 * cell_us as u64), 0);
    let error_end = 2 * cell_us as u64 + cell_us as u64 + 50_000;
    s.command(error_end, ReplayCommand::Retry);
    // A tempo change restarts the musical session, so the replay that follows
    // is played on the new grid.
    s.command(error_end + 10, ReplayCommand::SetTempo { bpm: 84 });
    let (groups84, cell84) = cell_groups_at(TEXT, 84);
    let resume = error_end + 2_000_000;
    play(&mut s, &groups84, 0, groups84.len(), resume, cell84);
    let after = resume + groups84.len() as u64 * cell84 as u64 + cell84 as u64;
    s.command(
        after + 100_000,
        ReplayCommand::Editor {
            action: pianosteno_model::Action::UndoToken,
        },
    );

    let path = dir.path().join("session.replay.jsonl");
    s.write(&path);

    let (expected_text, expected_hash, expected_finished) = s.direct();
    let result = pianosteno_cli::decode::replay_result(&path, "R3", Some(&lex_path))
        .expect("replay decodes");
    assert_eq!(result.text, expected_text);
    assert_eq!(result.document_hash, expected_hash);
    assert_eq!(result.finished, expected_finished);
    assert!(expected_finished, "the session reached END");
    assert_eq!(result.performance, Performance::Actual);
    assert!(result.timeline_steps >= s.steps.len());
}

#[test]
fn v2_strict_session_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let lex_path = lexicon_file(dir.path());
    let (groups, cell_us) = cell_groups(TEXT);
    let mut s = Session::new(TimingMode::Strict);
    play(&mut s, &groups, 0, groups.len(), 0, cell_us);
    let path = dir.path().join("strict.replay.jsonl");
    s.write(&path);

    let (expected_text, expected_hash, _) = s.direct();
    let result = pianosteno_cli::decode::replay_result(&path, "R3", Some(&lex_path))
        .expect("replay decodes");
    assert_eq!(result.text, expected_text);
    assert_eq!(result.document_hash, expected_hash);
    assert_eq!(result.timing, TimingMode::Strict);
}

#[test]
fn incomplete_session_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let lex_path = lexicon_file(dir.path());
    let (groups, cell_us) = cell_groups("я не знаю.");
    let mut s = Session::new(TimingMode::Elastic);
    play(&mut s, &groups, 0, 2, 0, cell_us);
    let path = dir.path().join("partial.replay.jsonl");
    s.write(&path);

    let (expected_text, _, _) = s.direct();
    let result = pianosteno_cli::decode::replay_result(&path, "R3", Some(&lex_path))
        .expect("replay decodes");
    assert!(!result.finished);
    assert_eq!(result.text, expected_text);
    assert!(result.json["incomplete"].as_bool().unwrap());

    let err =
        pianosteno_cli::decode::decode(&path, "R3", Some(&lex_path), false, false).unwrap_err();
    assert!(err.contains("END"), "{err}");
    pianosteno_cli::decode::decode(&path, "R3", Some(&lex_path), false, true).unwrap();
}

#[test]
fn source_and_tempo_change_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let lex_path = lexicon_file(dir.path());
    let (groups, cell_us) = cell_groups(TEXT);
    let mut s = Session::new(TimingMode::Elastic);
    play(&mut s, &groups, 0, 2, 0, cell_us);
    s.command(2 * cell_us as u64 + 10, ReplayCommand::SetTempo { bpm: 90 });
    s.command(
        2 * cell_us as u64 + 20,
        ReplayCommand::SourceSwitch {
            source_id: "source-0".into(),
            caps: SourceCaps::replay(),
        },
    );
    let resume = 2 * cell_us as u64 + 1_000_000;
    // A real performer plays at the new tempo: the replay must too.
    let (groups90, cell90) = cell_groups_at(TEXT, 90);
    play(&mut s, &groups90, 0, groups90.len(), resume, cell90);
    let path = dir.path().join("switch.replay.jsonl");
    s.write(&path);

    let first = pianosteno_cli::decode::replay_result(&path, "R3", Some(&lex_path)).unwrap();
    let second = pianosteno_cli::decode::replay_result(&path, "R3", Some(&lex_path)).unwrap();
    assert_eq!(first.text, second.text);
    assert_eq!(first.document_hash, second.document_hash);
    assert!(first.finished);
}

#[test]
fn mismatched_identity_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let lex_path = lexicon_file(dir.path());
    let (groups, cell_us) = cell_groups("я");
    let mut s = Session::new(TimingMode::Strict);
    play(&mut s, &groups, 0, groups.len(), 0, cell_us);
    s.header.lexicon_sha256 = "0".repeat(64);
    let path = dir.path().join("bad-identity.replay.jsonl");
    s.write(&path);

    let err = pianosteno_cli::decode::replay_result(&path, "R3", Some(&lex_path)).unwrap_err();
    assert!(err.contains("lexicon_sha256"), "{err}");

    let mut s2 = Session::new(TimingMode::Strict);
    play(&mut s2, &groups, 0, groups.len(), 0, cell_us);
    s2.header.profile_id = "P2-reference".into();
    let path = dir.path().join("bad-profile.replay.jsonl");
    s2.write(&path);
    let err = pianosteno_cli::decode::replay_result(&path, "R3", Some(&lex_path)).unwrap_err();
    assert!(err.contains("profile"), "{err}");
}

#[test]
fn v1_fixture_still_parses() {
    let dir = tempfile::tempdir().unwrap();
    let (groups, cell_us) = cell_groups("я");
    let mut s = Session::new(TimingMode::Strict);
    play(&mut s, &groups, 0, groups.len(), 0, cell_us);

    let v1_header = serde_json::json!({
        "kind": "header",
        "schema_version": 1,
        "session": "legacy",
        "profile_id": KIND.profile_id(),
        "codebook_sha256": s.header.codebook_sha256,
        "lexicon_sha256": s.header.lexicon_sha256,
        "source": "source-0",
        "synthetic": true,
        "caps": SourceCaps::replay(),
        "start_state": 0,
        "bpm_milli": BPM as u32 * 1000,
        "origin_us": 0,
        "clock": "fixed",
    });
    let mut text = serde_json::to_string(&v1_header).unwrap();
    text.push('\n');
    for line in s.lines().into_iter().skip(1) {
        text.push_str(&serde_json::to_string(&line).unwrap());
        text.push('\n');
    }
    let path = dir.path().join("legacy.replay.jsonl");
    std::fs::write(&path, text).unwrap();

    let fixture = ReplayFixture::from_path(&path).unwrap();
    assert_eq!(fixture.header.schema_version, 1);
    assert_eq!(fixture.header.timing, TimingMode::Strict);
    assert_eq!(fixture.header.performance, Performance::Idealized);
    assert_eq!(fixture.header.generation, 0);
    assert_eq!(
        fixture.header.source_kind,
        pianosteno_midi_io::SourceKind::Replay
    );
    assert!(fixture.commands.is_empty());
}

#[test]
fn journal_serialization_is_deterministic() {
    let dir = tempfile::tempdir().unwrap();
    let (groups, cell_us) = cell_groups("я не знаю.");
    let mut s = Session::new(TimingMode::Elastic);
    play(&mut s, &groups, 0, groups.len(), 0, cell_us);
    s.command(500_000, ReplayCommand::Retry);

    let a = dir.path().join("a.replay.jsonl");
    let b = dir.path().join("b.replay.jsonl");
    s.write(&a);
    s.write(&b);
    let bytes_a = std::fs::read(&a).unwrap();
    let bytes_b = std::fs::read(&b).unwrap();
    assert_eq!(bytes_a, bytes_b, "export must be byte-identical");

    let fixture = ReplayFixture::from_path(&a).unwrap();
    assert_eq!(fixture.to_jsonl().unwrap().as_bytes(), bytes_a);
    assert_eq!(fixture.commands.len(), 1);
    assert_eq!(fixture.timeline.len(), s.steps.len());
}

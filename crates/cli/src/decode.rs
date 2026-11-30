//! Decode command: replay a versioned fixture through the deterministic engine.
//!
//! The header decides timing, decode mode and source; the timeline decides the
//! order. Semantic commands (retry, reset, tempo, editor actions) are applied at
//! their recorded instants, so a recovered session replays exactly.

use crate::encode::{kind, load_lexicon};
use pianosteno_carrier::CarrierKind;
use pianosteno_editor::Document;
use pianosteno_engine::{Engine, EngineConfig, EngineEffect, EngineState};
use pianosteno_midi_io::replay::{ReplayCommand, ReplayFixture, TimelineStep};
use pianosteno_model::Micros;
use pianosteno_stenocode::DecodeMode;
use serde_json::json;
use std::path::Path;

/// Everything a replay produced, without printing. Tests drive this directly.
#[derive(Debug)]
pub struct DecodeResult {
    pub text: String,
    pub finished: bool,
    pub document_hash: String,
    pub timeline_steps: usize,
    pub performance: pianosteno_midi_io::replay::Performance,
    pub timing: pianosteno_model::TimingMode,
    pub json: serde_json::Value,
}

pub fn decode(
    path: &Path,
    profile: &str,
    lexicon: Option<&Path>,
    json_out: bool,
    allow_incomplete: bool,
) -> Result<(), String> {
    let result = replay_result(path, profile, lexicon)?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&result.json).unwrap());
    } else {
        println!("{}", result.text);
    }
    if !result.finished && !allow_incomplete {
        return Err(
            "replay did not reach an explicit END; rerun with --allow-incomplete for partial text"
                .into(),
        );
    }
    Ok(())
}

/// Run a replay fixture and return the exact document plus its identity.
pub fn replay_result(
    path: &Path,
    profile: &str,
    lexicon: Option<&Path>,
) -> Result<DecodeResult, String> {
    let kind = kind(profile)?;
    let lex = load_lexicon(lexicon)?;
    let fixture = ReplayFixture::from_path(path).map_err(|e| e.to_string())?;

    // Identity checks before running: never decode with the wrong vocabulary.
    let codebook = librar_hash_codebook(kind);
    let lexicon_hash = lex
        .content_hash()
        .map(|h| h.to_hex())
        .map_err(|e| e.to_string())?;
    if lexicon.is_none()
        && !fixture.header.lexicon_sha256.is_empty()
        && fixture.header.lexicon_sha256 != lexicon_hash
    {
        return Err(format!(
            "replay requires --lexicon <bundle> (header lexicon {})",
            fixture.header.lexicon_sha256
        ));
    }
    fixture
        .verify_identities(kind.profile_id(), &codebook, &lexicon_hash)
        .map_err(|e| e.to_string())?;

    let (doc, engine, effects, finished, steps) = run_fixture(&fixture, kind, lex)?;
    let result = json!({
        "text": doc.text(),
        "finished": finished,
        "incomplete": !finished,
        "document_hash": doc.content_hash().to_hex(),
        "timeline_steps": steps,
        "performance": fixture.header.performance,
        "timing": fixture.header.timing,
        "state": engine.snapshot(),
        "effects": effects,
        "actions": doc.journal().len(),
    });
    Ok(DecodeResult {
        text: doc.text().to_string(),
        finished,
        document_hash: doc.content_hash().to_hex(),
        timeline_steps: steps,
        performance: fixture.header.performance,
        timing: fixture.header.timing,
        json: result,
    })
}

fn librar_hash_codebook(kind: CarrierKind) -> String {
    pianosteno_carrier::Carrier::new(kind)
        .content_hash()
        .map(|h| h.to_hex())
        .unwrap_or_default()
}

fn config_for(fixture: &ReplayFixture, kind: CarrierKind, bpm: u16) -> EngineConfig {
    let mut config = EngineConfig::strict(kind, bpm);
    config.timing = fixture.header.timing;
    config.decode_mode = match fixture.header.decode_mode {
        DecodeMode::Reference => DecodeMode::Reference,
        DecodeMode::V1 => DecodeMode::V1,
    };
    config.source_filter = Some(source_handle(fixture, &fixture.header.source));
    config
}

fn source_handle(fixture: &ReplayFixture, name: &str) -> u16 {
    fixture
        .source_names
        .iter()
        .find(|(_, v)| v.as_str() == name)
        .map(|(k, _)| *k)
        .unwrap_or(pianosteno_midi_io::SOURCE_REPLAY)
}

fn run_fixture(
    fixture: &ReplayFixture,
    kind: CarrierKind,
    lex: pianosteno_stenocode::Lexicon,
) -> Result<(Document, Engine, Vec<EngineEffect>, bool, usize), String> {
    let bpm = (fixture.header.bpm_milli / 1000).clamp(1, 400) as u16;
    let mut config = config_for(fixture, kind, bpm);
    let caps = fixture.caps();
    let mut engine = Engine::new(config.clone(), lex.clone()).map_err(|e| e.to_string())?;
    engine.start(Micros(fixture.header.origin_us), caps);
    let mut doc = Document::new();
    let mut effects = Vec::new();
    let mut kind = kind;
    let mut steps = 0usize;

    for (t, step) in &fixture.timeline {
        // Effects are applied as they are produced: an editor action later in
        // the timeline must see the text committed before it.
        absorb(engine.tick(*t), &mut effects, &mut doc)?;
        steps += 1;
        match step {
            TimelineStep::Midi(ev) => absorb(engine.step(*ev), &mut effects, &mut doc)?,
            TimelineStep::Command(cmd) => match cmd {
                ReplayCommand::Retry => absorb(engine.retry(*t), &mut effects, &mut doc)?,
                ReplayCommand::Reset => absorb(engine.reset(*t), &mut effects, &mut doc)?,
                ReplayCommand::CancelPending => {
                    absorb(engine.cancel_pending(), &mut effects, &mut doc)?
                }
                ReplayCommand::FinishSession => {
                    absorb(engine.finish_session(), &mut effects, &mut doc)?
                }
                ReplayCommand::SetTempo { bpm } => {
                    config.bpm = (*bpm).clamp(1, 400);
                    kind = config.carrier;
                    let caps = engine.snapshot().caps;
                    let mut rebuilt =
                        Engine::new(config.clone(), lex.clone()).map_err(|e| e.to_string())?;
                    absorb(rebuilt.start(*t, caps), &mut effects, &mut doc)?;
                    engine = rebuilt;
                }
                ReplayCommand::SetProfile { carrier } => {
                    config.carrier = kind_of(carrier)?;
                    kind = config.carrier;
                    let caps = engine.snapshot().caps;
                    let mut rebuilt =
                        Engine::new(config.clone(), lex.clone()).map_err(|e| e.to_string())?;
                    absorb(rebuilt.start(*t, caps), &mut effects, &mut doc)?;
                    engine = rebuilt;
                }
                ReplayCommand::Editor { action } => {
                    doc.apply(action.clone()).map_err(|e| e.to_string())?;
                }
                ReplayCommand::SourceSwitch { source_id, caps } => {
                    let handle = source_handle(fixture, source_id);
                    config.source_filter = Some(handle);
                    engine.set_source_filter(Some(handle));
                    absorb(engine.start(*t, *caps), &mut effects, &mut doc)?;
                }
            },
        }
    }

    let cell_us = 30_000_000u64 / bpm as u64 * kind.slots_per_cell() as u64;
    absorb(
        engine.tick(Micros(
            fixture
                .end_us
                .0
                .saturating_add(cell_us + config.clock_window_us),
        )),
        &mut effects,
        &mut doc,
    )?;
    let finished = engine.state() == EngineState::Finished;
    Ok((doc, engine, effects, finished, steps))
}

fn kind_of(carrier: &str) -> Result<CarrierKind, String> {
    kind(carrier)
}

/// Record effects and apply their text immediately, in order.
fn absorb(
    fx: Vec<EngineEffect>,
    effects: &mut Vec<EngineEffect>,
    doc: &mut Document,
) -> Result<(), String> {
    for e in &fx {
        if let EngineEffect::Text { action, .. } = e {
            doc.apply(action.clone()).map_err(|x| x.to_string())?;
        }
    }
    effects.extend(fx);
    Ok(())
}

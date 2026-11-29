//! Decode command: replay fixture through the deterministic engine.

use crate::encode::{kind, load_lexicon};
use pianosteno_carrier::CarrierKind;
use pianosteno_editor::Document;
use pianosteno_engine::{Engine, EngineConfig, EngineEffect, EngineState};
use pianosteno_midi_io::replay::ReplayFixture;
use pianosteno_model::Micros;
use serde_json::json;
use std::path::Path;

pub fn decode(
    path: &Path,
    profile: &str,
    lexicon: Option<&Path>,
    json_out: bool,
) -> Result<(), String> {
    let kind = kind(profile)?;
    let lex = load_lexicon(lexicon)?;
    let fixture = ReplayFixture::from_path(path).map_err(|e| e.to_string())?;
    let bpm = (fixture.header.bpm_milli / 1000).clamp(1, 400) as u16;
    if fixture.header.profile_id != kind.profile_id() {
        return Err(format!(
            "replay profile {} does not match requested {}",
            fixture.header.profile_id,
            kind.profile_id()
        ));
    }
    let (doc, engine, effects, finished) = run_fixture(&fixture, kind, lex, bpm)?;
    let result = json!({
        "text": doc.text(),
        "finished": finished,
        "state": engine.snapshot(),
        "effects": effects,
        "actions": doc.journal().len(),
    });
    if json_out {
        println!("{}", serde_json::to_string_pretty(&result).unwrap());
    } else {
        println!("{}", doc.text());
    }
    if !finished {
        return Err("replay did not reach an explicit END; session remains incomplete".into());
    }
    Ok(())
}

fn run_fixture(
    fixture: &ReplayFixture,
    kind: CarrierKind,
    lex: pianosteno_stenocode::Lexicon,
    bpm: u16,
) -> Result<(Document, Engine, Vec<EngineEffect>, bool), String> {
    let config = EngineConfig {
        bpm,
        source_filter: Some(0),
        ..EngineConfig::strict(kind, bpm)
    };
    let mut engine = Engine::new(config.clone(), lex).map_err(|e| e.to_string())?;
    let mut doc = Document::new();
    let mut effects = Vec::new();
    effects.extend(engine.start(Micros(fixture.header.origin_us), fixture.caps()));
    for ev in &fixture.events {
        effects.extend(engine.step(*ev));
    }
    let cell_us = 30_000_000u64 / bpm as u64 * kind.slots_per_cell() as u64;
    effects.extend(
        engine.tick(Micros(
            fixture
                .end_us
                .0
                .saturating_add(cell_us + config.clock_window_us),
        )),
    );
    for e in &effects {
        if let EngineEffect::Text { action, .. } = e {
            doc.apply(action.clone()).map_err(|x| x.to_string())?;
        }
    }
    let finished = engine.state() == EngineState::Finished;
    Ok((doc, engine, effects, finished))
}

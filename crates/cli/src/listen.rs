//! Live virtual-ALSA → engine → text listener for VMPK/instrument smoke tests.
use crate::encode::{kind, load_lexicon};

use pianosteno_editor::Document;
use pianosteno_engine::{Engine, EngineConfig, EngineEffect};
use pianosteno_model::{Micros, SourceCaps};
use pianosteno_stenocode::{parse_frequency_tsv, DecodeMode, Lexicon};
use std::path::Path;
use std::time::{Duration, Instant};

pub fn listen(
    profile: &str,
    bpm: u16,
    seconds: u64,
    lexicon_path: Option<&Path>,
) -> Result<(), String> {
    let kind = kind(profile)?;
    let lexicon = match lexicon_path {
        Some(p) => load_lexicon(Some(p))?,
        None => {
            let text = std::fs::read_to_string("fixtures/frequency_sample.tsv")
                .map_err(|e| e.to_string())?;
            Lexicon::reference_from_rows(&parse_frequency_tsv(&text)).map_err(|e| e.to_string())?
        }
    };
    let mut config = EngineConfig::elastic(kind, bpm);
    config.source_filter = Some(0);
    config.decode_mode = DecodeMode::V1;
    let mut engine = Engine::new(config, lexicon).map_err(|e| e.to_string())?;
    let (tx, mut rx) = pianosteno_midi_io::bounded_queue(4096);
    let mut session =
        pianosteno_midi_io::alsa::open_input(None, tx, 0).map_err(|e| e.to_string())?;
    engine.start(Micros::ZERO, SourceCaps::virtual_port());
    let started = Instant::now();
    let mut doc = Document::new();
    let mut effects = Vec::new();
    while started.elapsed().as_secs() < seconds {
        for ev in rx.drain(256) {
            effects.extend(engine.step(ev));
        }
        effects.extend(engine.tick(Micros(started.elapsed().as_micros() as u64)));
        if engine.state() == pianosteno_engine::EngineState::Finished {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    session.stop();
    for e in &effects {
        if let EngineEffect::Text { action, .. } = e {
            doc.apply(action.clone()).map_err(|x| x.to_string())?;
        }
    }
    println!("{}", serde_json::to_string_pretty(&serde_json::json!({
        "text": doc.text(),
        "finished": engine.state() == pianosteno_engine::EngineState::Finished,
        "snapshot": engine.snapshot(),
        "events": effects.iter().filter(|e| matches!(e, EngineEffect::CellAccepted{..})).count(),
    })).unwrap());
    Ok(())
}

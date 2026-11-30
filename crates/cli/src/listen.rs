//! Live virtual-ALSA → engine → text listener for VMPK/instrument smoke tests.
use crate::encode::{kind, load_lexicon};

use pianosteno_editor::Document;
use pianosteno_engine::{Engine, EngineConfig, EngineEffect};
use pianosteno_midi_io::SOURCE_ALSA;
use pianosteno_model::{Clock, SourceCaps, SystemClock};
use pianosteno_stenocode::{parse_frequency_tsv, DecodeMode, Lexicon};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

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
    config.source_filter = Some(SOURCE_ALSA);
    config.decode_mode = DecodeMode::V1;
    let mut engine = Engine::new(config, lexicon).map_err(|e| e.to_string())?;
    // One clock for both the ALSA stamps and the engine deadlines.
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let (tx, mut rx) = pianosteno_midi_io::bounded_queue(4096);
    let mut session =
        pianosteno_midi_io::alsa::open_input(None, tx, clock.clone()).map_err(|e| e.to_string())?;
    let started_at = clock.now_us();
    let mut engine = {
        engine.start(started_at, SourceCaps::virtual_port());
        engine
    };
    let mut doc = Document::new();
    let mut effects = Vec::new();
    loop {
        for ev in rx.drain(256) {
            effects.extend(engine.step(ev));
        }
        effects.extend(engine.tick(clock.now_us()));
        if engine.state() == pianosteno_engine::EngineState::Finished {
            break;
        }
        if clock.now_us().0.saturating_sub(started_at.0) >= seconds * 1_000_000 {
            break;
        }
        if let Some(message) = rx.take_fault() {
            eprintln!("ALSA fault: {message}");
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

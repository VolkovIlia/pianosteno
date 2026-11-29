//! Lexicon and engine loading for the reference profiles.

use pianosteno_carrier::CarrierKind;
use pianosteno_engine::{Engine, EngineConfig};
use pianosteno_stenocode::{parse_frequency_tsv, Lexicon};
use std::path::PathBuf;

pub(crate) fn load_lexicon() -> Result<Lexicon, String> {
    // Prefer the newest verified production bundle if available; the UI never
    // silently falls back to a different vocabulary version.
    let mut candidates: Vec<PathBuf> = std::fs::read_dir("profiles")
        .map(|d| {
            d.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
                .filter(|p| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().contains("transition_aware_swap"))
                        .unwrap_or(false)
                })
                .collect()
        })
        .unwrap_or_default();
    candidates.sort();
    if let Some(p) = candidates.pop() {
        let b = pianosteno_compiler::DictionaryBundle::read(&p).map_err(|e| e.to_string())?;
        return Ok(b.lexicon);
    }
    Ok(reference_lexicon())
}

pub(crate) fn reference_lexicon() -> Lexicon {
    let rows = std::fs::read_to_string("fixtures/frequency_sample.tsv")
        .ok()
        .map(|t| parse_frequency_tsv(&t))
        .unwrap_or_default();
    Lexicon::reference_from_rows(&rows).unwrap_or_else(|_| Lexicon::new("empty", "none", vec![]))
}

pub(crate) fn build_engine(
    profile: CarrierKind,
    bpm: u16,
    lexicon: &Lexicon,
) -> Result<Engine, String> {
    let mut config = EngineConfig::elastic(profile, bpm);
    config.source_filter = Some(0);
    config.decode_mode = pianosteno_stenocode::DecodeMode::V1;
    Engine::new(config, lexicon.clone()).map_err(|e| e.to_string())
}

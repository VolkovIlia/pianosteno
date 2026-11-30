//! Desktop-side vocabulary helpers. Loading lives in `pianosteno-vocabulary`;
//! this module only shapes the session configuration and display labels.

use pianosteno_carrier::CarrierKind;
use pianosteno_engine::EngineConfig;
use pianosteno_vocabulary::Vocabulary;

pub use pianosteno_vocabulary::reference_lexicon;

pub fn vocabulary_label(v: &Vocabulary) -> String {
    format!(
        "bundle {} · lexicon {} · carrier {}",
        v.bundle.bundle_id,
        v.lexicon_hash.get(..12).unwrap_or(&v.lexicon_hash),
        v.carrier_hash.get(..12).unwrap_or(&v.carrier_hash)
    )
}

/// Session configuration for one input source. The source handle is explicit so
/// a switch can never leave two streams sharing one filter.
pub(crate) fn engine_config(profile: CarrierKind, bpm: u16, source: u16) -> EngineConfig {
    let mut config = EngineConfig::elastic(profile, bpm);
    config.source_filter = Some(source);
    config.decode_mode = pianosteno_stenocode::DecodeMode::V1;
    config
}

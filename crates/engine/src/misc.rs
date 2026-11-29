//! Harmonic phase descriptions and profile bridge limits for the UI.

use pianosteno_model::{HarmonicFunction, Phase};
use pianosteno_stenocode::close_padding;

/// Helpers used by the UI to describe the next allowed harmonic phase without
/// inventing text.
pub fn phase_label(phase: Phase) -> (&'static str, HarmonicFunction) {
    match phase.0 % 4 {
        0 => ("I", HarmonicFunction::Tonic),
        1 => ("IV", HarmonicFunction::Subdominant),
        2 => ("V", HarmonicFunction::Dominant),
        _ => ("I", HarmonicFunction::TonicClose),
    }
}

/// The maximum number of bridge cells after END in the reference profiles.
pub fn max_bridge_cells() -> usize {
    close_padding(0).max(3)
}

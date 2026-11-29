//! Reference musical carriers P2 and R3, generated algorithmically and
//! independently verified.
//!
//! P2 is the oracle's 2/4 arpeggio cell: four observed RH slots, a held bass,
//! eight data cells plus one neutral cadence. R3 is the 3/4 systematic
//! Hamming(7,4)-based cell with six slots. Both are *symbolic* profiles: the
//! certificate covers pitches, slots, chord membership, and voice-leading
//! predicates, not anatomy or aesthetics.
//!
//! The implementation is split by job: types holds the data model and
//! recognition surface, `materialize` builds cells, `verify` proves the
//! structural/musical certificate, and `audit` runs the mutation model.

mod audit;
mod fingers;
mod materialize;
mod types;
mod verify;

pub use audit::MutationAudit;
pub use types::{
    Carrier, CarrierKind, Cell, PhaseDef, LEFTEST_MIDI, P2_CHORD_PCS, P2_PHASES, R3_CHORD_PCS,
    R3_PHASES, RIGHTEST_MIDI,
};
pub use verify::{check_step, CarrierVerification};

#[cfg(test)]
mod tests;

//! Conservative piano geometry and fingering witness.
//!
//! MIDI cannot observe fingers. A witness is a *proposed* certified assignment
//! under a declared hand model; it is never evidence that the performer used it.
//! Hard reach/occupancy/timing failures reject the path; comfort is a cost.
//!
//! The implementation is split by job: geometry holds the key/hand model,
//! assignment enumerates feasible chord fingerings, and witness builds the
//! timed certificate path.

mod assignment;
mod geometry;
mod witness;

pub use assignment::{assignments, Assignment};
pub use geometry::{HandProfile, KeyGeometry, KeyPosition, Reach};
pub use witness::{
    declared_fingers, k_best_costs, witness, FingeringCertificate, Handed, TimedChord, WitnessStep,
};

#[cfg(test)]
mod tests;

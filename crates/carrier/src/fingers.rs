//! Declarative right-hand fingering per phase.
//!
//! Both carriers share the same pedagogical table: fingers depend only on the
//! phase's pitch vocabulary, not on the carrier kind.

/// Ascending `(pitch, finger)` suggestions for each of the four phases.
const RH_FINGERS: [&[(u8, u8)]; 4] = [
    &[(60, 1), (64, 3), (67, 5)],
    &[(65, 3), (69, 5)],
    &[(59, 1), (62, 2), (67, 5)],
    &[(60, 1), (64, 3), (67, 5)],
];

pub(crate) fn rh_finger(phase: u8, pitch: u8) -> Option<u8> {
    RH_FINGERS[(phase % 4) as usize]
        .iter()
        .find(|(p, _)| *p == pitch)
        .map(|(_, finger)| *finger)
}

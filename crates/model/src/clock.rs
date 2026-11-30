//! Deterministic virtual clock and clock arithmetic.
//! All conversions reject non-finite or non-positive tempo inputs before division (checked).

use crate::{Clock, Micros};
use std::sync::atomic::{AtomicU64, Ordering};

/// A manually advanced clock. Replay tests set this explicitly so no wall
/// clock is consulted anywhere in the pipeline.
///
/// The instant is atomic so a shared handle (`Arc<ManualClock>`) can still be
/// advanced from the test thread while the session runtime reads it.
#[derive(Debug, Default)]
pub struct ManualClock {
    now: AtomicU64,
}

impl Clone for ManualClock {
    fn clone(&self) -> Self {
        Self {
            now: AtomicU64::new(self.now.load(Ordering::SeqCst)),
        }
    }
}

impl ManualClock {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn at(now: Micros) -> Self {
        Self {
            now: AtomicU64::new(now.0),
        }
    }
    pub fn set(&self, now: Micros) {
        self.now.store(now.0, Ordering::SeqCst);
    }
    pub fn advance(&self, delta: Micros) {
        let next = Micros(self.now.load(Ordering::SeqCst)).saturating_add(delta);
        self.now.store(next.0, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_us(&self) -> Micros {
        Micros(self.now.load(Ordering::SeqCst))
    }
}

/// Convert beats to microseconds at a fixed tempo.
pub fn beats_to_us(beats: f64, bpm: f64) -> Option<Micros> {
    if !(bpm.is_finite() && bpm > 0.0 && beats.is_finite() && beats >= 0.0) {
        return None;
    }
    let us = beats * 60_000_000.0 / bpm;
    if !us.is_finite() || us < 0.0 || us > u64::MAX as f64 {
        None
    } else {
        Some(Micros(us.round() as u64))
    }
}

/// Convert microseconds to beats at a fixed tempo.
pub fn us_to_beats(us: Micros, bpm: f64) -> Option<f64> {
    if !(bpm.is_finite() && bpm > 0.0) {
        return None;
    }
    Some(us.0 as f64 * bpm / 60_000_000.0)
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod tests;

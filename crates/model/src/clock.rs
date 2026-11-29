//! Deterministic virtual clock and clock arithmetic.
//! All conversions reject non-finite or non-positive tempo inputs before division (checked).

use crate::{Clock, Micros};

/// A manually advanced clock. Replay tests set this explicitly so no wall
/// clock is consulted anywhere in the pipeline.
#[derive(Debug, Default, Clone)]
pub struct ManualClock {
    now: Micros,
}

impl ManualClock {
    pub fn new() -> Self {
        Self { now: Micros::ZERO }
    }
    pub fn at(now: Micros) -> Self {
        Self { now }
    }
    pub fn set(&mut self, now: Micros) {
        self.now = now;
    }
    pub fn advance(&mut self, delta: Micros) {
        self.now = self.now.saturating_add(delta);
    }
}

impl Clock for ManualClock {
    fn now_us(&self) -> Micros {
        self.now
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

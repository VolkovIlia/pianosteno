//! Deterministic virtual clock and clock arithmetic.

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
mod tests {
    use super::*;

    #[test]
    fn manual_clock_has_no_wall_time() {
        let mut c = ManualClock::new();
        assert_eq!(c.now_us(), Micros::ZERO);
        c.advance(Micros(250_000));
        assert_eq!(c.now_us().0, 250_000);
    }

    #[test]
    fn tempo_conversion_roundtrips() {
        let us = beats_to_us(1.0, 120.0).unwrap();
        assert_eq!(us.0, 500_000);
        assert!((us_to_beats(us, 120.0).unwrap() - 1.0).abs() < 1e-9);
        assert!(beats_to_us(1.0, 0.0).is_none());
    }
}

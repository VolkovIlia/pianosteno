//! Piano key geometry and the calibrated hand model.

use pianosteno_model::{Error, Finger, Result};
use serde::{Deserialize, Serialize};

/// Physical piano key layout. Defaults match a standard full-size piano; the
/// model is calibratable and does not derive reach from MIDI semitones alone.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KeyGeometry {
    pub white_width_mm: f64,
    pub black_width_mm: f64,
    pub black_y_offset_mm: f64,
}

impl Default for KeyGeometry {
    fn default() -> Self {
        KeyGeometry {
            white_width_mm: 23.5,
            black_width_mm: 13.7,
            black_y_offset_mm: 25.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KeyPosition {
    pub pitch: u8,
    pub x_mm: f64,
    pub black: bool,
}

const WHITE_BEFORE: [u8; 12] = [0, 1, 1, 2, 2, 3, 4, 4, 5, 5, 6, 6];
const BLACK: [bool; 12] = [
    false, true, false, true, false, false, true, false, true, false, true, false,
];

impl KeyGeometry {
    pub fn key(&self, pitch: u8) -> Result<KeyPosition> {
        if pitch > 127 {
            return Err(Error::InvalidPitch(pitch));
        }
        let pc = (pitch % 12) as usize;
        let octave = (pitch / 12) as f64;
        let white_index = octave * 7.0 + WHITE_BEFORE[pc] as f64;
        let black = BLACK[pc];
        let x = if black {
            white_index * self.white_width_mm
        } else {
            white_index * self.white_width_mm + self.white_width_mm / 2.0
        };
        Ok(KeyPosition {
            pitch,
            x_mm: x,
            black,
        })
    }

    pub fn span_mm(&self, low: u8, high: u8) -> Result<f64> {
        Ok(self.key(high)?.x_mm - self.key(low)?.x_mm)
    }
}

/// Stable finger pair index 1..=5. The diagonal is unused.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Reach {
    pub min_mm: f64,
    pub max_mm: f64,
}

/// Calibrated hand model. Defaults are deliberately moderate; a user/teacher
/// can shrink them. There is no "force maximum stretch" mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HandProfile {
    pub id: String,
    pub geometry: KeyGeometry,
    pub max_span_mm: f64,
    /// [finger_from][finger_to], symmetric. Index 0 unused.
    pub reach_mm: [[Reach; 6]; 6],
    pub travel_speed_mm_per_ms: f64,
    pub prepare_ms: f64,
    pub reposition_ms: f64,
    pub repeated_note_gap_ms: f64,
    /// Fraction of a notated duration after which the key is assumed released
    /// for the next attack. Conservative articulation, not acoustic truth.
    pub articulation_release_fraction: f64,
    pub thumb_black_allowed: bool,
    pub version: String,
}

impl HandProfile {
    pub fn adult_medium() -> Self {
        let r = |min, max| Reach {
            min_mm: min,
            max_mm: max,
        };
        let mut reach = [[r(0.0, 0.0); 6]; 6];
        for (a, b, lo, hi) in [
            (1, 2, 12.0, 55.0),
            (1, 3, 18.0, 78.0),
            (1, 4, 20.0, 100.0),
            (1, 5, 22.0, 125.0),
            (2, 3, 10.0, 55.0),
            (2, 4, 12.0, 85.0),
            (2, 5, 15.0, 105.0),
            (3, 4, 8.0, 45.0),
            (3, 5, 10.0, 60.0),
            (4, 5, 8.0, 50.0),
        ] {
            reach[a][b] = r(lo, hi);
            reach[b][a] = r(lo, hi);
        }
        HandProfile {
            id: "adult-medium-v1".into(),
            geometry: KeyGeometry::default(),
            max_span_mm: 165.0,
            reach_mm: reach,
            travel_speed_mm_per_ms: 1.0,
            prepare_ms: 20.0,
            reposition_ms: 90.0,
            repeated_note_gap_ms: 40.0,
            articulation_release_fraction: 0.85,
            thumb_black_allowed: false,
            version: "1".into(),
        }
    }

    pub fn adult_small() -> Self {
        let mut p = Self::adult_medium();
        p.id = "adult-small-v1".into();
        p.max_span_mm = 145.0;
        p.scale_reach(0.9);
        p
    }

    pub fn child_safe() -> Self {
        let mut p = Self::adult_medium();
        p.id = "child-safe-v1".into();
        p.max_span_mm = 115.0;
        p.scale_reach(0.75);
        p.travel_speed_mm_per_ms = 0.75;
        p
    }

    fn scale_reach(&mut self, factor: f64) {
        for row in self.reach_mm.iter_mut().skip(1) {
            for cell in row.iter_mut().skip(1) {
                cell.max_mm *= factor;
            }
        }
    }

    pub fn reach(&self, a: Finger, b: Finger) -> Reach {
        let (i, j) = (a.get() as usize, b.get() as usize);
        if i == j {
            return Reach {
                min_mm: 0.0,
                max_mm: 0.0,
            };
        }
        self.reach_mm[i.max(j)][i.min(j)]
    }
}

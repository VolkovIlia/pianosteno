//! Shared typed model for PianoSteno.
//!
//! Invariants enforced here:
//! * MIDI pitches are always in `0..=127`.
//! * MIDI channels are always in `0..=15`.
//! * Velocities are always in `0..=127`.
//! * Hex digits are always in `0..=15`.
//! * Hashes are canonical SHA-256 byte strings.
//!
//! Musical time is represented with integer microseconds at the transport
//! boundary and integer slots inside a profile. Floating point is never used as
//! a semantic clock.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::time::Instant;

pub mod action;
pub mod clock;
pub mod error;
pub mod gesture;
pub mod midi;
pub mod profile;
pub mod score;

pub use action::*;
pub use clock::*;
pub use error::*;
pub use gesture::*;
pub use midi::*;
pub use profile::*;
pub use score::*;

/// Monotonic transport timestamp in microseconds.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct Micros(pub u64);

impl Micros {
    pub const ZERO: Micros = Micros(0);
    pub fn saturating_add(self, other: Micros) -> Micros {
        Micros(self.0.saturating_add(other.0))
    }
    pub fn saturating_sub(self, other: Micros) -> Micros {
        Micros(self.0.saturating_sub(other.0))
    }
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

impl fmt::Display for Micros {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}us", self.0)
    }
}

/// Per-source monotonic sequence number used to break ties at equal time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Sequence(pub u64);

/// Stable source identity. Strings are captured from the selected MIDI port or
/// from a simulator, and are never used as a semantic input by the codec.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SourceId(pub String);

impl SourceId {
    pub fn new(s: impl Into<String>) -> Self {
        SourceId(s.into())
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Stable profile identity, e.g. `R3-C-major-v1`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProfileId(pub String);

impl ProfileId {
    pub fn new(s: impl Into<String>) -> Self {
        ProfileId(s.into())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Canonical content hash. Serialized as lowercase hex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ContentHash(pub [u8; 32]);

impl ContentHash {
    pub fn of(bytes: &[u8]) -> Self {
        let mut h = Sha256::new();
        h.update(bytes);
        let out = h.finalize();
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&out);
        ContentHash(arr)
    }
    pub fn parse_hex(s: &str) -> Result<Self, Error> {
        let raw = hex::decode(s).map_err(|e| Error::InvalidHash(e.to_string()))?;
        if raw.len() != 32 {
            return Err(Error::InvalidHash(format!(
                "expected 64 hex chars, got {}",
                s.len()
            )));
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&raw);
        Ok(ContentHash(arr))
    }
    pub fn to_hex(self) -> String {
        hex::encode(self.0)
    }
}

impl TryFrom<String> for ContentHash {
    type Error = Error;
    fn try_from(s: String) -> Result<Self, Error> {
        ContentHash::parse_hex(&s)
    }
}

impl From<ContentHash> for String {
    fn from(h: ContentHash) -> String {
        h.to_hex()
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Lexicon version string; exact matching is required by replay.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LexiconVersion(pub String);

impl LexiconVersion {
    pub fn new(s: impl Into<String>) -> Self {
        LexiconVersion(s.into())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A quantized metric slot inside a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Slot(pub u32);

/// Harmonic phase index 0..=3. Meaning is profile-defined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Phase(pub u8);

impl Phase {
    pub fn new(v: u8) -> Result<Self, Error> {
        if v < 4 {
            Ok(Phase(v))
        } else {
            Err(Error::InvalidPhase(v))
        }
    }
    pub fn index(self) -> usize {
        self.0 as usize
    }
    pub fn next(self) -> Phase {
        Phase((self.0 + 1) % 4)
    }
    pub fn distance_to_tonic(self) -> u8 {
        (4 - self.0) % 4
    }
}

/// A hex digit 0..=15 used as the canonical high-level code symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Digit(pub u8);

impl Digit {
    pub fn new(v: u8) -> Result<Self, Error> {
        if v < 16 {
            Ok(Digit(v))
        } else {
            Err(Error::InvalidDigit(v))
        }
    }
    pub fn from_hex(c: char) -> Option<Digit> {
        c.to_digit(16).and_then(|v| Digit::new(v as u8).ok())
    }
    pub fn to_hex(self) -> char {
        char::from_digit(self.0 as u32, 16)
            .unwrap()
            .to_ascii_uppercase()
    }
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Result type shared by all crates.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Stable digest of any serde-serializable value. Used for asset and golden
/// verification; JSON serialization must be canonical (BTreeMap / explicit
/// field order in callers).
pub fn json_hash<T: Serialize>(value: &T) -> Result<ContentHash> {
    let bytes = serde_json::to_vec(value).map_err(|e| Error::Serialization(e.to_string()))?;
    Ok(ContentHash::of(&bytes))
}

/// Hash a JSON value after rounding every floating-point number to six decimal
/// places. This keeps asset hashes stable across a serialization round-trip;
/// JSON float parsing may otherwise change the last ulp of measured costs.
pub fn canonical_json_hash<T: Serialize>(value: &T) -> Result<ContentHash> {
    let mut v = serde_json::to_value(value).map_err(|e| Error::Serialization(e.to_string()))?;
    canonicalize_numbers(&mut v);
    let bytes = serde_json::to_vec(&v).map_err(|e| Error::Serialization(e.to_string()))?;
    Ok(ContentHash::of(&bytes))
}

fn canonicalize_numbers(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Number(n) => {
            if n.is_f64() {
                if let Some(x) = n.as_f64() {
                    let rounded = (x * 1_000_000.0).round() / 1_000_000.0;
                    if let Some(nn) = serde_json::Number::from_f64(rounded) {
                        *n = nn;
                    }
                }
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(canonicalize_numbers),
        serde_json::Value::Object(o) => o.values_mut().for_each(canonicalize_numbers),
        _ => {}
    }
}

/// Wall-clock source. Core logic only sees this trait so tests can use a
/// deterministic virtual clock.
pub trait Clock {
    fn now_us(&self) -> Micros;
}

/// Monotonic clock suitable for production; the origin is process-local.
#[derive(Debug, Clone)]
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_us(&self) -> Micros {
        Micros(self.origin.elapsed().as_micros() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_is_range_checked() {
        assert!(Pitch::new(0).is_ok());
        assert!(Pitch::new(127).is_ok());
        assert!(Pitch::new(128).is_err());
    }

    #[test]
    fn content_hash_roundtrip() {
        let h = ContentHash::of(&b"pianosteno"[..]);
        let s = h.to_hex();
        assert_eq!(ContentHash::parse_hex(&s).unwrap(), h);
        assert_eq!(s.len(), 64);
    }

    #[test]
    fn digit_hex_roundtrip() {
        for d in 0..16 {
            let digit = Digit::new(d).unwrap();
            assert_eq!(Digit::from_hex(digit.to_hex()), Some(digit));
        }
        assert_eq!(Digit::from_hex('G'), None);
    }
}

//! Typed error surface. There is deliberately no catch-all success variant:
//! every failure names the layer that detected it.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("MIDI pitch out of range: {0}")]
    InvalidPitch(u8),
    #[error("MIDI channel out of range: {0}")]
    InvalidChannel(u8),
    #[error("MIDI velocity out of range: {0}")]
    InvalidVelocity(u8),
    #[error("hex digit out of range: {0}")]
    InvalidDigit(u8),
    #[error("harmonic phase out of range: {0}")]
    InvalidPhase(u8),
    #[error("invalid content hash: {0}")]
    InvalidHash(String),
    #[error("invalid Unicode scalar: U+{0:04X}")]
    InvalidScalar(u32),
    #[error("invalid UTF-8: {0}")]
    InvalidUtf8(String),
    #[error("MIDI transport: {0}")]
    Midi(String),
    #[error("MIDI parser: {0}")]
    MidiParse(String),
    #[error("codec: {0}")]
    Codec(String),
    #[error("carrier: {0}")]
    Carrier(String),
    #[error("clock: {0}")]
    Clock(String),
    #[error("session state: {0}")]
    State(String),
    #[error("profile: {0}")]
    Profile(String),
    #[error("lexicon: {0}")]
    Lexicon(String),
    #[error("validation: {0}")]
    Validation(String),
    #[error("replay: {0}")]
    Replay(String),
    #[error("storage: {0}")]
    Storage(String),
    #[error("optimizer: {0}")]
    Optimizer(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("serialization: {0}")]
    Serialization(String),
}

impl Error {
    /// Stable machine-readable code used by logs and protocol errors.
    pub fn code(&self) -> &'static str {
        match self {
            // Range and value failures.
            Error::InvalidPitch(_) => "E_PITCH",
            Error::InvalidChannel(_) => "E_CHANNEL",
            Error::InvalidVelocity(_) => "E_VELOCITY",
            Error::InvalidDigit(_) => "E_DIGIT",
            Error::InvalidPhase(_) => "E_PHASE",
            Error::InvalidHash(_) => "E_HASH",
            Error::InvalidScalar(_) => "E_SCALAR",
            Error::InvalidUtf8(_) => "E_UTF8",
            other => other.layer_code(),
        }
    }

    /// Codes for failures raised by a pipeline layer.
    fn layer_code(&self) -> &'static str {
        match self {
            Error::Midi(_) => "E_MIDI",
            Error::MidiParse(_) => "E_MIDI_PARSE",
            Error::Codec(_) => "E_CODEC",
            Error::Carrier(_) => "E_CARRIER",
            Error::Clock(_) => "E_CLOCK",
            Error::State(_) => "E_STATE",
            Error::Profile(_) => "E_PROFILE",
            Error::Lexicon(_) => "E_LEXICON",
            other => other.boundary_code(),
        }
    }

    /// Codes for failures raised at a storage or system boundary.
    fn boundary_code(&self) -> &'static str {
        match self {
            Error::Validation(_) => "E_VALIDATION",
            Error::Replay(_) => "E_REPLAY",
            Error::Storage(_) => "E_STORAGE",
            Error::Optimizer(_) => "E_OPTIMIZER",
            Error::Unsupported(_) => "E_UNSUPPORTED",
            Error::Io(_) => "E_IO",
            Error::Json(_) => "E_JSON",
            Error::Serialization(_) => "E_SERIALIZATION",
            _ => unreachable!("every Error variant has a code"),
        }
    }
}

//! MIDI 1.0 channel-message model and deterministic normalization.
//! Channel data lengths are checked before indexing; normalized messages are immutable values.
//!
//! The normalizer is the only place where `note-on velocity 0` becomes a
//! note-off. Downstream code therefore never has to special-case it.

use crate::{Error, Micros, Sequence};
use serde::{Deserialize, Serialize};
use std::fmt;

mod lifecycle;
pub use lifecycle::*;

/// MIDI note 0..=127.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Pitch(pub(crate) u8);

impl Pitch {
    pub fn new(v: u8) -> Result<Self, Error> {
        if v <= 127 {
            Ok(Pitch(v))
        } else {
            Err(Error::InvalidPitch(v))
        }
    }
    pub fn get(self) -> u8 {
        self.0
    }
    pub fn octave(self) -> i8 {
        (self.0 as i8 / 12) - 1
    }
    pub fn pitch_class(self) -> u8 {
        self.0 % 12
    }
    pub fn name(self) -> String {
        const NAMES: [&str; 12] = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ];
        format!("{}{}", NAMES[self.pitch_class() as usize], self.octave())
    }
    /// Physical semitone distance between two pitches (signed).
    pub fn semitone_delta(self, other: Pitch) -> i16 {
        other.0 as i16 - self.0 as i16
    }
}

impl TryFrom<u8> for Pitch {
    type Error = Error;
    fn try_from(v: u8) -> Result<Self, Error> {
        Pitch::new(v)
    }
}
impl From<Pitch> for u8 {
    fn from(p: Pitch) -> u8 {
        p.0
    }
}
impl fmt::Display for Pitch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

/// MIDI channel 0..=15.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Channel(pub(crate) u8);

impl Channel {
    pub fn new(v: u8) -> Result<Self, Error> {
        if v < 16 {
            Ok(Channel(v))
        } else {
            Err(Error::InvalidChannel(v))
        }
    }
    pub fn get(self) -> u8 {
        self.0
    }
    pub const fn default_channel() -> Self {
        Channel(0)
    }
}
impl TryFrom<u8> for Channel {
    type Error = Error;
    fn try_from(v: u8) -> Result<Self, Error> {
        Channel::new(v)
    }
}
impl From<Channel> for u8 {
    fn from(c: Channel) -> u8 {
        c.0
    }
}

/// MIDI velocity 0..=127.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Velocity(pub(crate) u8);

impl Velocity {
    pub fn new(v: u8) -> Result<Self, Error> {
        if v <= 127 {
            Ok(Velocity(v))
        } else {
            Err(Error::InvalidVelocity(v))
        }
    }
    pub fn get(self) -> u8 {
        self.0
    }
    pub fn is_silent(self) -> bool {
        self.0 == 0
    }
}
impl TryFrom<u8> for Velocity {
    type Error = Error;
    fn try_from(v: u8) -> Result<Self, Error> {
        Velocity::new(v)
    }
}
impl From<Velocity> for u8 {
    fn from(v: Velocity) -> u8 {
        v.0
    }
}

/// Normalized channel message. Running status and raw bytes are resolved by
/// the SMF/ALSA adapters before this type is constructed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MidiMessage {
    NoteOn {
        channel: Channel,
        key: Pitch,
        velocity: Velocity,
    },
    NoteOff {
        channel: Channel,
        key: Pitch,
        velocity: Velocity,
    },
    ControlChange {
        channel: Channel,
        controller: u8,
        value: u8,
    },
    ProgramChange {
        channel: Channel,
        program: u8,
    },
    PitchBend {
        channel: Channel,
        value: i16,
    },
    /// Channel pressure / poly pressure / other channel message preserved as
    /// raw data for the monitor; it never carries text meaning.
    Other {
        status: u8,
        data: [u8; 2],
    },
}

impl MidiMessage {
    pub fn channel(&self) -> Option<Channel> {
        match self {
            MidiMessage::NoteOn { channel, .. }
            | MidiMessage::NoteOff { channel, .. }
            | MidiMessage::ControlChange { channel, .. }
            | MidiMessage::ProgramChange { channel, .. }
            | MidiMessage::PitchBend { channel, .. } => Some(*channel),
            MidiMessage::Other { .. } => None,
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            MidiMessage::NoteOn { .. } => "note_on",
            MidiMessage::NoteOff { .. } => "note_off",
            MidiMessage::ControlChange { .. } => "control_change",
            MidiMessage::ProgramChange { .. } => "program_change",
            MidiMessage::PitchBend { .. } => "pitch_bend",
            MidiMessage::Other { .. } => "other",
        }
    }
}

/// Parse one complete channel message from raw status/data bytes.
/// `status` must be a channel status 0x80..=0xEF. System messages are rejected
/// here and handled by the transport adapter.
pub fn parse_channel_message(status: u8, data: &[u8]) -> Result<MidiMessage, Error> {
    if !(0x80..=0xEF).contains(&status) {
        return Err(Error::MidiParse(format!(
            "not a channel status: {status:#04x}"
        )));
    }
    let channel = Channel::new(status & 0x0F)?;
    let hi = status & 0xF0;
    let need = match hi {
        0xC0 | 0xD0 => 1,
        _ => 2,
    };
    if data.len() < need {
        return Err(Error::MidiParse(format!(
            "status {status:#04x} needs {need} data bytes, got {}",
            data.len()
        )));
    }
    match hi {
        0x80 => note_off(channel, data),
        0x90 => note_on(channel, data),
        0xB0 => control_change(channel, data),
        0xC0 => program_change(channel, data),
        0xD0 => Ok(MidiMessage::Other {
            status,
            data: [data[0], 0],
        }),
        0xE0 => pitch_bend(channel, data),
        other => Ok(MidiMessage::Other {
            status: other | channel.get(),
            data: [data[0], data.get(1).copied().unwrap_or(0)],
        }),
    }
}

/// Note-off with the wire velocity preserved.
fn note_off(channel: Channel, data: &[u8]) -> Result<MidiMessage, Error> {
    Ok(MidiMessage::NoteOff {
        channel,
        key: Pitch::new(data[0])?,
        velocity: Velocity::new(data[1])?,
    })
}

/// Note-on; velocity 0 is normalized to note-off here and nowhere else.
fn note_on(channel: Channel, data: &[u8]) -> Result<MidiMessage, Error> {
    let key = Pitch::new(data[0])?;
    let velocity = Velocity::new(data[1])?;
    Ok(if velocity.is_silent() {
        MidiMessage::NoteOff {
            channel,
            key,
            velocity,
        }
    } else {
        MidiMessage::NoteOn {
            channel,
            key,
            velocity,
        }
    })
}

fn control_change(channel: Channel, data: &[u8]) -> Result<MidiMessage, Error> {
    Ok(MidiMessage::ControlChange {
        channel,
        controller: data[0],
        value: data[1],
    })
}

fn program_change(channel: Channel, data: &[u8]) -> Result<MidiMessage, Error> {
    Ok(MidiMessage::ProgramChange {
        channel,
        program: data[0],
    })
}

fn pitch_bend(channel: Channel, data: &[u8]) -> Result<MidiMessage, Error> {
    let raw = ((data[1] as u16) << 7) | data[0] as u16;
    Ok(MidiMessage::PitchBend {
        channel,
        value: raw as i16 - 8192,
    })
}

/// One timestamped MIDI message from one source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RawMidiEvent {
    pub t_us: Micros,
    pub seq: Sequence,
    pub source: SourceIdRef,
    pub message: MidiMessage,
}

/// `SourceId` is a String; copying it in every replay event would allocate on
/// the hot path, so the event carries a compact numeric source handle. The
/// session maps handles to stable `SourceId`s in its header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SourceIdRef(pub u16);

/// Capabilities are facts, not aspirations. A simulator never claims hardware
/// velocity or finger observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct SourceCaps {
    pub hardware_velocity: bool,
    pub pedal: bool,
    pub synthetic: bool,
    pub finger_observation: bool,
    pub virtual_port: bool,
}

impl SourceCaps {
    pub fn hardware() -> Self {
        Self {
            hardware_velocity: true,
            pedal: true,
            synthetic: false,
            finger_observation: false,
            virtual_port: false,
        }
    }
    pub fn replay() -> Self {
        Self {
            hardware_velocity: false,
            pedal: true,
            synthetic: true,
            finger_observation: false,
            virtual_port: false,
        }
    }
    pub fn qwerty() -> Self {
        Self {
            hardware_velocity: false,
            pedal: false,
            synthetic: true,
            finger_observation: false,
            virtual_port: false,
        }
    }
    pub fn virtual_port() -> Self {
        Self {
            hardware_velocity: false,
            pedal: true,
            synthetic: true,
            finger_observation: false,
            virtual_port: true,
        }
    }
}

#[cfg(test)]
#[path = "midi_tests.rs"]
mod tests;

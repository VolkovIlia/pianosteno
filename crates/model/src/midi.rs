//! MIDI 1.0 channel-message model and deterministic normalization.
//!
//! The normalizer is the only place where `note-on velocity 0` becomes a
//! note-off. Downstream code therefore never has to special-case it.

use crate::{Error, Micros, Sequence};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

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
    Ok(match hi {
        0x80 => MidiMessage::NoteOff {
            channel,
            key: Pitch::new(data[0])?,
            velocity: Velocity::new(data[1])?,
        },
        0x90 => {
            let key = Pitch::new(data[0])?;
            let velocity = Velocity::new(data[1])?;
            if velocity.is_silent() {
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
            }
        }
        0xB0 => MidiMessage::ControlChange {
            channel,
            controller: data[0],
            value: data[1],
        },
        0xC0 => MidiMessage::ProgramChange {
            channel,
            program: data[0],
        },
        0xD0 => MidiMessage::Other {
            status,
            data: [data[0], 0],
        },
        0xE0 => {
            let raw = ((data[1] as u16) << 7) | data[0] as u16;
            MidiMessage::PitchBend {
                channel,
                value: raw as i16 - 8192,
            }
        }
        other => MidiMessage::Other {
            status: other | channel.get(),
            data: [data[0], data.get(1).copied().unwrap_or(0)],
        },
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

/// Per-(source, channel, pitch) physical key lifecycle.
///
/// Rules:
/// * repeated note-on without a release is rejected, never counted twice;
/// * orphan note-off is reported, never treated as a fresh attack;
/// * CC120/CC123 clear sounding notes but do not create text.
#[derive(Debug, Default, Clone)]
pub struct Lifecycle {
    down: BTreeMap<(u16, u8, u8), Velocity>,
    sustain: BTreeMap<u16, bool>,
    faults: Vec<LifecycleFault>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleFault {
    RepeatedNoteOn { source: u16, channel: u8, key: u8 },
    OrphanNoteOff { source: u16, channel: u8, key: u8 },
    AllNotesOff { source: u16, channel: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleOutcome {
    /// A new attack that the gesture parser may consume.
    Attack {
        source: u16,
        channel: u8,
        key: u8,
        velocity: u8,
    },
    /// A release; always forwarded to the timing/score layer.
    Release { source: u16, channel: u8, key: u8 },
    /// CC64 sustain changed.
    Sustain { source: u16, active: bool },
    /// State was cleared; the caller must start recovery.
    Reset { fault: LifecycleFault },
    /// Ignored system/monitor message.
    Ignored,
}

impl Lifecycle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_down(&self, source: u16, channel: u8, key: u8) -> bool {
        self.down.contains_key(&(source, channel, key))
    }

    pub fn sounding_count(&self) -> usize {
        self.down.len()
    }

    pub fn faults(&self) -> &[LifecycleFault] {
        &self.faults
    }

    /// Apply a normalized message. The caller passes the event timestamp only
    /// for ordering; note durations are not inferred here.
    pub fn apply(&mut self, source: u16, msg: MidiMessage) -> LifecycleOutcome {
        match msg {
            MidiMessage::NoteOn {
                channel,
                key,
                velocity,
            } => {
                let k = (source, channel.get(), key.get());
                if self.down.contains_key(&k) {
                    let fault = LifecycleFault::RepeatedNoteOn {
                        source,
                        channel: channel.get(),
                        key: key.get(),
                    };
                    self.faults.push(fault);
                    return LifecycleOutcome::Reset { fault };
                }
                self.down.insert(k, velocity);
                LifecycleOutcome::Attack {
                    source,
                    channel: channel.get(),
                    key: key.get(),
                    velocity: velocity.get(),
                }
            }
            MidiMessage::NoteOff { channel, key, .. } => {
                let k = (source, channel.get(), key.get());
                if self.down.remove(&k).is_none() {
                    let fault = LifecycleFault::OrphanNoteOff {
                        source,
                        channel: channel.get(),
                        key: key.get(),
                    };
                    self.faults.push(fault);
                    return LifecycleOutcome::Release {
                        source,
                        channel: channel.get(),
                        key: key.get(),
                    };
                }
                LifecycleOutcome::Release {
                    source,
                    channel: channel.get(),
                    key: key.get(),
                }
            }
            MidiMessage::ControlChange {
                channel,
                controller,
                value,
            } => match controller {
                64 => {
                    self.sustain.insert(source, value >= 64);
                    LifecycleOutcome::Sustain {
                        source,
                        active: value >= 64,
                    }
                }
                120 | 123 => {
                    self.down
                        .retain(|(s, c, _), _| !(*s == source && *c == channel.get()));
                    let fault = LifecycleFault::AllNotesOff {
                        source,
                        channel: channel.get(),
                    };
                    self.faults.push(fault);
                    LifecycleOutcome::Reset { fault }
                }
                _ => LifecycleOutcome::Ignored,
            },
            _ => LifecycleOutcome::Ignored,
        }
    }

    /// Clear all held notes for one source, e.g. on focus loss/unplug.
    pub fn clear_source(&mut self, source: u16) -> Vec<(u8, u8)> {
        let mut released = Vec::new();
        let keys: Vec<_> = self
            .down
            .keys()
            .copied()
            .filter(|(s, _, _)| *s == source)
            .collect();
        for (_, ch, key) in keys {
            self.down.remove(&(source, ch, key));
            released.push((ch, key));
        }
        released
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_on_zero_is_note_off() {
        let m = parse_channel_message(0x90, &[60, 0]).unwrap();
        assert!(matches!(m, MidiMessage::NoteOff { key, .. } if key.get() == 60));
    }

    #[test]
    fn lifecycle_rejects_repeated_attack() {
        let mut l = Lifecycle::new();
        let on = parse_channel_message(0x90, &[60, 80]).unwrap();
        let off = parse_channel_message(0x80, &[60, 0]).unwrap();
        assert!(matches!(l.apply(0, on), LifecycleOutcome::Attack { .. }));
        assert!(matches!(l.apply(0, on), LifecycleOutcome::Reset { .. }));
        assert_eq!(l.sounding_count(), 1);
        assert!(matches!(l.apply(0, off), LifecycleOutcome::Release { .. }));
        assert_eq!(l.sounding_count(), 0);
        assert!(matches!(l.apply(0, off), LifecycleOutcome::Release { .. }));
        assert_eq!(l.faults().len(), 2);
    }

    #[test]
    fn all_notes_off_clears_channel() {
        let mut l = Lifecycle::new();
        l.apply(0, parse_channel_message(0x90, &[60, 80]).unwrap());
        l.apply(0, parse_channel_message(0x90, &[64, 80]).unwrap());
        let cc = parse_channel_message(0xB0, &[123, 0]).unwrap();
        assert!(matches!(l.apply(0, cc), LifecycleOutcome::Reset { .. }));
        assert_eq!(l.sounding_count(), 0);
    }

    #[test]
    fn pitch_names_are_correct() {
        assert_eq!(Pitch::new(60).unwrap().name(), "C4");
        assert_eq!(Pitch::new(69).unwrap().name(), "A4");
        assert_eq!(Pitch::new(21).unwrap().name(), "A0");
    }
}

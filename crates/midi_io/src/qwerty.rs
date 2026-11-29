//! In-focus QWERTY piano simulator. Physical keys are mapped independently of
//! the active keyboard layout. There is no global hook: the GUI only forwards
//! key events while it has focus.

use pianosteno_model::{
    Channel, Error, Micros, MidiMessage, Pitch, Result, SourceCaps, SourceId, Velocity,
};
use std::collections::BTreeMap;

/// Physical key identity. The desktop adapter translates egui/winit keys into
/// this enum; tests use `from_char`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QwertyKey {
    Lower(u8),
    Upper(u8),
    OctaveDown,
    OctaveUp,
    Pedal,
    Unknown,
}

impl QwertyKey {
    /// Layout-independent mapping by physical character. Uppercase letters map
    /// to the same physical key as lowercase.
    pub fn from_char(c: char) -> Self {
        let c = c.to_ascii_lowercase();
        let lower = "zsxdcvgbhnjm";
        let upper = "q2w3er5t6y7u";
        if let Some(i) = lower.find(c) {
            return QwertyKey::Lower(i as u8);
        }
        if let Some(i) = upper.find(c) {
            return QwertyKey::Upper(i as u8);
        }
        match c {
            '[' => QwertyKey::OctaveDown,
            ']' => QwertyKey::OctaveUp,
            ' ' => QwertyKey::Pedal,
            _ => QwertyKey::Unknown,
        }
    }

    fn semitone(self) -> Option<u8> {
        match self {
            QwertyKey::Lower(i) => Some(i),
            QwertyKey::Upper(i) => Some(i + 12),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QwertyEvent {
    NoteOn {
        key: QwertyKey,
        pitch: Pitch,
        velocity: Velocity,
    },
    NoteOff {
        key: QwertyKey,
        pitch: Pitch,
    },
    AutoRepeatIgnored {
        key: QwertyKey,
    },
    OctaveChanged {
        octave: i8,
    },
    OctaveChangeBlocked {
        held: usize,
    },
    Pedal {
        active: bool,
    },
    FocusLost {
        released: Vec<Pitch>,
    },
    OutOfRange {
        key: QwertyKey,
        pitch: i16,
    },
    Unknown,
}

#[derive(Debug, Clone)]
pub struct QwertySource {
    id: SourceId,
    octave: i8,
    velocity: u8,
    held: BTreeMap<QwertyKey, Pitch>,
    pedal: bool,
    channel: Channel,
    caps: SourceCaps,
}

impl Default for QwertySource {
    fn default() -> Self {
        Self::new()
    }
}

impl QwertySource {
    pub const BASE_MIDI: i16 = 48; // C3

    pub fn new() -> Self {
        QwertySource {
            id: SourceId::new("qwerty"),
            octave: 0,
            velocity: 72,
            held: BTreeMap::new(),
            pedal: false,
            channel: Channel::default_channel(),
            caps: SourceCaps::qwerty(),
        }
    }

    pub fn id(&self) -> &SourceId {
        &self.id
    }
    pub fn caps(&self) -> SourceCaps {
        self.caps
    }
    pub fn octave(&self) -> i8 {
        self.octave
    }
    pub fn velocity(&self) -> u8 {
        self.velocity
    }
    pub fn set_velocity(&mut self, v: u8) -> Result<()> {
        if v == 0 || v > 127 {
            return Err(Error::InvalidVelocity(v));
        }
        self.velocity = v;
        Ok(())
    }
    pub fn held_count(&self) -> usize {
        self.held.len()
    }
    pub fn held_pitches(&self) -> Vec<Pitch> {
        self.held.values().copied().collect()
    }
    pub fn pedal(&self) -> bool {
        self.pedal
    }

    fn pitch_for(&self, key: QwertyKey) -> Option<i16> {
        key.semitone()
            .map(|s| Self::BASE_MIDI + self.octave as i16 * 12 + s as i16)
    }

    pub fn key_down(&mut self, key: QwertyKey) -> QwertyEvent {
        match key {
            QwertyKey::OctaveDown => {
                if !self.held.is_empty() {
                    return QwertyEvent::OctaveChangeBlocked {
                        held: self.held.len(),
                    };
                }
                self.octave = (self.octave - 1).max(-4);
                return QwertyEvent::OctaveChanged {
                    octave: self.octave,
                };
            }
            QwertyKey::OctaveUp => {
                if !self.held.is_empty() {
                    return QwertyEvent::OctaveChangeBlocked {
                        held: self.held.len(),
                    };
                }
                self.octave = (self.octave + 1).min(4);
                return QwertyEvent::OctaveChanged {
                    octave: self.octave,
                };
            }
            QwertyKey::Pedal => {
                self.pedal = !self.pedal;
                return QwertyEvent::Pedal { active: self.pedal };
            }
            QwertyKey::Unknown => return QwertyEvent::Unknown,
            QwertyKey::Lower(_) | QwertyKey::Upper(_) => {}
        }
        if self.held.contains_key(&key) {
            return QwertyEvent::AutoRepeatIgnored { key };
        }
        let Some(raw) = self.pitch_for(key) else {
            return QwertyEvent::Unknown;
        };
        if !(0..=127).contains(&raw) {
            return QwertyEvent::OutOfRange { key, pitch: raw };
        }
        let pitch = Pitch::new(raw as u8).expect("range checked");
        self.held.insert(key, pitch);
        QwertyEvent::NoteOn {
            key,
            pitch,
            velocity: Velocity::new(self.velocity).expect("validated"),
        }
    }

    pub fn key_up(&mut self, key: QwertyKey) -> QwertyEvent {
        match key {
            QwertyKey::Pedal => {
                self.pedal = false;
                return QwertyEvent::Pedal { active: false };
            }
            QwertyKey::OctaveDown | QwertyKey::OctaveUp | QwertyKey::Unknown => {
                return QwertyEvent::Unknown
            }
            _ => {}
        }
        match self.held.remove(&key) {
            Some(pitch) => QwertyEvent::NoteOff { key, pitch },
            None => QwertyEvent::Unknown,
        }
    }

    /// Release every held note. Must be called on focus loss and close.
    pub fn focus_lost(&mut self) -> QwertyEvent {
        let released: Vec<Pitch> = self.held.values().copied().collect();
        self.held.clear();
        self.pedal = false;
        QwertyEvent::FocusLost { released }
    }

    /// Convert an event to a normalized MIDI message plus timestamp.
    pub fn to_midi(&self, e: &QwertyEvent, t_us: Micros) -> Option<(Micros, MidiMessage)> {
        match e {
            QwertyEvent::NoteOn {
                pitch, velocity, ..
            } => Some((
                t_us,
                MidiMessage::NoteOn {
                    channel: self.channel,
                    key: *pitch,
                    velocity: *velocity,
                },
            )),
            QwertyEvent::NoteOff { pitch, .. } => Some((
                t_us,
                MidiMessage::NoteOff {
                    channel: self.channel,
                    key: *pitch,
                    velocity: Velocity::new(0).unwrap(),
                },
            )),
            QwertyEvent::Pedal { active } => Some((
                t_us,
                MidiMessage::ControlChange {
                    channel: self.channel,
                    controller: 64,
                    value: if *active { 127 } else { 0 },
                },
            )),
            QwertyEvent::FocusLost { released } => {
                // Only the first note is representable in one message; callers
                // should use `focus_lost_messages` for all releases.
                released.first().map(|p| {
                    (
                        t_us,
                        MidiMessage::NoteOff {
                            channel: self.channel,
                            key: *p,
                            velocity: Velocity::new(0).unwrap(),
                        },
                    )
                })
            }
            _ => None,
        }
    }

    /// All note-offs required by a focus loss, in ascending pitch order.
    pub fn focus_lost_messages(&self, t_us: Micros) -> Vec<(Micros, MidiMessage)> {
        let mut ps: Vec<u8> = self.held.values().map(|p| p.get()).collect();
        ps.sort_unstable();
        ps.dedup();
        ps.into_iter()
            .map(|p| {
                (
                    t_us,
                    MidiMessage::NoteOff {
                        channel: self.channel,
                        key: Pitch::new(p).unwrap(),
                        velocity: Velocity::new(0).unwrap(),
                    },
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_is_layout_independent_and_two_octaves() {
        assert_eq!(QwertyKey::from_char('z'), QwertyKey::Lower(0));
        assert_eq!(QwertyKey::from_char('Z'), QwertyKey::Lower(0));
        assert_eq!(QwertyKey::from_char('q'), QwertyKey::Upper(0));
        assert_eq!(QwertyKey::from_char('u'), QwertyKey::Upper(11));
    }

    #[test]
    fn auto_repeat_does_not_duplicate_attack() {
        let mut s = QwertySource::new();
        let a = s.key_down(QwertyKey::Lower(0));
        assert!(matches!(a, QwertyEvent::NoteOn { pitch, .. } if pitch.get() == 48));
        let b = s.key_down(QwertyKey::Lower(0));
        assert!(matches!(b, QwertyEvent::AutoRepeatIgnored { .. }));
        assert_eq!(s.held_count(), 1);
        assert!(matches!(
            s.key_up(QwertyKey::Lower(0)),
            QwertyEvent::NoteOff { .. }
        ));
        assert_eq!(s.held_count(), 0);
    }

    #[test]
    fn octave_shift_blocked_while_holding() {
        let mut s = QwertySource::new();
        s.key_down(QwertyKey::Lower(0));
        assert!(matches!(
            s.key_down(QwertyKey::OctaveUp),
            QwertyEvent::OctaveChangeBlocked { .. }
        ));
        s.key_up(QwertyKey::Lower(0));
        assert!(matches!(
            s.key_down(QwertyKey::OctaveUp),
            QwertyEvent::OctaveChanged { octave: 1 }
        ));
    }

    #[test]
    fn focus_loss_releases_all() {
        let mut s = QwertySource::new();
        s.key_down(QwertyKey::Lower(0));
        s.key_down(QwertyKey::Lower(4));
        let ev = s.focus_lost();
        assert!(matches!(ev, QwertyEvent::FocusLost { ref released } if released.len() == 2));
        assert_eq!(s.held_count(), 0);
        assert!(!s.pedal());
    }

    #[test]
    fn velocity_is_simulated_not_hardware() {
        let s = QwertySource::new();
        assert!(s.caps().synthetic);
        assert!(!s.caps().hardware_velocity);
        assert!(!s.caps().finger_observation);
    }
}

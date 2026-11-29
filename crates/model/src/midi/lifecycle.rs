//! Per-(source, channel, pitch) physical key lifecycle.

use super::{Channel, MidiMessage, Pitch, Velocity};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
            } => self.apply_note_on(source, channel, key, velocity),
            MidiMessage::NoteOff { channel, key, .. } => self.apply_note_off(source, channel, key),
            MidiMessage::ControlChange {
                channel,
                controller,
                value,
            } => self.apply_control(source, channel, controller, value),
            _ => LifecycleOutcome::Ignored,
        }
    }

    fn apply_note_on(
        &mut self,
        source: u16,
        channel: Channel,
        key: Pitch,
        velocity: Velocity,
    ) -> LifecycleOutcome {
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

    fn apply_note_off(&mut self, source: u16, channel: Channel, key: Pitch) -> LifecycleOutcome {
        let k = (source, channel.get(), key.get());
        if self.down.remove(&k).is_none() {
            let fault = LifecycleFault::OrphanNoteOff {
                source,
                channel: channel.get(),
                key: key.get(),
            };
            self.faults.push(fault);
        }
        LifecycleOutcome::Release {
            source,
            channel: channel.get(),
            key: key.get(),
        }
    }

    fn apply_control(
        &mut self,
        source: u16,
        channel: Channel,
        controller: u8,
        value: u8,
    ) -> LifecycleOutcome {
        match controller {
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

//! QWERTY input: focus tracking, key mapping, and synth event feeding.

use crate::PianoStenoApp;
use eframe::egui;
use pianosteno_midi_io::{QwertyEvent, QwertyKey};
use pianosteno_model::{Channel, Micros, MidiMessage, Velocity};

impl PianoStenoApp {
    pub(crate) fn handle_keys(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        self.track_focus(focused);
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            self.handle_input_event(event);
        }
    }

    fn track_focus(&mut self, focused: bool) {
        if self.focused_last && !focused {
            self.handle_focus_lost();
            self.focused_last = false;
        } else if !self.focused_last && focused {
            self.focused_last = true;
        }
    }

    fn handle_focus_lost(&mut self) {
        let now = self.now();
        if let QwertyEvent::FocusLost { released } = self.qwerty.focus_lost() {
            for pitch in released {
                self.feed_message(
                    now,
                    MidiMessage::NoteOff {
                        channel: Channel::default_channel(),
                        key: pitch,
                        velocity: Velocity::new(0).unwrap(),
                    },
                );
            }
        }
    }

    fn handle_input_event(&mut self, event: egui::Event) {
        let egui::Event::Key {
            key,
            pressed,
            repeat,
            ..
        } = event
        else {
            return;
        };
        if repeat {
            return;
        }
        let Some(qk) = map_key(key) else { return };
        let now = self.now();
        if pressed {
            self.press_key(now, qk);
        } else {
            self.release_key(now, qk);
        }
    }

    fn press_key(&mut self, now: Micros, qk: QwertyKey) {
        let e = self.qwerty.key_down(qk);
        match &e {
            QwertyEvent::NoteOn {
                pitch, velocity, ..
            } => {
                self.midi_log
                    .push(format!("{:>9}us  on  {pitch} v{}", now.0, velocity.get()));
                self.feed_message(
                    now,
                    MidiMessage::NoteOn {
                        channel: Channel::default_channel(),
                        key: *pitch,
                        velocity: *velocity,
                    },
                );
            }
            QwertyEvent::Pedal { active } => {
                self.feed_message(
                    now,
                    MidiMessage::ControlChange {
                        channel: Channel::default_channel(),
                        controller: 64,
                        value: if *active { 127 } else { 0 },
                    },
                );
            }
            QwertyEvent::OctaveChanged { octave } => {
                self.status = format!("octave {octave}");
            }
            QwertyEvent::OctaveChangeBlocked { held } => {
                self.status = format!("release {held} held key(s) before octave shift");
            }
            QwertyEvent::AutoRepeatIgnored { .. } => {}
            QwertyEvent::OutOfRange { pitch, .. } => {
                self.status = format!("pitch {pitch} out of MIDI range");
            }
            _ => {}
        }
    }

    fn release_key(&mut self, now: Micros, qk: QwertyKey) {
        if let QwertyEvent::NoteOff { pitch, .. } = self.qwerty.key_up(qk) {
            self.midi_log.push(format!("{:>9}us  off {pitch}", now.0));
            self.feed_message(
                now,
                MidiMessage::NoteOff {
                    channel: Channel::default_channel(),
                    key: pitch,
                    velocity: Velocity::new(0).unwrap(),
                },
            );
        }
    }
}

fn map_key(key: egui::Key) -> Option<QwertyKey> {
    let name = key.name();
    if name.len() == 1 {
        let c = name.chars().next()?;
        return Some(QwertyKey::from_char(c));
    }
    match key {
        egui::Key::OpenBracket => Some(QwertyKey::OctaveDown),
        egui::Key::CloseBracket => Some(QwertyKey::OctaveUp),
        egui::Key::Space => Some(QwertyKey::Pedal),
        _ => None,
    }
}

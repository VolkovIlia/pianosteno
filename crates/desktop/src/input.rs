//! Focus router and physical key mapping. Piano input is allowed only when the
//! local sink is active, no text field has focus, no modal is open, the page
//! plays music, the session is not paused and no chord-producing modifier is
//! held. Space types in a search field and is a pedal only in the piano zone.

use crate::ui::UiModel;
use crate::PianoStenoApp;
use eframe::egui;
use pianosteno_midi_io::{QwertyEvent, QwertyKey};
use pianosteno_model::{Channel, Micros, MidiMessage, Velocity};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusZone {
    Piano,
    TextField,
    Dialog,
    SystemInactive,
}

pub fn piano_input_allowed(ctx: &egui::Context, ui: &UiModel) -> bool {
    if ui.show_help || ui.system_armed || ui.paused {
        return false;
    }
    if !ui.page.plays() {
        return false;
    }
    if ctx.egui_wants_keyboard_input() {
        return false;
    }
    let modifiers = ctx.input(|i| i.modifiers);
    !(modifiers.ctrl || modifiers.alt || modifiers.mac_cmd || modifiers.command)
}

/// Physical layout: key → the one-character name it produces. Independent of
/// the active Latin/Cyrillic layout; `from_char` assigns the note.
const PHYSICAL_KEYS: &[(egui::Key, &str)] = &[
    (egui::Key::Z, "z"),
    (egui::Key::S, "s"),
    (egui::Key::X, "x"),
    (egui::Key::D, "d"),
    (egui::Key::C, "c"),
    (egui::Key::V, "v"),
    (egui::Key::G, "g"),
    (egui::Key::B, "b"),
    (egui::Key::H, "h"),
    (egui::Key::N, "n"),
    (egui::Key::J, "j"),
    (egui::Key::M, "m"),
    (egui::Key::Q, "q"),
    (egui::Key::Num2, "2"),
    (egui::Key::W, "w"),
    (egui::Key::Num3, "3"),
    (egui::Key::E, "e"),
    (egui::Key::R, "r"),
    (egui::Key::Num5, "5"),
    (egui::Key::T, "t"),
    (egui::Key::Num6, "6"),
    (egui::Key::Y, "y"),
    (egui::Key::Num7, "7"),
    (egui::Key::U, "u"),
];

/// Physical layout mapping: independent of the active Latin/Cyrillic layout.
pub fn map_physical_key(key: egui::Key) -> Option<QwertyKey> {
    match key {
        egui::Key::OpenBracket => return Some(QwertyKey::OctaveDown),
        egui::Key::CloseBracket => return Some(QwertyKey::OctaveUp),
        egui::Key::Space => return Some(QwertyKey::Pedal),
        _ => {}
    }
    let (_, name) = PHYSICAL_KEYS.iter().find(|(k, _)| *k == key)?;
    Some(QwertyKey::from_char(name.chars().next()?))
}

impl PianoStenoApp {
    pub(crate) fn focus_zone(&self, ctx: &egui::Context) -> FocusZone {
        if self.ui.system_armed {
            FocusZone::SystemInactive
        } else if self.ui.show_help {
            FocusZone::Dialog
        } else if ctx.egui_wants_keyboard_input() {
            FocusZone::TextField
        } else if self.ui.page.plays() {
            FocusZone::Piano
        } else {
            FocusZone::TextField
        }
    }

    pub(crate) fn handle_keys(&mut self, ctx: &egui::Context) {
        self.track_focus(ctx);
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            self.handle_key_event(ctx, event);
        }
    }

    fn track_focus(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if !self.focus_initialized {
            // The first frame is not a focus loss: a window launched in the
            // background must not report a lost gesture that never happened.
            self.focused_last = focused;
            self.focus_initialized = true;
        } else if self.focused_last && !focused {
            self.handle_focus_lost();
        }
        self.focused_last = focused;
    }

    fn handle_key_event(&mut self, ctx: &egui::Context, event: egui::Event) {
        let egui::Event::Key {
            key,
            physical_key,
            pressed,
            repeat,
            ..
        } = event
        else {
            return;
        };
        if key == egui::Key::Escape {
            if pressed && !repeat {
                if self.ui.show_help {
                    self.ui.show_help = false;
                } else {
                    self.toggle_pause();
                }
            }
            return;
        }
        if repeat {
            return;
        }
        let Some(qk) = map_physical_key(physical_key.unwrap_or(key)) else {
            return;
        };
        if self.focus_zone(ctx) != FocusZone::Piano || !piano_input_allowed(ctx, &self.ui) {
            return;
        }
        let now = self.now();
        if pressed {
            self.press_key(now, qk);
        } else {
            self.release_key(now, qk);
        }
    }

    pub(crate) fn handle_focus_lost(&mut self) {
        let now = self.now();
        let released = match self.qwerty.focus_lost() {
            QwertyEvent::FocusLost { released } => released,
            _ => Vec::new(),
        };
        for pitch in released {
            self.feed_message(
                now,
                MidiMessage::NoteOff {
                    channel: Channel::default_channel(),
                    key: pitch,
                    velocity: Velocity::new(0).unwrap(),
                },
            );
            self.audio
                .send(pianosteno_audio::AudioCommand::NoteOff { pitch: pitch.get() });
        }
        self.audio.send(pianosteno_audio::AudioCommand::AllOff);
        self.ui.set_status(
            crate::ui::StatusKind::Warn,
            "Окно потеряло фокус. Незавершённый жест не записан.",
        );
    }

    /// Release every held key and silence the synth. Used on page switch,
    /// arm/disarm, pause and source switch. Never commits text.
    pub(crate) fn release_all_held(&mut self, reason: &str) {
        let now = self.now();
        for pitch in self.qwerty.held_pitches() {
            self.feed_message(
                now,
                MidiMessage::NoteOff {
                    channel: Channel::default_channel(),
                    key: pitch,
                    velocity: Velocity::new(0).unwrap(),
                },
            );
            self.audio
                .send(pianosteno_audio::AudioCommand::NoteOff { pitch: pitch.get() });
        }
        let _ = self.qwerty.focus_lost();
        self.audio.send(pianosteno_audio::AudioCommand::AllOff);
        if self.qwerty.held_count() == 0 && !reason.is_empty() {
            self.ui
                .set_status(crate::ui::StatusKind::Info, reason.to_string());
        }
    }

    fn press_key(&mut self, now: Micros, qk: QwertyKey) {
        let e = self.qwerty.key_down(qk);
        match &e {
            QwertyEvent::NoteOn {
                pitch, velocity, ..
            } => {
                self.note_on(*pitch, velocity.get(), now);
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
                self.ui.set_status(
                    crate::ui::StatusKind::Info,
                    format!("Октава: {octave:+} клавишами [ ]"),
                );
            }
            QwertyEvent::OctaveChangeBlocked { held } => {
                self.ui.set_status(
                    crate::ui::StatusKind::Warn,
                    format!("Отпустите {held} зажатых клавиш перед сменой октавы"),
                );
            }
            QwertyEvent::AutoRepeatIgnored { .. } => {}
            QwertyEvent::OutOfRange { pitch, .. } => {
                self.ui.set_status(
                    crate::ui::StatusKind::Warn,
                    format!("Высота {pitch} вне диапазона MIDI"),
                );
            }
            _ => {}
        }
    }

    fn release_key(&mut self, now: Micros, qk: QwertyKey) {
        if let QwertyEvent::NoteOff { pitch, .. } = self.qwerty.key_up(qk) {
            self.note_off(pitch, now);
        }
    }

    pub(crate) fn note_on(&mut self, pitch: pianosteno_model::Pitch, velocity: u8, now: Micros) {
        self.midi_log.push(format!(
            "{:>9}us  on  {pitch} v{velocity}",
            now.0,
            pitch = pitch.get()
        ));
        let len = self.midi_log.len();
        if len > 200 {
            self.midi_log.drain(..len - 200);
        }
        if self.settings_now().sound {
            self.audio.send(pianosteno_audio::AudioCommand::NoteOn {
                pitch: pitch.get(),
                velocity,
            });
        }
        self.feed_message(
            now,
            MidiMessage::NoteOn {
                channel: Channel::default_channel(),
                key: pitch,
                velocity: Velocity::new(velocity).unwrap(),
            },
        );
    }

    pub(crate) fn note_off(&mut self, pitch: pianosteno_model::Pitch, now: Micros) {
        self.midi_log
            .push(format!("{:>9}us  off {pitch}", now.0, pitch = pitch.get()));
        self.audio
            .send(pianosteno_audio::AudioCommand::NoteOff { pitch: pitch.get() });
        self.feed_message(
            now,
            MidiMessage::NoteOff {
                channel: Channel::default_channel(),
                key: pitch,
                velocity: Velocity::new(0).unwrap(),
            },
        );
    }

    /// Arm or disarm the external sink. Arming releases held keys while the
    /// local sink is still open, so their note-offs reach the engine; only then
    /// does the flag close local input. Disarming restores it.
    pub(crate) fn set_system_armed(&mut self, armed: bool) {
        if armed {
            self.release_all_held("");
            self.send(pianosteno_engine::SessionCommand::CancelPending);
            self.ui.system_armed = true;
            self.ui.set_status(
                crate::ui::StatusKind::Warn,
                "Системный ввод включён: локальный документ больше не получает текст.",
            );
        } else {
            self.ui.system_armed = false;
            self.ui.set_status(
                crate::ui::StatusKind::Info,
                "Системный ввод остановлен; локальный ввод восстановлен.",
            );
        }
    }

    pub(crate) fn toggle_pause(&mut self) {
        self.ui.paused = !self.ui.paused;
        if self.ui.paused {
            self.release_all_held("Пауза. Клавиши отпущены.");
        } else {
            self.ui
                .set_status(crate::ui::StatusKind::Info, "Продолжение.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::shell::Page;
    use crate::ui::UiModel;

    fn model(page: Page) -> UiModel {
        let mut m = UiModel::new_default();
        m.page = page;
        m
    }

    #[test]
    fn every_physical_piano_key_maps_independently_of_layout() {
        let cases = [
            (egui::Key::Z, "z"),
            (egui::Key::M, "m"),
            (egui::Key::Q, "q"),
            (egui::Key::Num5, "5"),
            (egui::Key::U, "u"),
        ];
        for (key, name) in cases {
            let c = name.chars().next().unwrap();
            assert_eq!(map_physical_key(key), Some(QwertyKey::from_char(c)));
        }
        assert_eq!(
            map_physical_key(egui::Key::OpenBracket),
            Some(QwertyKey::OctaveDown)
        );
        assert_eq!(map_physical_key(egui::Key::A), None);
    }

    #[test]
    fn non_playing_pages_and_dialogs_block_piano_input() {
        let ctx = egui::Context::default();
        let mut m = model(Page::Dictionary);
        assert!(!piano_input_allowed(&ctx, &m));
        m.page = Page::Learn;
        assert!(piano_input_allowed(&ctx, &m));
        m.show_help = true;
        assert!(!piano_input_allowed(&ctx, &m));
        m.show_help = false;
        m.system_armed = true;
        assert!(!piano_input_allowed(&ctx, &m));
        m.system_armed = false;
        m.paused = true;
        assert!(!piano_input_allowed(&ctx, &m));
    }
}

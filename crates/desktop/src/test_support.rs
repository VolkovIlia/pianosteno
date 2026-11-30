//! Test harness for the real app: drives the same public UI root and the same
//! engine path as a user, without an `eframe::Frame`. Not a production path.

use crate::settings::Settings;
use crate::ui::shell::Page;
use crate::{PianoStenoApp, SessionRecord};
use eframe::egui;
use pianosteno_midi_io::TransportEvent;
use pianosteno_model::{
    Action, Channel, Micros, MidiMessage, Pitch, Sequence, SourceIdRef, Velocity,
};
use pianosteno_stenocode::{parse_frequency_tsv, Lexicon};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct Harness {
    pub app: PianoStenoApp,
    pub ctx: egui::Context,
}

impl Harness {
    pub fn new(data_dir: PathBuf) -> Self {
        let ctx = egui::Context::default();
        let app = PianoStenoApp::new_for_test(&ctx, reference_lexicon(), data_dir);
        Self { app, ctx }
    }

    pub fn render(&mut self, width: f32, height: f32) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, height),
            )),
            ..egui::RawInput::default()
        };
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(input, |ui| app.run_ui_root(ui));
        // Headless: no painter consumes the texture deltas.
        output.textures_delta.clear();
        output
    }

    pub fn page(&self) -> Page {
        self.app.ui.page
    }

    pub fn set_page(&mut self, page: Page) {
        self.app.set_page(page);
    }

    pub fn settings(&mut self) -> &mut Settings {
        &mut self.app.ui.settings
    }

    pub fn doc_text(&self) -> &str {
        self.app.doc.text()
    }

    pub fn phase(&self) -> u8 {
        self.app.snapshot.phase
    }

    pub fn prepare_lesson(&mut self, idx: usize) -> bool {
        self.app.prepare_lesson(idx)
    }

    pub fn prepare_text(&mut self, text: &str) -> bool {
        self.app.prepare_text_plan(text)
    }

    pub fn plan_len(&self) -> usize {
        self.app.ui.plan.as_ref().map(|p| p.len()).unwrap_or(0)
    }

    pub fn plan_text(&self) -> Option<String> {
        self.app.ui.plan.as_ref().map(|p| p.text.clone())
    }

    pub fn search(&mut self, query: &str) -> Vec<String> {
        self.app.ui.catalog_query = query.to_string();
        self.app.ui.refresh_search(&self.app.catalog, false);
        self.app
            .ui
            .catalog_hits
            .iter()
            .map(|e| e.literal.clone())
            .collect()
    }

    pub fn prepare_selected_search_result(&mut self, index: usize) -> bool {
        let Some(entry) = self.app.ui.catalog_hits.get(index).cloned() else {
            return false;
        };
        self.app.prepare_entry_plan(&entry)
    }

    pub fn dictionary_query(&mut self, query: &str) -> Vec<String> {
        self.app.ui.dict_query = query.to_string();
        self.app.ui.refresh_search(&self.app.catalog, true);
        self.app
            .ui
            .dict_hits
            .iter()
            .map(|e| e.literal.clone())
            .collect()
    }

    /// Play the prepared plan through the real engine at exact synthetic slot
    /// times. Each cell is finalized by the next cell's first attack; one extra
    /// attack closes the last cell. No audio is required.
    pub fn play_plan(&mut self) -> bool {
        let Some(plan) = self.app.ui.plan.clone() else {
            return false;
        };
        let carrier = self.app.carrier.clone();
        let slot_us = self.app.snapshot.slot_us.max(1);
        let cell_us = slot_us * 6;
        let base = self.app.now().0 + 1000;
        for i in 0..plan.len() {
            let Some(cell) = plan.expected_cell(i, &carrier) else {
                return false;
            };
            let t0 = base + i as u64 * cell_us;
            self.play_cell(&cell, t0, slot_us);
        }
        let t = base + plan.len() as u64 * cell_us;
        self.feed_note(t, 60, 1000);
        let expected = plan.text.clone();
        self.wait_until(Duration::from_secs(5), |h| h.doc_text() == expected)
    }

    /// Emit one cell's six slots: right-hand notes plus any left-hand attack.
    fn play_cell(&mut self, cell: &pianosteno_carrier::Cell, t0: u64, slot_us: u64) {
        for slot in 0..6u32 {
            let mut pitches: Vec<u8> = Vec::new();
            if let Some(p) = cell.right.get(slot as usize) {
                pitches.push(*p);
            }
            if cell.left_attacks.contains(&(slot as u8)) {
                pitches.push(cell.bass);
            }
            for pitch in pitches {
                self.feed_note(t0 + slot as u64 * slot_us, pitch, 1500);
            }
        }
    }

    /// One attack and its release, in the same order the source would send.
    fn feed_note(&mut self, t_us: u64, pitch: u8, release_us: u64) {
        self.feed(
            t_us,
            MidiMessage::NoteOn {
                channel: Channel::default_channel(),
                key: Pitch::new(pitch).unwrap(),
                velocity: Velocity::new(72).unwrap(),
            },
        );
        self.feed(
            t_us + release_us,
            MidiMessage::NoteOff {
                channel: Channel::default_channel(),
                key: Pitch::new(pitch).unwrap(),
                velocity: Velocity::new(0).unwrap(),
            },
        );
    }

    fn feed(&mut self, t_us: u64, message: MidiMessage) {
        let ev = TransportEvent {
            t_us: Micros(t_us),
            seq: Sequence(self.app.qwerty_seq),
            source: SourceIdRef(pianosteno_midi_io::SOURCE_QWERTY),
            message,
        };
        self.app.qwerty_seq += 1;
        self.app.records.push(crate::SessionRecord::Midi(ev));
        self.app
            .runtime
            .send_step(ev)
            .expect("worker accepts event");
    }

    pub fn wait_until(&mut self, timeout: Duration, mut done: impl FnMut(&Self) -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            self.app.drain_worker();
            if done(self) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        self.app.drain_worker();
        done(self)
    }

    pub fn wait_until_ms(&mut self, ms: u64, done: impl FnMut(&Self) -> bool) -> bool {
        self.wait_until(Duration::from_millis(ms), done)
    }

    pub fn settle(&mut self) {
        let _ = self.wait_until(Duration::from_millis(120), |_| true);
        self.app.drain_worker();
    }

    /// Press a real QWERTY key through the same source the UI uses, leaving it
    /// held, so focus-loss release is exercised rather than simulated.
    pub fn hold_qwerty(&mut self, key: char) {
        use pianosteno_midi_io::QwertyEvent;
        let qk = pianosteno_midi_io::QwertyKey::from_char(key);
        let event = self.app.qwerty.key_down(qk);
        if let QwertyEvent::NoteOn {
            pitch, velocity, ..
        } = event
        {
            self.feed(
                self.app.now().0,
                MidiMessage::NoteOn {
                    channel: Channel::default_channel(),
                    key: pitch,
                    velocity,
                },
            );
        }
    }

    /// Press through the app's own gate (`feed_message`), so one-sink and
    /// storage gates are exercised.
    pub fn press_local(&mut self, pitch: u8) {
        self.app.feed_message(
            self.app.now(),
            MidiMessage::NoteOn {
                channel: Channel::default_channel(),
                key: Pitch::new(pitch).unwrap(),
                velocity: Velocity::new(72).unwrap(),
            },
        );
    }

    pub fn hold_note(&mut self, pitch: u8) {
        self.feed(
            self.app.now().0,
            MidiMessage::NoteOn {
                channel: Channel::default_channel(),
                key: Pitch::new(pitch).unwrap(),
                velocity: Velocity::new(72).unwrap(),
            },
        );
    }

    pub fn focus_lost(&mut self) {
        self.app.handle_focus_lost();
    }

    pub fn held_keys(&self) -> usize {
        self.app.qwerty.held_count()
    }

    pub fn undo(&mut self) {
        self.app.apply_action(Action::UndoToken);
    }

    pub fn delete_grapheme(&mut self) {
        self.app.apply_action(Action::DeleteGrapheme);
    }

    pub fn wrong_attack_then_finalize(&mut self) {
        let t = self.app.now().0 + 1000;
        self.feed(
            t,
            MidiMessage::NoteOn {
                channel: Channel::default_channel(),
                key: Pitch::new(61).unwrap(),
                velocity: Velocity::new(72).unwrap(),
            },
        );
        self.feed(
            t + 1000,
            MidiMessage::NoteOff {
                channel: Channel::default_channel(),
                key: Pitch::new(61).unwrap(),
                velocity: Velocity::new(0).unwrap(),
            },
        );
        let slot_us = self.app.snapshot.slot_us.max(1);
        let t2 = t + slot_us * 6;
        self.feed(
            t2,
            MidiMessage::NoteOn {
                channel: Channel::default_channel(),
                key: Pitch::new(60).unwrap(),
                velocity: Velocity::new(72).unwrap(),
            },
        );
        self.feed(
            t2 + 1000,
            MidiMessage::NoteOff {
                channel: Channel::default_channel(),
                key: Pitch::new(60).unwrap(),
                velocity: Velocity::new(0).unwrap(),
            },
        );
        let _ = self.wait_until(Duration::from_secs(2), |h| h.recovery().is_some());
    }

    pub fn set_system_armed(&mut self, armed: bool) {
        self.app.set_system_armed(armed);
    }

    pub fn system_armed(&self) -> bool {
        self.app.ui.system_armed
    }

    pub fn note_offs(&self, pitch: u8) -> usize {
        self.app
            .records
            .iter()
            .filter(|record| {
                matches!(record, SessionRecord::Midi(event)
                    if matches!(event.message, MidiMessage::NoteOff { key, .. } if key.get() == pitch))
            })
            .count()
    }

    pub fn state(&self) -> pianosteno_engine::EngineState {
        self.app.snapshot.state
    }

    pub fn recovery(&self) -> Option<pianosteno_engine::RejectReason> {
        self.app.recovery.clone()
    }

    pub fn retry(&mut self) {
        self.app.send(pianosteno_engine::SessionCommand::Retry);
    }

    pub fn audition(&mut self) {
        self.app.audition_current_cell();
    }

    pub fn midi_events(&self) -> usize {
        self.app.records.len()
    }

    pub fn hardware_cells(&self) -> u64 {
        self.app.stats.hardware_cells
    }

    pub fn learning_samples(&self) -> u64 {
        self.app.learning.skills.values().map(|s| s.samples).sum()
    }

    pub fn observe_hardware(&mut self, skill: pianosteno_learning::Skill, quality: f64) {
        self.app
            .learning
            .observe(
                skill,
                quality,
                pianosteno_learning::EvidenceSource::MidiObserved,
                0,
                Some(72),
            )
            .unwrap();
    }

    pub fn due_skills(&self) -> usize {
        self.app.learning.due(u64::MAX).len()
    }

    pub fn multi_line_target(&mut self, text: &str) -> bool {
        self.app.ui.transcript_target = text.to_string();
        self.app.prepare_text_plan(text)
    }

    pub fn plan_off_plan(&self) -> bool {
        self.app.ui.off_plan
    }

    pub fn status_text(&self) -> &str {
        &self.app.ui.status.text
    }

    pub fn audio_ready(&self) -> bool {
        matches!(
            self.app.audio.status(),
            pianosteno_audio::AudioStatus::Ready { .. }
        )
    }

    pub fn vocabulary_label(&self) -> Option<&str> {
        self.app.vocabulary_label.as_deref()
    }
}

pub fn reference_lexicon() -> Lexicon {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/frequency_sample.tsv"
    ))
    .unwrap();
    Lexicon::reference_from_rows(&parse_frequency_tsv(&text)).unwrap()
}

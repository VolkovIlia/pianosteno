//! Deterministic in-process QWERTY sessions (#17, automatable half).
//!
//! These tests press the same physical keys a human would, at exact slot
//! offsets, and drive the real engine. They are not a substitute for a hardware
//! transcript; that stays NOT_RUN.

use pianosteno_carrier::{CarrierKind, Cell};
use pianosteno_engine::{effects_to_text, Engine, EngineConfig, EngineEffect, EngineState};
use pianosteno_midi_io::{
    MidiSource, QwertyEvent, QwertyKey, QwertySource, TransportEvent, SOURCE_QWERTY,
};
use pianosteno_model::{Micros, MidiMessage, Sequence, SourceCaps, SourceIdRef};
use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};
use std::collections::BTreeMap;

const BPM: u16 = 72;
const KIND: CarrierKind = CarrierKind::R3;
const WINDOW: u64 = 45_000;

fn lexicon() -> Lexicon {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/frequency_sample.tsv"
    ))
    .unwrap();
    Lexicon::reference_from_rows(&parse_frequency_tsv(&text)).unwrap()
}

struct Sim {
    source: QwertySource,
    engine: Engine,
    cells: Vec<Cell>,
    slot_us: u64,
    cell_us: u64,
    fx: Vec<EngineEffect>,
    seq: u64,
}

impl Sim {
    fn new(text: &str) -> Self {
        let lex = lexicon();
        let codec = Codec::new(lex.clone()).unwrap();
        let digits = codec.encode(text).unwrap();
        let mut config = EngineConfig::elastic(KIND, BPM);
        config.source_filter = Some(SOURCE_QWERTY);
        let mut engine = Engine::new(config, lex).unwrap();
        let slot_us = engine.slot_us();
        let cell_us = slot_us * KIND.slots_per_cell() as u64;
        let cells = engine.cells_for_digits(&digits).unwrap();
        engine.start(Micros(0), SourceCaps::qwerty());
        Self {
            source: QwertySource::new(),
            engine,
            cells,
            slot_us,
            cell_us,
            fx: Vec::new(),
            seq: 0,
        }
    }

    fn step(&mut self, t: u64, message: MidiMessage) {
        let ev = TransportEvent {
            t_us: Micros(t),
            seq: Sequence(self.seq),
            source: SourceIdRef(SOURCE_QWERTY),
            message,
        };
        self.seq += 1;
        let fx = self.engine.step(ev);
        self.fx.extend(fx);
    }

    fn press(&mut self, key: QwertyKey, t: u64) {
        let event = self.source.key_down(key);
        if let Some((_, message)) = self.source.to_midi(&event, Micros(t)) {
            self.step(t, message);
        }
    }

    fn release(&mut self, key: QwertyKey, t: u64) {
        let event = self.source.key_up(key);
        if let Some((_, message)) = self.source.to_midi(&event, Micros(t)) {
            self.step(t, message);
        }
    }

    /// Physical key whose pitch matches at the current octave, if reachable.
    fn key_for(&self, pitch: u8) -> Option<QwertyKey> {
        let base = self.source.base_pitch();
        let semitone = i16::from(pitch) - base;
        match semitone {
            0..=11 => Some(QwertyKey::Lower(semitone as u8)),
            12..=23 => Some(QwertyKey::Upper((semitone - 12) as u8)),
            _ => None,
        }
    }

    fn play_cell(&mut self, index: usize, base: u64) {
        let cell = self.cells[index].clone();
        let mut by_slot: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
        for (slot, pitch) in cell.right.iter().enumerate() {
            by_slot.entry(slot as u32).or_default().push(*pitch);
        }
        for slot in &cell.left_attacks {
            by_slot.entry(*slot as u32).or_default().push(cell.bass);
        }
        let hold = self.slot_us * 85 / 100;
        for (slot, pitches) in by_slot {
            let t = base + u64::from(slot) * self.slot_us;
            let keys: Vec<QwertyKey> = pitches
                .iter()
                .map(|p| {
                    self.key_for(*p)
                        .unwrap_or_else(|| panic!("pitch {p} unreachable on QWERTY"))
                })
                .collect();
            for key in &keys {
                self.press(*key, t);
            }
            for key in &keys {
                self.release(*key, t + hold);
            }
        }
    }

    fn play_from(&mut self, from: usize, base: u64) {
        for j in from..self.cells.len() {
            self.play_cell(j, base + (j - from) as u64 * self.cell_us);
        }
    }

    fn close(&mut self, at: u64) {
        let fx = self.engine.tick(Micros(at));
        self.fx.extend(fx);
    }

    fn text(&self) -> String {
        effects_to_text(&self.fx)
    }
}

#[test]
fn qwerty_sentence_commits_exact_text() {
    let text = "я не знаю.";
    let mut sim = Sim::new(text);
    assert_eq!(sim.source.octave(), 0, "reference cells fit one octave");
    sim.play_from(0, 100_000);
    let end = 100_000 + sim.cells.len() as u64 * sim.cell_us + sim.cell_us + WINDOW;
    sim.close(end);
    assert_eq!(sim.text(), text);
    assert_eq!(sim.engine.state(), EngineState::Finished);
    assert_eq!(sim.source.held_count(), 0, "no key left down");
}

#[test]
fn wrong_note_recovers_and_replays_to_the_same_text() {
    let text = "я не знаю.";
    let mut sim = Sim::new(text);
    let bad_cell = 2usize;
    for j in 0..bad_cell {
        sim.play_cell(j, j as u64 * sim.cell_us);
    }
    let t = bad_cell as u64 * sim.cell_us + 2 * sim.slot_us;
    sim.press(QwertyKey::Upper(11), t);
    sim.release(QwertyKey::Upper(11), t + sim.slot_us * 85 / 100);
    sim.close(t + sim.cell_us + WINDOW + 1);
    assert_eq!(sim.engine.state(), EngineState::Recovery);
    let committed = sim.text();
    assert!(
        text.starts_with(&committed),
        "only already-committed text may survive, got {committed:?}"
    );

    let start = sim.engine.cell_index();
    let resume = 20 * sim.cell_us;
    sim.fx.extend(sim.engine.retry(Micros(resume)));
    sim.play_from(start as usize, resume);
    let end = resume + (sim.cells.len() as u64 - start) * sim.cell_us + sim.cell_us + WINDOW;
    sim.close(end);
    assert_eq!(sim.text(), text);
    assert_eq!(sim.engine.state(), EngineState::Finished);
}

#[test]
fn long_pause_in_elastic_mode_is_not_a_fault() {
    let text = "я не знаю.";
    let mut sim = Sim::new(text);
    let half = sim.cells.len() / 2;
    for j in 0..half {
        sim.play_cell(j, j as u64 * sim.cell_us);
    }
    // Two seconds of silence, then the rest: elastic cells keep their own origin.
    let resume = half as u64 * sim.cell_us + 2_000_000;
    for j in half..sim.cells.len() {
        sim.play_cell(j, resume + (j - half) as u64 * sim.cell_us);
    }
    let end = resume + (sim.cells.len() - half) as u64 * sim.cell_us + sim.cell_us + WINDOW;
    sim.close(end);
    assert_eq!(sim.text(), text);
    assert_eq!(sim.engine.state(), EngineState::Finished);
    assert_eq!(sim.engine.snapshot().rejected_cells, 0);
}

#[test]
fn focus_loss_releases_every_held_key() {
    let mut sim = Sim::new("я не знаю.");
    sim.press(QwertyKey::Lower(0), 0);
    sim.press(QwertyKey::Lower(4), 0);
    sim.press(QwertyKey::Upper(3), 0);
    assert_eq!(sim.source.held_count(), 3);
    assert_eq!(sim.engine.sounding_count(), 3);

    let releases = sim.source.focus_lost_messages(Micros(1_000));
    let QwertyEvent::FocusLost { released } = sim.source.focus_lost() else {
        panic!("focus loss must report its releases");
    };
    assert_eq!(released.len(), 3);
    assert_eq!(releases.len(), 3);
    for (t, message) in releases {
        sim.step(t.0, message);
    }
    assert_eq!(sim.source.held_count(), 0);
    assert_eq!(sim.engine.sounding_count(), 0);
    assert_eq!(sim.text(), "");
}

#[test]
fn source_label_and_caps_are_explicit() {
    let source = QwertySource::new();
    let info = source.info();
    assert_eq!(info.display_name, "In-focus QWERTY (synthetic velocity)");
    assert!(info.caps.synthetic);
    assert!(!info.caps.hardware_velocity);
    assert!(!info.caps.finger_observation);
    assert_eq!(info.kind, pianosteno_midi_io::SourceKind::Qwerty);
}

#[test]
fn rollover_and_octave_rules_hold_under_simulation() {
    let mut sim = Sim::new("я не знаю.");
    sim.press(QwertyKey::Lower(0), 0);
    let before = sim.fx.len();
    sim.press(QwertyKey::Lower(0), 1);
    assert_eq!(sim.fx.len(), before, "duplicate press emits no new note");
    assert!(matches!(
        sim.source.key_down(QwertyKey::Lower(0)),
        QwertyEvent::AutoRepeatIgnored { .. }
    ));
    assert!(matches!(
        sim.source.key_down(QwertyKey::OctaveUp),
        QwertyEvent::OctaveChangeBlocked { .. }
    ));
    sim.release(QwertyKey::Lower(0), 2);
    assert!(matches!(
        sim.source.key_down(QwertyKey::OctaveUp),
        QwertyEvent::OctaveChanged { octave: 1 }
    ));
    // Restore the octave so the held pitch bookkeeping stays consistent.
    assert!(matches!(
        sim.source.key_down(QwertyKey::OctaveDown),
        QwertyEvent::OctaveChanged { octave: 0 }
    ));
}

#[test]
fn every_reference_cell_fits_the_qwerty_window() {
    // A human can only reach 24 semitones at one octave. Every reference cell
    // must fit, otherwise the simulator would silently invent pitches.
    let sim = Sim::new("Ёж — ёлка; «плот» ≠ «плод». 2026");
    for (i, cell) in sim.cells.iter().enumerate() {
        let mut pitches: Vec<u8> = cell.right.clone();
        pitches.push(cell.bass);
        let min = *pitches.iter().min().unwrap();
        let max = *pitches.iter().max().unwrap();
        assert!(
            max - min <= 23,
            "cell {i} spans {} semitones",
            i16::from(max) - i16::from(min)
        );
    }
}

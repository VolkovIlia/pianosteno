//! Recovery, rollback and terminal-state contracts (#1, #4).
//!
//! Invariant under test: `snapshot.cell_index % 4 == snapshot.phase` after every
//! event, tick and command, and a rejected sequence never emits `Text`.

use pianosteno_carrier::CarrierKind;
use pianosteno_editor::Document;
use pianosteno_engine::{
    events_for_cells, Engine, EngineConfig, EngineEffect, EngineState, RejectReason,
};
use pianosteno_midi_io::TransportEvent;
use pianosteno_model::{
    Channel, Micros, MidiMessage, Pitch, Sequence, SourceCaps, SourceIdRef, TimingMode, Velocity,
};
use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};

const BPM: u16 = 72;
const KIND: CarrierKind = CarrierKind::R3;
/// Long, punctuation-heavy text: many multi-cell tokens plus an END pad.
const TARGET: &str = "Ёж — ёлка; «плот» ≠ «плод».";

fn lexicon() -> Lexicon {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/frequency_sample.tsv"
    ))
    .unwrap();
    let rows = parse_frequency_tsv(&text);
    Lexicon::reference_from_rows(&rows).unwrap()
}

fn note(t: u64, pitch: u8, on: bool) -> TransportEvent {
    let channel = Channel::new(0).unwrap();
    let key = Pitch::new(pitch).unwrap();
    let message = if on {
        MidiMessage::NoteOn {
            channel,
            key,
            velocity: Velocity::new(72).unwrap(),
        }
    } else {
        MidiMessage::NoteOff {
            channel,
            key,
            velocity: Velocity::new(0).unwrap(),
        }
    };
    TransportEvent {
        t_us: Micros(t),
        seq: Sequence(0),
        source: SourceIdRef(0),
        message,
    }
}

fn shift(ev: &TransportEvent, by: i64) -> TransportEvent {
    let mut out = *ev;
    out.t_us = Micros((ev.t_us.0 as i64 + by).max(0) as u64);
    out
}

struct Harness {
    engine: Engine,
    groups: Vec<Vec<TransportEvent>>,
    slot_us: u64,
    cell_us: u64,
    fx: Vec<EngineEffect>,
}

impl Harness {
    fn new(text: &str, timing: TimingMode, max_cells: u64) -> Self {
        let lex = lexicon();
        let codec = Codec::new(lex.clone()).unwrap();
        let digits = codec.encode(text).unwrap();
        let config = EngineConfig {
            timing,
            max_cells,
            ..EngineConfig::strict(KIND, BPM)
        };
        let mut engine = Engine::new(config, lex).unwrap();
        let slot_us = engine.slot_us();
        let slots = KIND.slots_per_cell();
        let cell_us = slot_us * slots as u64;
        let cells = engine.cells_for_digits(&digits).unwrap();
        assert!(!cells.is_empty(), "test text must encode to cells");
        let flat = events_for_cells(&cells, slots, BPM, 0, 7);
        let mut groups = vec![Vec::new(); cells.len()];
        for ev in flat {
            let idx = (ev.t_us.0 / cell_us) as usize;
            groups[idx.min(cells.len() - 1)].push(ev);
        }
        engine.start(Micros::ZERO, SourceCaps::replay());
        Self {
            engine,
            groups,
            slot_us,
            cell_us,
            fx: Vec::new(),
        }
    }

    fn cells(&self) -> usize {
        self.groups.len()
    }

    fn push(&mut self, effects: Vec<EngineEffect>) {
        self.fx.extend(effects);
        self.assert_invariant();
    }

    fn step(&mut self, ev: TransportEvent) {
        let effects = self.engine.step(ev);
        self.push(effects);
    }

    /// Play cells `[from, to)` as if cell `from` started at `at_us`.
    fn play(&mut self, from: usize, to: usize, at_us: u64) {
        let by = at_us as i64 - (from as u64 * self.cell_us) as i64;
        for j in from..to.min(self.groups.len()) {
            let group = self.groups[j].clone();
            for ev in group {
                self.step(shift(&ev, by));
            }
        }
    }

    /// Inject an unknown-pitch cell at `base_us` (its own cell boundary).
    fn error_at(&mut self, base_us: u64) {
        self.step(note(base_us, 21, true));
        self.step(note(base_us + self.slot_us * 85 / 100, 21, false));
    }

    fn tick(&mut self, now: u64) {
        let effects = self.engine.tick(Micros(now));
        self.push(effects);
    }

    /// Close the cell that started at `cell_start`: one cell plus the clock
    /// window after its origin is the first instant it can be finalized.
    fn close_cell(&mut self, cell_start: u64) {
        let now = cell_start + self.cell_us + self.engine.config().clock_window_us + 1;
        self.tick(now);
    }

    fn retry(&mut self, now: u64) {
        let effects = self.engine.retry(Micros(now));
        self.push(effects);
    }

    fn cancel(&mut self) {
        let effects = self.engine.cancel_pending();
        self.push(effects);
    }

    fn text(&self) -> String {
        let mut doc = Document::new();
        for e in &self.fx {
            if let EngineEffect::Text { action, .. } = e {
                doc.apply(action.clone())
                    .unwrap_or_else(|err| panic!("editor rejected engine text: {err}"));
            }
        }
        doc.text().to_string()
    }

    fn rollback(&self) -> Option<(u64, u8)> {
        self.fx.iter().find_map(|e| match e {
            EngineEffect::RolledBack { to_cell, to_phase } => Some((*to_cell, *to_phase)),
            _ => None,
        })
    }

    fn assert_invariant(&self) {
        let s = self.engine.snapshot();
        // Cell boundaries exist only while the session runs: the `F0` terminator
        // is terminal and by contract does not advance the parser phase, so a
        // finished session has no next boundary to be in phase with.
        if s.state == EngineState::Finished {
            return;
        }
        assert_eq!(
            s.cell_index % 4,
            u64::from(s.phase),
            "phase invariant broken: cell {} phase {}",
            s.cell_index,
            s.phase
        );
    }
}

fn has<F: Fn(&EngineEffect) -> bool>(fx: &[EngineEffect], f: F) -> bool {
    fx.iter().any(f)
}

#[test]
fn error_at_each_phase_of_the_first_token() {
    for k in 0..4usize {
        let mut h = Harness::new(TARGET, TimingMode::Strict, 100_000);
        h.play(0, k, 0);
        h.error_at(k as u64 * h.cell_us);
        h.close_cell(k as u64 * h.cell_us);

        assert_eq!(h.engine.state(), EngineState::Recovery, "k={k}");
        assert!(
            has(&h.fx, |e| matches!(e, EngineEffect::CellRejected { .. })),
            "k={k}"
        );
        assert!(
            has(&h.fx, |e| matches!(
                e,
                EngineEffect::RecoveryRequired { .. }
            )),
            "k={k}"
        );
        // No phantom commit: whatever was committed is a prefix of the target.
        let committed = h.text();
        assert!(
            TARGET.starts_with(&committed),
            "k={k} committed {committed:?}"
        );

        // A fault inside a pending token rolls back to its first cell; a fault
        // at a token boundary has nothing to roll back, so the index stays put.
        let start = match h.rollback() {
            Some((cell, _)) => {
                assert!(cell as usize <= k, "k={k}: rollback target {cell}");
                cell as usize
            }
            None => h.engine.cell_index() as usize,
        };
        assert_eq!(h.engine.cell_index() as usize, start, "k={k}");

        // Retry, then replay the rolled-back token and the rest of the text.
        let now = (k as u64 + 3) * h.cell_us;
        h.retry(now);
        assert_eq!(h.engine.state(), EngineState::AwaitCell, "k={k}");
        let n = h.cells();
        h.play(start, n, now);
        h.close_cell(now + (n - start - 1) as u64 * h.cell_us);

        assert_eq!(h.text(), TARGET, "k={k}");
        assert_eq!(h.engine.state(), EngineState::Finished, "k={k}");
    }
}

#[test]
fn multi_cell_prefix_rolls_back_index() {
    let mut h = Harness::new(TARGET, TimingMode::Strict, 100_000);
    h.play(0, 1, 0);
    // Duplicate note-on while the key is still down: a lifecycle fault.
    let first = h.groups[1][0];
    h.step(first);
    h.step(first);

    assert_eq!(h.engine.state(), EngineState::Recovery);
    let rolled = h.rollback().expect("rollback effect");
    assert_eq!(rolled.0, 0, "token start");
    assert_eq!(rolled.1, 0, "token start phase");
    assert!(has(&h.fx, |e| matches!(
        e,
        EngineEffect::CellRejected { .. }
    )));
    assert!(has(&h.fx, |e| matches!(
        e,
        EngineEffect::RecoveryRequired { .. }
    )));
    assert_eq!(h.engine.cell_index(), 0);
    assert_eq!(h.text(), "", "no phantom commit");
}

#[test]
fn cadence_padding_is_not_a_token() {
    let mut h = Harness::new(TARGET, TimingMode::Strict, 100_000);
    let k = h.cells() - 2;
    h.play(0, k, 0);
    let before = h.text();
    h.error_at(k as u64 * h.cell_us);
    h.close_cell(k as u64 * h.cell_us);

    assert_eq!(h.engine.state(), EngineState::Recovery);
    assert_eq!(h.text(), before, "recovery must not change committed text");
    // Pending outlines are raw digits, never a partially decoded literal.
    for e in &h.fx {
        if let EngineEffect::Pending { outline, .. } = e {
            assert!(
                outline.chars().all(|c| c.is_ascii_hexdigit()),
                "pending leaked a literal: {outline:?}"
            );
        }
    }

    let start = h.rollback().expect("rollback effect").0 as usize;
    let now = (k as u64 + 3) * h.cell_us;
    h.retry(now);
    let n = h.cells();
    h.play(start, n, now);
    h.close_cell(now + (n - start - 1) as u64 * h.cell_us);
    assert_eq!(h.text(), TARGET);
    assert_eq!(h.engine.state(), EngineState::Finished);
}

#[test]
fn strict_retry_rebases_to_current_cell() {
    let mut h = Harness::new(TARGET, TimingMode::Strict, 100_000);
    let k = 3usize;
    h.play(0, k, 0);
    h.error_at(k as u64 * h.cell_us);
    h.close_cell(k as u64 * h.cell_us);

    let start = h.engine.cell_index();
    // Deliberately off the old grid: rebasing must place `start` exactly at `now`.
    let now = (k as u64 + 3) * h.cell_us + h.cell_us / 3;
    h.retry(now);
    assert_eq!(h.engine.cell_index(), start);
    assert_eq!(
        h.engine.origin_us().0 + start * h.cell_us,
        now,
        "strict retry must rebase the grid"
    );

    let n = h.cells();
    h.play(start as usize, n, now);
    h.close_cell(now + (n - 1 - start as usize) as u64 * h.cell_us);
    assert_eq!(h.text(), TARGET);
    assert_eq!(h.engine.state(), EngineState::Finished);
}

#[test]
fn elastic_retry_starts_at_current_cell() {
    let mut h = Harness::new(TARGET, TimingMode::Elastic, 100_000);
    let k = 3usize;
    h.play(0, k, 0);
    h.error_at(k as u64 * h.cell_us);
    h.close_cell(k as u64 * h.cell_us);

    let start = h.engine.cell_index();
    let now = (k as u64 + 3) * h.cell_us;
    h.retry(now);
    assert_eq!(h.engine.cell_index(), start, "elastic retry keeps the cell");
    assert_eq!(h.engine.state(), EngineState::AwaitCell);

    let before = h.fx.len();
    let n = h.cells();
    h.play(start as usize, n, now);
    h.close_cell(now + (n - 1 - start as usize) as u64 * h.cell_us);
    assert!(
        has(&h.fx[before..], |e| matches!(
            e,
            EngineEffect::CellAccepted { cell, .. } if *cell == start
        )),
        "the next attack must open cell {start}"
    );
    assert_eq!(h.text(), TARGET);
    assert_eq!(h.engine.state(), EngineState::Finished);
}

#[test]
fn cancel_rolls_back_only_pending_token() {
    let mut h = Harness::new(TARGET, TimingMode::Elastic, 100_000);
    h.play(0, 2, 0);
    assert_eq!(h.text(), "", "first token still pending");
    h.cancel();

    let rolled = h.rollback().expect("rollback effect");
    assert_eq!(rolled.0, 0);
    assert_eq!(h.engine.cell_index(), 0);
    assert_eq!(h.text(), "");

    let n = h.cells();
    let now = (n as u64 + 1) * h.cell_us;
    h.play(0, n, now);
    h.close_cell(now + (n as u64 - 1) * h.cell_us);
    assert_eq!(h.text(), TARGET);
    assert_eq!(h.engine.state(), EngineState::Finished);
}

#[test]
fn repeated_errors_do_not_desync() {
    let mut h = Harness::new(TARGET, TimingMode::Elastic, 100_000);

    h.play(0, 2, 0);
    h.error_at(2 * h.cell_us);
    h.close_cell(2 * h.cell_us);
    assert_eq!(h.engine.state(), EngineState::Recovery);
    let first = h.engine.cell_index();
    let t1 = 5 * h.cell_us;
    h.retry(t1);
    h.play(first as usize, 4, t1);

    h.error_at(t1 + 4 * h.cell_us);
    h.close_cell(t1 + 4 * h.cell_us);
    assert_eq!(h.engine.state(), EngineState::Recovery);

    let second = h.engine.cell_index();
    let t2 = t1 + 6 * h.cell_us;
    h.retry(t2);
    let n = h.cells();
    h.play(second as usize, n, t2);
    h.close_cell(t2 + (n - second as usize - 1) as u64 * h.cell_us);

    assert_eq!(h.text(), TARGET);
    assert_eq!(h.engine.state(), EngineState::Finished);
    assert!(h.fx.len() >= 2);
}

#[test]
fn end_then_attack_commits_nothing() {
    let mut h = Harness::new("я", TimingMode::Strict, 100_000);
    let n = h.cells();
    h.play(0, n, 0);
    h.close_cell((n as u64 - 1) * h.cell_us);
    assert_eq!(h.engine.state(), EngineState::Finished);
    assert_eq!(h.text(), "я");

    let mark = h.fx.len();
    h.step(note(n as u64 * h.cell_us + h.cell_us, 60, true));
    let tail = &h.fx[mark..];
    assert_eq!(tail.len(), 1, "finished session rejects with one effect");
    assert!(matches!(
        &tail[0],
        EngineEffect::CellRejected {
            reason: RejectReason::AlreadyFinished,
            ..
        }
    ));

    let mark = h.fx.len();
    h.tick(n as u64 * h.cell_us + 100 * h.cell_us);
    assert_eq!(h.fx.len(), mark, "tick after END emits nothing");

    let mark = h.fx.len();
    let finish = h.engine.finish_session();
    h.push(finish);
    assert!(
        !has(&h.fx[mark..], |e| matches!(e, EngineEffect::Text { .. })),
        "explicit finish never inserts text"
    );
    assert_eq!(h.text(), "я");
}

#[test]
fn max_cells_is_terminal() {
    let mut h = Harness::new(TARGET, TimingMode::Strict, 2);
    h.play(0, 3, 0);
    let at_limit = h.text();
    assert!(
        TARGET.starts_with(&at_limit),
        "committed text is a prefix: {at_limit:?}"
    );
    assert!(has(&h.fx, |e| matches!(
        e,
        EngineEffect::SessionLimit { cells: 2 }
    )));
    assert_eq!(h.engine.state(), EngineState::Finished);
    assert_eq!(h.engine.snapshot().accepted_cells, 2);

    h.play(2, 4, 2 * h.cell_us);
    assert_eq!(h.text(), at_limit, "no text past the session limit");
    assert_eq!(h.engine.snapshot().accepted_cells, 2);
    assert!(
        !has(
            &h.fx,
            |e| matches!(e, EngineEffect::CellAccepted { cell, .. } if *cell >= 2)
        ),
        "cells past the limit are never accepted"
    );
}

#[test]
fn elastic_cell_ending_in_end_does_not_reopen() {
    let mut h = Harness::new("я", TimingMode::Elastic, 100_000);
    let n = h.cells();
    h.play(0, n, 0);
    assert_eq!(h.engine.state(), EngineState::Collecting);

    // A new attack beyond the last cell's window closes it; END makes it terminal.
    let beyond = n as u64 * h.cell_us + h.cell_us + 200_000;
    h.step(note(beyond, 60, true));
    assert_eq!(h.engine.state(), EngineState::Finished);
    assert!(has(&h.fx, |e| matches!(e, EngineEffect::Finished { .. })));

    let mark = h.fx.len();
    h.tick(beyond + h.cell_us);
    assert_eq!(h.fx.len(), mark, "no reopening after END");
    assert_eq!(h.text(), "я");
}

#[test]
fn invalid_outline_then_attack_stays_in_recovery() {
    let mut h = Harness::new(TARGET, TimingMode::Strict, 100_000);
    h.error_at(0);
    h.close_cell(0);
    assert_eq!(h.engine.state(), EngineState::Recovery);

    let mark = h.fx.len();
    for (i, pitch) in [60u8, 62, 64].into_iter().enumerate() {
        h.step(note((i as u64 + 1) * h.cell_us, pitch, true));
    }
    assert_eq!(h.engine.state(), EngineState::Recovery);
    assert!(h.fx[mark..].is_empty(), "no effect escapes recovery");
    assert_eq!(h.text(), "");

    h.retry(10 * h.cell_us);
    assert_eq!(h.engine.state(), EngineState::AwaitCell);
}

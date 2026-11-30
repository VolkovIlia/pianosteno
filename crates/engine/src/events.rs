//! Replay fixtures: transport events and authorized cells from cell data.

use pianosteno_carrier::Cell;
use pianosteno_midi_io::{
    replay::AuthorizedCell, replay::XorShift64, TransportEvent, SOURCE_REPLAY,
};
use pianosteno_model::{Channel, Micros, MidiMessage, Pitch, Sequence, SourceIdRef, Velocity};

/// Build transport events for a materialized cell sequence. Both note-ons and
/// releases are emitted; the engine consumes only attacks, while the lifecycle
/// exercises the same normalization as a real device.
pub fn events_for_cells(
    cells: &[Cell],
    slots_per_cell: u8,
    bpm: u16,
    jitter_us: i64,
    seed: u64,
) -> Vec<TransportEvent> {
    let mut rng = XorShift64(seed | 1);
    let slot_us = 30_000_000u64 / bpm.max(1) as u64;
    let mut raw = Vec::new();
    for (ci, cell) in cells.iter().enumerate() {
        collect_cell_events(
            cell,
            ci,
            slots_per_cell,
            slot_us,
            jitter_us,
            &mut rng,
            &mut raw,
        );
    }
    raw.sort_by_key(|(t, _, _, on)| (*t, if *on { 1 } else { 0 }));
    raw.into_iter()
        .enumerate()
        .map(|(seq, note)| transport_event(seq, note))
        .collect()
}

type RawNote = (u64, u8, u8, bool);

fn cell_attacks(cell: &Cell) -> Vec<(u32, u8, bool)> {
    let mut attacks: Vec<(u32, u8, bool)> = cell
        .right
        .iter()
        .enumerate()
        .map(|(s, p)| (s as u32, *p, true))
        .collect();
    attacks.extend(
        cell.left_attacks
            .iter()
            .map(|s| (*s as u32, cell.bass, false)),
    );
    attacks
}

fn collect_cell_events(
    cell: &Cell,
    ci: usize,
    slots_per_cell: u8,
    slot_us: u64,
    jitter_us: i64,
    rng: &mut XorShift64,
    raw: &mut Vec<RawNote>,
) {
    let base = ci as u64 * slots_per_cell as u64;
    let mut attacks = cell_attacks(cell);
    attacks.sort_unstable();
    for (slot, pitch, right) in attacks {
        let nominal = (base + slot as u64) * slot_us;
        let jitter = if jitter_us == 0 {
            0
        } else {
            rng.signed(jitter_us)
        };
        let t = (nominal as i64 + jitter).max(0) as u64;
        let vel = if right { 72 } else { 60 };
        raw.push((t, pitch, vel, true));
        raw.push((t + (slot_us * 85 / 100).max(1), pitch, 0, false));
    }
}

fn transport_event(seq: usize, (t, pitch, vel, on): RawNote) -> TransportEvent {
    let message = if on {
        MidiMessage::NoteOn {
            channel: Channel::new(0).unwrap(),
            key: Pitch::new(pitch).unwrap(),
            velocity: Velocity::new(vel).unwrap(),
        }
    } else {
        MidiMessage::NoteOff {
            channel: Channel::new(0).unwrap(),
            key: Pitch::new(pitch).unwrap(),
            velocity: Velocity::new(0).unwrap(),
        }
    };
    TransportEvent {
        t_us: Micros(t),
        seq: Sequence(seq as u64),
        source: SourceIdRef(SOURCE_REPLAY),
        message,
    }
}

/// Convert cells to the replay generator's note-only cell shape.
pub fn authorized_cells(cells: &[Cell]) -> Vec<AuthorizedCell> {
    cells
        .iter()
        .map(|c| AuthorizedCell {
            right: c.right.clone(),
            left_attacks: c.left_attacks.to_vec(),
            bass: c.bass,
        })
        .collect()
}

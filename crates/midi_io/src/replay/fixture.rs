//! Deterministic replay generation from authored carrier cells.

use super::message::encode_message_bytes;
use super::{
    ReplayEndLine, ReplayFixture, ReplayHeader, ReplayLine, ReplayMidiLine, REPLAY_SCHEMA_VERSION,
};
use crate::queue::TransportEvent;
use pianosteno_model::{
    Channel, Error, Micros, MidiMessage, Pitch, Result, Sequence, SourceCaps, SourceIdRef, Velocity,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayBuildConfig {
    pub session: String,
    pub profile_id: String,
    pub codebook_sha256: String,
    pub lexicon_sha256: String,
    pub bpm: u16,
    pub origin_us: u64,
    pub jitter_us: u64,
    pub drop_note_on: usize,
    pub duplicate_note_on: usize,
    pub seed: u64,
    pub velocity_rng: bool,
    /// Header fields introduced by schema 2.
    pub performance: super::Performance,
    pub timing: pianosteno_model::TimingMode,
    pub clock: String,
    pub source_kind: crate::SourceKind,
    pub source: String,
}

impl Default for ReplayBuildConfig {
    fn default() -> Self {
        Self {
            session: "generated".into(),
            profile_id: "R3-C-major-v1".into(),
            codebook_sha256: String::new(),
            lexicon_sha256: String::new(),
            bpm: 72,
            origin_us: 0,
            jitter_us: 0,
            drop_note_on: 0,
            duplicate_note_on: 0,
            seed: 42,
            velocity_rng: false,
            performance: super::Performance::Idealized,
            timing: pianosteno_model::TimingMode::Strict,
            clock: "fixed".into(),
            source_kind: crate::SourceKind::Replay,
            source: "generated".into(),
        }
    }
}

/// Small deterministic xorshift for fixture generation. It is not a
/// cryptographic RNG and is not used for security.
#[derive(Debug, Clone)]
pub struct XorShift64(pub u64);

impl XorShift64 {
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn bounded(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next_u64() % n
        }
    }
    pub fn signed(&mut self, bound: i64) -> i64 {
        if bound <= 0 {
            0
        } else {
            (self.next_u64() % (2 * bound as u64 + 1)) as i64 - bound
        }
    }
}

/// Observed notes of one authored cell. Produced by the carrier/score layer;
/// keeping it here avoids a midi_io -> carrier dependency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizedCell {
    pub right: Vec<u8>,
    pub left_attacks: Vec<u8>,
    pub bass: u8,
}

type RawEvent = (u64, u8, u8, bool);

/// Build a replay from authored cell notes. Notes are only the user's attacks;
/// no accompaniment is synthesized.
pub fn fixture_from_cells(
    cells: &[AuthorizedCell],
    slots_per_cell: u8,
    config: &ReplayBuildConfig,
) -> Result<ReplayFixture> {
    if config.bpm == 0 {
        return Err(Error::Replay("zero bpm".into()));
    }
    // The reference carriers use eighth-note slots, so one slot is half a
    // beat: 30_000_000 / bpm microseconds. `slots_per_cell` only advances the
    // cell base; it is not a second tempo computation.
    let slot_us = 30_000_000u64 / config.bpm as u64;
    let mut rng = XorShift64(config.seed | 1);
    let raw = generate_raw(cells, slots_per_cell, config, slot_us, &mut rng);
    let events = raw_to_events(raw);
    assemble(events, slot_us, config)
}

fn generate_raw(
    cells: &[AuthorizedCell],
    slots_per_cell: u8,
    config: &ReplayBuildConfig,
    slot_us: u64,
    rng: &mut XorShift64,
) -> Vec<RawEvent> {
    let mut raw: Vec<RawEvent> = Vec::new();
    let mut dropped = 0usize;
    let mut duplicated = 0usize;
    for (ci, cell) in cells.iter().enumerate() {
        let base = ci * slots_per_cell as usize;
        for (slot, pitch) in cell_attacks(cell) {
            let nominal = ((base + slot as usize) as u64) * slot_us + config.origin_us;
            let jitter = if config.jitter_us == 0 {
                0
            } else {
                rng.signed(config.jitter_us as i64)
            };
            let t = (nominal as i64 + jitter).max(config.origin_us as i64) as u64;
            if dropped < config.drop_note_on && rng.bounded(1000) < 5 {
                dropped += 1;
                continue;
            }
            let vel = if config.velocity_rng {
                50 + rng.bounded(40) as u8
            } else if cell.right.contains(&pitch) {
                72
            } else {
                60
            };
            raw.push((t, pitch, vel, true));
            if duplicated < config.duplicate_note_on && rng.bounded(1000) < 5 {
                duplicated += 1;
                raw.push((t + 1, pitch, vel, true));
            }
            // Release after 85% of a slot, never before the attack.
            let off_t = t + (slot_us * 85 / 100).max(1);
            raw.push((off_t, pitch, 0, false));
        }
    }
    // Note-off sorts before note-on at the same timestamp, which avoids a
    // spurious repeated-note-on fault on rearticulation.
    raw.sort_by_key(|(t, _, _, on)| (*t, if *on { 1 } else { 0 }));
    raw
}

fn cell_attacks(cell: &AuthorizedCell) -> Vec<(u32, u8)> {
    let mut attacks: Vec<(u32, u8)> = cell
        .right
        .iter()
        .enumerate()
        .map(|(slot, p)| (slot as u32, *p))
        .collect();
    attacks.extend(cell.left_attacks.iter().map(|s| (*s as u32, cell.bass)));
    attacks.sort_unstable();
    attacks
}

fn raw_to_events(raw: Vec<RawEvent>) -> Vec<TransportEvent> {
    let mut events = Vec::with_capacity(raw.len());
    for (seq, (t, pitch, vel, on)) in raw.into_iter().enumerate() {
        events.push(TransportEvent {
            t_us: Micros(t),
            seq: Sequence(seq as u64),
            source: SourceIdRef(0),
            message: if on {
                MidiMessage::NoteOn {
                    channel: Channel::new(0).unwrap(),
                    key: Pitch::new(pitch).unwrap(),
                    velocity: Velocity::new(vel.max(1)).unwrap(),
                }
            } else {
                MidiMessage::NoteOff {
                    channel: Channel::new(0).unwrap(),
                    key: Pitch::new(pitch).unwrap(),
                    velocity: Velocity::new(vel).unwrap(),
                }
            },
        });
    }
    events
}

fn assemble(
    events: Vec<TransportEvent>,
    slot_us: u64,
    config: &ReplayBuildConfig,
) -> Result<ReplayFixture> {
    let end_us = Micros(
        events
            .last()
            .map(|e| e.t_us.0 + slot_us)
            .unwrap_or(config.origin_us),
    );
    let header = build_header(config);
    let mut names = BTreeMap::new();
    names.insert(0u16, "replay1".to_string());
    let mut lines = vec![ReplayLine::Header(header.clone())];
    for e in &events {
        lines.push(ReplayLine::Midi(ReplayMidiLine {
            t_us: e.t_us.0,
            seq: e.seq.0,
            source_id: names
                .get(&e.source.0)
                .cloned()
                .unwrap_or_else(|| "replay1".into()),
            bytes: encode_message_bytes(&e.message)?,
        }));
    }
    lines.push(ReplayLine::End(ReplayEndLine {
        t_us: end_us.0,
        seq: events.len() as u64,
    }));
    let timeline = events
        .iter()
        .map(|e| (e.t_us, super::TimelineStep::Midi(*e)))
        .collect();
    Ok(ReplayFixture {
        header,
        events,
        commands: Vec::new(),
        end_us,
        source_names: names,
        timeline,
        lines,
    })
}

fn build_header(config: &ReplayBuildConfig) -> ReplayHeader {
    ReplayHeader {
        schema_version: REPLAY_SCHEMA_VERSION,
        session: config.session.clone(),
        profile_id: config.profile_id.clone(),
        codebook_sha256: config.codebook_sha256.clone(),
        lexicon_sha256: config.lexicon_sha256.clone(),
        source: config.source.clone(),
        source_kind: config.source_kind,
        synthetic: true,
        caps: Some(SourceCaps::replay()),
        start_state: 0,
        bpm_milli: config.bpm as u32 * 1000,
        origin_us: config.origin_us,
        clock: config.clock.clone(),
        timing: config.timing,
        decode_mode: pianosteno_stenocode::DecodeMode::V1,
        performance: config.performance,
        generation: 0,
    }
}

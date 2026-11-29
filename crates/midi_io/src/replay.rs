//! Replay fixtures: deterministic JSONL transport, generation from carrier
//! digits, and jitter/drop/duplicate injection with a recorded seed.

use crate::queue::TransportEvent;
use pianosteno_model::{
    Channel, Error, Micros, MidiMessage, Pitch, Result, Sequence, SourceCaps, SourceIdRef, Velocity,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::Path;

pub const REPLAY_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReplayLine {
    Header(ReplayHeader),
    Midi(ReplayMidiLine),
    End(ReplayEndLine),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayHeader {
    pub schema_version: u32,
    pub session: String,
    pub profile_id: String,
    pub codebook_sha256: String,
    pub lexicon_sha256: String,
    pub source: String,
    pub synthetic: bool,
    #[serde(default)]
    pub caps: Option<SourceCaps>,
    pub start_state: u32,
    pub bpm_milli: u32,
    pub origin_us: u64,
    pub clock: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayMidiLine {
    pub t_us: u64,
    pub seq: u64,
    pub source_id: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayEndLine {
    pub t_us: u64,
    pub seq: u64,
}

#[derive(Debug, Clone)]
pub struct ReplayFixture {
    pub header: ReplayHeader,
    pub events: Vec<TransportEvent>,
    pub end_us: Micros,
    pub source_names: BTreeMap<u16, String>,
    /// Original line-level data for round-trip export and diagnostics.
    pub lines: Vec<ReplayLine>,
}

impl ReplayFixture {
    /// Parse and validate JSONL. Unknown schema versions are explicit errors.
    pub fn from_path(path: &Path) -> Result<Self> {
        let f = std::fs::File::open(path)
            .map_err(|e| Error::Replay(format!("{}: {e}", path.display())))?;
        Self::from_reader(BufReader::new(f))
    }

    pub fn from_reader<R: BufRead>(r: R) -> Result<Self> {
        let mut header: Option<ReplayHeader> = None;
        let mut events = Vec::new();
        let mut end_us = None;
        let mut names = BTreeMap::new();
        let mut lines = Vec::new();
        let mut last_t: BTreeMap<String, u64> = BTreeMap::new();
        let mut last_seq: BTreeMap<String, u64> = BTreeMap::new();
        for (ln, line) in r.lines().enumerate() {
            let line = line.map_err(|e| Error::Replay(format!("line {}: {e}", ln + 1)))?;
            if line.trim().is_empty() {
                continue;
            }
            let parsed: ReplayLine = serde_json::from_str(&line)
                .map_err(|e| Error::Replay(format!("line {}: {e}", ln + 1)))?;
            lines.push(parsed.clone());
            match parsed {
                ReplayLine::Header(h) => {
                    if header.is_some() {
                        return Err(Error::Replay("duplicate header".into()));
                    }
                    if h.schema_version != REPLAY_SCHEMA_VERSION {
                        return Err(Error::Replay(format!(
                            "unsupported replay schema {}",
                            h.schema_version
                        )));
                    }
                    header = Some(h);
                }
                ReplayLine::Midi(m) => {
                    let h = header
                        .as_ref()
                        .ok_or_else(|| Error::Replay("midi before header".into()))?;
                    if end_us.is_some() {
                        return Err(Error::Replay("midi after end marker".into()));
                    }
                    if m.bytes.is_empty() || m.bytes.len() > 3 {
                        return Err(Error::Replay(format!(
                            "line {}: supported MIDI message length 1..3, got {}",
                            ln + 1,
                            m.bytes.len()
                        )));
                    }
                    if m.t_us < h.origin_us {
                        return Err(Error::Replay(format!(
                            "line {}: event before origin",
                            ln + 1
                        )));
                    }
                    if let Some(prev) = last_t.get(&m.source_id) {
                        if m.t_us < *prev {
                            return Err(Error::Replay(format!(
                                "line {}: non-monotonic time for source {}",
                                ln + 1,
                                m.source_id
                            )));
                        }
                    }
                    if let Some(prev) = last_seq.get(&m.source_id) {
                        if m.seq <= *prev {
                            return Err(Error::Replay(format!(
                                "line {}: non-increasing seq for source {}",
                                ln + 1,
                                m.source_id
                            )));
                        }
                    }
                    last_t.insert(m.source_id.clone(), m.t_us);
                    last_seq.insert(m.source_id.clone(), m.seq);
                    let src = source_handle(&mut names, &m.source_id);
                    let msg = parse_bytes(&m.bytes)?;
                    events.push(TransportEvent {
                        t_us: Micros(m.t_us),
                        seq: Sequence(m.seq),
                        source: SourceIdRef(src),
                        message: msg,
                    });
                }
                ReplayLine::End(e) => {
                    if end_us.is_some() {
                        return Err(Error::Replay("duplicate end marker".into()));
                    }
                    end_us = Some(Micros(e.t_us));
                }
            }
        }
        let header = header.ok_or_else(|| Error::Replay("missing header".into()))?;
        let end_us = end_us.ok_or_else(|| Error::Replay("missing end marker".into()))?;
        events.sort_by_key(|e| (e.t_us, e.source.0, e.seq));
        Ok(ReplayFixture {
            header,
            events,
            end_us,
            source_names: names,
            lines,
        })
    }

    pub fn to_jsonl(&self) -> Result<String> {
        let mut s = String::new();
        for l in &self.lines {
            s.push_str(&serde_json::to_string(l)?);
            s.push('\n');
        }
        Ok(s)
    }

    pub fn caps(&self) -> SourceCaps {
        self.header.caps.unwrap_or(SourceCaps {
            hardware_velocity: false,
            pedal: true,
            synthetic: self.header.synthetic,
            finger_observation: false,
            virtual_port: false,
        })
    }
}

fn source_handle(map: &mut BTreeMap<u16, String>, id: &str) -> u16 {
    if let Some((k, _)) = map.iter().find(|(_, v)| v.as_str() == id) {
        return *k;
    }
    let k = map.len() as u16;
    map.insert(k, id.to_owned());
    k
}

/// Parse one bounded raw message. Channel status only; system messages are
/// preserved by SMF readers but are not semantic input.
pub fn parse_bytes(bytes: &[u8]) -> Result<MidiMessage> {
    if bytes.is_empty() {
        return Err(Error::MidiParse("empty message".into()));
    }
    let status = bytes[0];
    pianosteno_model::parse_channel_message(status, &bytes[1..])
}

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
    let mut raw: Vec<(u64, u8, u8, bool)> = Vec::new(); // t, key, vel, is_on
    let mut dropped = 0usize;
    let mut duplicated = 0usize;
    for (ci, cell) in cells.iter().enumerate() {
        let base = ci * slots_per_cell as usize;
        let mut attacks: Vec<(u32, u8)> = cell
            .right
            .iter()
            .enumerate()
            .map(|(slot, p)| (slot as u32, *p))
            .collect();
        attacks.extend(cell.left_attacks.iter().map(|s| (*s as u32, cell.bass)));
        attacks.sort_unstable();
        for (slot, pitch) in attacks {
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
    let mut names = BTreeMap::new();
    names.insert(0u16, "replay1".to_string());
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
    let end_us = Micros(
        events
            .last()
            .map(|e| e.t_us.0 + slot_us)
            .unwrap_or(config.origin_us),
    );
    let header = ReplayHeader {
        schema_version: REPLAY_SCHEMA_VERSION,
        session: config.session.clone(),
        profile_id: config.profile_id.clone(),
        codebook_sha256: config.codebook_sha256.clone(),
        lexicon_sha256: config.lexicon_sha256.clone(),
        source: "generated".into(),
        synthetic: true,
        caps: Some(SourceCaps::replay()),
        start_state: 0,
        bpm_milli: config.bpm as u32 * 1000,
        origin_us: config.origin_us,
        clock: "fixed".into(),
    };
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
    Ok(ReplayFixture {
        header,
        events,
        end_us,
        source_names: names,
        lines,
    })
}

pub fn encode_message_bytes(m: &MidiMessage) -> Result<Vec<u8>> {
    Ok(match m {
        MidiMessage::NoteOn {
            channel,
            key,
            velocity,
        } => {
            vec![0x90 | channel.get(), key.get(), velocity.get()]
        }
        MidiMessage::NoteOff {
            channel,
            key,
            velocity,
        } => {
            vec![0x80 | channel.get(), key.get(), velocity.get()]
        }
        MidiMessage::ControlChange {
            channel,
            controller,
            value,
        } => {
            vec![0xB0 | channel.get(), *controller, *value]
        }
        MidiMessage::ProgramChange { channel, program } => vec![0xC0 | channel.get(), *program],
        MidiMessage::PitchBend { channel, value } => {
            let raw = (*value + 8192) as u16;
            vec![0xE0 | channel.get(), (raw & 0x7F) as u8, (raw >> 7) as u8]
        }
        MidiMessage::Other { status, data } => {
            if *status & 0xF0 == 0xD0 {
                vec![*status, data[0]]
            } else {
                vec![*status, data[0], data[1]]
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixture_is_deterministic_and_well_formed() {
        let cells: Vec<_> = (0..4)
            .map(|_| AuthorizedCell {
                right: vec![60, 64, 67, 64, 60, 64],
                left_attacks: vec![0, 1],
                bass: 48,
            })
            .collect();
        let cfg = ReplayBuildConfig {
            jitter_us: 30_000,
            seed: 7,
            ..Default::default()
        };
        let a = fixture_from_cells(&cells, 6, &cfg).unwrap();
        let b = fixture_from_cells(&cells, 6, &cfg).unwrap();
        assert_eq!(a.events, b.events);
        assert!(a.events.len() > 8);
        assert!(a.events.iter().all(|e| e.t_us.0 >= a.header.origin_us));
    }

    #[test]
    fn jsonl_roundtrip_preserves_events() {
        let cells: Vec<_> = (0..4)
            .map(|_| AuthorizedCell {
                right: vec![60, 64, 67, 64],
                left_attacks: vec![0],
                bass: 48,
            })
            .collect();
        let f = fixture_from_cells(&cells, 4, &ReplayBuildConfig::default()).unwrap();
        let s = f.to_jsonl().unwrap();
        let g = ReplayFixture::from_reader(std::io::Cursor::new(s)).unwrap();
        assert_eq!(f.events.len(), g.events.len());
        assert_eq!(f.end_us, g.end_us);
    }

    #[test]
    fn malformed_replay_is_rejected() {
        let bad = r#"{"kind":"midi","t_us":0,"seq":0,"source_id":"x","bytes":[144,60,64]}"#;
        assert!(ReplayFixture::from_reader(std::io::Cursor::new(bad)).is_err());
        let no_end = r#"{"kind":"header","schema_version":1,"session":"s","profile_id":"p","codebook_sha256":"","lexicon_sha256":"","source":"replay","synthetic":true,"start_state":0,"bpm_milli":72000,"origin_us":0,"clock":"fixed"}"#;
        assert!(ReplayFixture::from_reader(std::io::Cursor::new(no_end)).is_err());
    }
}

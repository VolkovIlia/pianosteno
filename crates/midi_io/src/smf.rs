//! Standard MIDI File read/write. Imported files are *scores*, never evidence
//! of a human performance. Exported files contain only the user's authored
//! notes; no accompaniment is generated.

use crate::queue::TransportEvent;
use midly::num::{u15, u24, u28, u4, u7};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
use pianosteno_model::{
    Channel, Error, Micros, MidiMessage as OurMessage, Pitch, Result, Score, Sequence, SourceIdRef,
    Velocity,
};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct SmfData {
    pub ppq: u16,
    pub events: Vec<TransportEvent>,
    pub end_us: Micros,
    /// Tempo map in microseconds per quarter note, sorted by tick.
    pub tempo_map: Vec<(u64, u32)>,
}

#[derive(Debug, Clone, Copy)]
struct TickMessage {
    tick: u64,
    order: u8,
    line: usize,
    message: Option<OurMessage>,
}

/// Parse an SMF into absolute microseconds and normalized channel messages.
/// System exclusive and meta events are not text input and are ignored here.
pub fn read_smf(path: &Path) -> Result<SmfData> {
    let bytes = std::fs::read(path)?;
    read_smf_bytes(&bytes)
}

pub fn read_smf_bytes(bytes: &[u8]) -> Result<SmfData> {
    let smf = Smf::parse(bytes).map_err(|e| Error::MidiParse(format!("SMF: {e}")))?;
    let ppq = smf_ppq(smf.header.timing)?;
    let mut tempos: Vec<(u64, u32)> = vec![(0, 500_000)];
    let mut messages: Vec<TickMessage> = Vec::new();
    let mut line = 0usize;
    for track in &smf.tracks {
        collect_track(track, &mut tempos, &mut messages, &mut line);
    }
    let tempo_map = normalize_tempos(tempos)?;
    let (events, end_us) = build_events(messages, &tempo_map, ppq)?;
    Ok(SmfData {
        ppq,
        events,
        end_us,
        tempo_map,
    })
}

fn smf_ppq(timing: Timing) -> Result<u16> {
    match timing {
        Timing::Metrical(ppq) => Ok(ppq.as_int()),
        Timing::Timecode(_, _) => Err(Error::Unsupported(
            "SMPTE timecode SMF is not supported by the score importer".into(),
        )),
    }
}

fn collect_track(
    track: &[TrackEvent],
    tempos: &mut Vec<(u64, u32)>,
    messages: &mut Vec<TickMessage>,
    line: &mut usize,
) {
    let mut tick = 0u64;
    for ev in track {
        tick += ev.delta.as_int() as u64;
        match ev.kind {
            TrackEventKind::Meta(MetaMessage::Tempo(t)) => {
                tempos.push((tick, t.as_int()));
            }
            TrackEventKind::Midi { channel, message } => {
                push_tick_message(channel, message, tick, *line, messages);
            }
            _ => {}
        }
        *line += 1;
    }
}

fn push_tick_message(
    channel: u4,
    message: MidiMessage,
    tick: u64,
    line: usize,
    messages: &mut Vec<TickMessage>,
) {
    let Some(m) = convert_message(channel.as_int(), message) else {
        return;
    };
    // Off before on at the same tick; input ordering is
    // preserved by line as a secondary tie-break.
    let order = if matches!(m, OurMessage::NoteOff { .. }) {
        1
    } else {
        2
    };
    messages.push(TickMessage {
        tick,
        order,
        line,
        message: Some(m),
    });
}

fn normalize_tempos(tempos: Vec<(u64, u32)>) -> Result<Vec<(u64, u32)>> {
    let mut sorted = tempos;
    sorted.sort_by_key(|(t, _)| *t);
    // Deduplicate same-tick tempo changes deterministically: last in file wins.
    let mut dedup: Vec<(u64, u32)> = Vec::new();
    for (t, us) in sorted {
        if let Some(last) = dedup.last_mut() {
            if last.0 == t {
                last.1 = us;
                continue;
            }
        }
        if us == 0 {
            return Err(Error::MidiParse("zero tempo event".into()));
        }
        dedup.push((t, us));
    }
    Ok(dedup)
}

fn build_events(
    messages: Vec<TickMessage>,
    tempo_map: &[(u64, u32)],
    ppq: u16,
) -> Result<(Vec<TransportEvent>, Micros)> {
    let mut messages = messages;
    let mut evs: Vec<TransportEvent> = Vec::with_capacity(messages.len());
    let mut seq = 0u64;
    messages.sort_by_key(|m| (m.tick, m.order, m.line));
    let mut end_tick = 0u64;
    for m in messages {
        end_tick = end_tick.max(m.tick);
        let us = tick_to_us(m.tick, tempo_map, ppq as u64)?;
        if let Some(message) = m.message {
            evs.push(TransportEvent {
                t_us: Micros(us),
                seq: Sequence(seq),
                source: SourceIdRef(0),
                message,
            });
            seq += 1;
        }
    }
    let end_us = Micros(tick_to_us(end_tick, tempo_map, ppq as u64)?);
    Ok((evs, end_us))
}

fn convert_message(channel: u8, msg: MidiMessage) -> Option<OurMessage> {
    let ch = Channel::new(channel).ok()?;
    Some(match msg {
        MidiMessage::NoteOn { key, vel } => {
            let key = Pitch::new(key.as_int()).ok()?;
            let vel = Velocity::new(vel.as_int()).ok()?;
            if vel.is_silent() {
                OurMessage::NoteOff {
                    channel: ch,
                    key,
                    velocity: vel,
                }
            } else {
                OurMessage::NoteOn {
                    channel: ch,
                    key,
                    velocity: vel,
                }
            }
        }
        MidiMessage::NoteOff { key, vel } => OurMessage::NoteOff {
            channel: ch,
            key: Pitch::new(key.as_int()).ok()?,
            velocity: Velocity::new(vel.as_int()).ok()?,
        },
        MidiMessage::Controller { controller, value } => OurMessage::ControlChange {
            channel: ch,
            controller: controller.as_int(),
            value: value.as_int(),
        },
        MidiMessage::ProgramChange { program } => OurMessage::ProgramChange {
            channel: ch,
            program: program.as_int(),
        },
        MidiMessage::PitchBend { bend } => OurMessage::PitchBend {
            channel: ch,
            value: bend.0.as_int() as i16 - 8192,
        },
        MidiMessage::Aftertouch { key, vel } => OurMessage::Other {
            status: 0xA0 | channel,
            data: [key.as_int(), vel.as_int()],
        },
        MidiMessage::ChannelAftertouch { vel } => OurMessage::Other {
            status: 0xD0 | channel,
            data: [vel.as_int(), 0],
        },
    })
}

fn tick_to_us(tick: u64, tempos: &[(u64, u32)], ppq: u64) -> Result<u64> {
    let mut last_tick = 0u64;
    let mut acc_us = 0u64;
    let mut us_per_qn = 500_000u64;
    for (t, tempo) in tempos {
        if *t > tick {
            break;
        }
        let delta = t.saturating_sub(last_tick);
        acc_us = acc_us
            .checked_add(delta * us_per_qn / ppq)
            .ok_or_else(|| Error::MidiParse("tempo map overflow".into()))?;
        last_tick = *t;
        us_per_qn = *tempo as u64;
    }
    let delta = tick.saturating_sub(last_tick);
    acc_us
        .checked_add(delta * us_per_qn / ppq)
        .ok_or_else(|| Error::MidiParse("tempo map overflow".into()))
}

/// Write a symbolic score as a single-track SMF. Every note comes from the
/// score; nothing is fabricated.
pub fn write_score_smf(score: &Score, path: &Path) -> Result<()> {
    score.validate_basic()?;
    let ppq: u16 = 480;
    let slot_ticks = slot_ticks(score, ppq)?;
    let mut ev: Vec<(u64, u8, TrackEventKind<'static>)> = Vec::new();
    push_score_header(&mut ev, score);
    for n in &score.notes {
        push_note_events(&mut ev, n, slot_ticks);
    }
    let end_tick = score.total_slots() as u64 * slot_ticks as u64;
    ev.push((end_tick, 3, TrackEventKind::Meta(MetaMessage::EndOfTrack)));
    let track = build_track(ev)?;
    save_smf(ppq, track, path)
}

/// The caller's slots_per_cell is the number of slots in a cell whose
/// beat length is meter.beats.
fn slot_ticks(score: &Score, ppq: u16) -> Result<u32> {
    let slot_ticks = (ppq as u32 * score.meter.beats as u32) / score.slots_per_cell;
    if slot_ticks == 0 {
        return Err(Error::Validation(
            "score slots produce zero-length ticks".into(),
        ));
    }
    Ok(slot_ticks)
}

fn push_score_header(ev: &mut Vec<(u64, u8, TrackEventKind<'static>)>, score: &Score) {
    ev.push((
        0,
        0,
        TrackEventKind::Meta(MetaMessage::Tempo(u24::new(
            (60_000_000u32 / score.bpm.max(1) as u32).min(0xFF_FFFF),
        ))),
    ));
    ev.push((
        0,
        0,
        TrackEventKind::Meta(MetaMessage::TimeSignature(
            score.meter.beats,
            score.meter.beat_type.trailing_zeros() as u8,
            24,
            8,
        )),
    ));
}

fn push_note_events(
    ev: &mut Vec<(u64, u8, TrackEventKind<'static>)>,
    n: &pianosteno_model::ScoreNote,
    slot_ticks: u32,
) {
    let on_tick = n.slot as u64 * slot_ticks as u64;
    let off_tick = n.end_slot() as u64 * slot_ticks as u64;
    let ch: u8 = if n.hand == pianosteno_model::Hand::Left {
        1
    } else {
        0
    };
    let vel: u8 = if n.hand == pianosteno_model::Hand::Left {
        60
    } else {
        74
    };
    ev.push((
        on_tick,
        2,
        TrackEventKind::Midi {
            channel: u4::new(ch),
            message: MidiMessage::NoteOn {
                key: u7::new(n.pitch),
                vel: u7::new(vel),
            },
        },
    ));
    ev.push((
        off_tick.saturating_sub(1).max(on_tick),
        1,
        TrackEventKind::Midi {
            channel: u4::new(ch),
            message: MidiMessage::NoteOff {
                key: u7::new(n.pitch),
                vel: u7::new(0),
            },
        },
    ));
}

fn build_track(
    mut ev: Vec<(u64, u8, TrackEventKind<'static>)>,
) -> Result<Vec<TrackEvent<'static>>> {
    ev.sort_by_key(|(t, order, _)| (*t, *order));
    let mut track: Vec<TrackEvent<'static>> = Vec::with_capacity(ev.len());
    let mut last = 0u64;
    for (t, _, kind) in ev {
        let delta = t.saturating_sub(last);
        if delta > 0x0FFF_FFFF {
            return Err(Error::Validation("SMF delta too large".into()));
        }
        track.push(TrackEvent {
            delta: u28::new(delta as u32),
            kind,
        });
        last = t;
    }
    Ok(track)
}

fn save_smf(ppq: u16, track: Vec<TrackEvent>, path: &Path) -> Result<()> {
    let smf = Smf {
        header: Header::new(Format::SingleTrack, Timing::Metrical(u15::new(ppq))),
        tracks: vec![track],
    };
    let mut out = Vec::new();
    smf.write(&mut out)
        .map_err(|e| Error::Midi(format!("SMF write: {e}")))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out)?;
    Ok(())
}

/// Convert a parsed SMF into replay JSONL lines, preserving normalized events.
pub fn smf_to_replay(data: &SmfData, profile: &str, source: &str) -> crate::replay::ReplayFixture {
    use crate::replay::{
        encode_message_bytes, ReplayEndLine, ReplayHeader, ReplayLine, ReplayMidiLine,
    };
    let mut lines = vec![ReplayLine::Header(ReplayHeader {
        schema_version: crate::replay::REPLAY_SCHEMA_VERSION,
        session: source.into(),
        profile_id: profile.into(),
        codebook_sha256: String::new(),
        lexicon_sha256: String::new(),
        source: "smf".into(),
        source_kind: crate::SourceKind::Smf,
        synthetic: true,
        caps: Some(pianosteno_model::SourceCaps::replay()),
        start_state: 0,
        bpm_milli: 72_000,
        origin_us: 0,
        clock: "fixed".into(),
        timing: pianosteno_model::TimingMode::Strict,
        decode_mode: pianosteno_stenocode::DecodeMode::V1,
        performance: crate::replay::Performance::Idealized,
        generation: 0,
    })];
    let mut names = std::collections::BTreeMap::new();
    names.insert(0u16, "smf1".to_string());
    for e in &data.events {
        if let Ok(bytes) = encode_message_bytes(&e.message) {
            lines.push(ReplayLine::Midi(ReplayMidiLine {
                t_us: e.t_us.0,
                seq: e.seq.0,
                source_id: "smf1".into(),
                bytes,
            }));
        }
    }
    lines.push(ReplayLine::End(ReplayEndLine {
        t_us: data.end_us.0,
        seq: data.events.len() as u64,
    }));
    let header = match &lines[0] {
        ReplayLine::Header(h) => h.clone(),
        _ => unreachable!(),
    };
    let timeline = data
        .events
        .iter()
        .map(|e| (e.t_us, crate::replay::TimelineStep::Midi(*e)))
        .collect();
    crate::replay::ReplayFixture {
        header,
        events: data.events.clone(),
        commands: Vec::new(),
        end_us: data.end_us,
        source_names: names,
        timeline,
        lines,
    }
}

#[cfg(test)]
#[path = "smf_tests.rs"]
mod tests;

//! JSONL replay parser: per-line validation and deterministic event ordering.

use super::{
    ReplayCommand, ReplayCommandLine, ReplayEndLine, ReplayFixture, ReplayHeader, ReplayLine,
    ReplayMidiLine, TimelineStep, REPLAY_SCHEMA_VERSION,
};
use crate::queue::TransportEvent;
use pianosteno_model::{Error, Micros, MidiMessage, Result, Sequence, SourceIdRef};
use std::collections::BTreeMap;
use std::io::BufRead;

pub(crate) fn parse_fixture<R: BufRead>(r: R) -> Result<ReplayFixture> {
    let mut parser = ReplayParser::new();
    for (ln, line) in r.lines().enumerate() {
        let line = line.map_err(|e| Error::Replay(format!("line {}: {e}", ln + 1)))?;
        if line.trim().is_empty() {
            continue;
        }
        let parsed: ReplayLine = serde_json::from_str(&line)
            .map_err(|e| Error::Replay(format!("line {}: {e}", ln + 1)))?;
        parser.push(parsed, ln + 1)?;
    }
    parser.finish()
}

struct ReplayParser {
    header: Option<ReplayHeader>,
    events: Vec<TransportEvent>,
    commands: Vec<(Micros, ReplayCommand)>,
    end_us: Option<Micros>,
    names: BTreeMap<u16, String>,
    lines: Vec<ReplayLine>,
    last_t: BTreeMap<String, u64>,
    last_seq: BTreeMap<String, u64>,
}

impl ReplayParser {
    fn new() -> Self {
        ReplayParser {
            header: None,
            events: Vec::new(),
            commands: Vec::new(),
            end_us: None,
            names: BTreeMap::new(),
            lines: Vec::new(),
            last_t: BTreeMap::new(),
            last_seq: BTreeMap::new(),
        }
    }

    fn push(&mut self, parsed: ReplayLine, ln: usize) -> Result<()> {
        self.lines.push(parsed.clone());
        match parsed {
            ReplayLine::Header(h) => self.push_header(h),
            ReplayLine::Midi(m) => self.push_midi(m, ln),
            ReplayLine::Command(c) => self.push_command(c, ln),
            ReplayLine::End(e) => self.push_end(e),
        }
    }

    fn push_header(&mut self, h: ReplayHeader) -> Result<()> {
        if self.header.is_some() {
            return Err(Error::Replay("duplicate header".into()));
        }
        // Schema 1 predates semantic commands; serde defaults fill the missing
        // v2 fields (strict timing, idealized performance, reference phase).
        if h.schema_version != 1 && h.schema_version != REPLAY_SCHEMA_VERSION {
            return Err(Error::Replay(format!(
                "unsupported replay schema {} (supported 1..={REPLAY_SCHEMA_VERSION})",
                h.schema_version
            )));
        }
        self.header = Some(h);
        Ok(())
    }

    fn push_command(&mut self, c: ReplayCommandLine, ln: usize) -> Result<()> {
        let origin_us = self
            .header
            .as_ref()
            .ok_or_else(|| Error::Replay("command before header".into()))?
            .origin_us;
        if self.end_us.is_some() {
            return Err(Error::Replay("command after end marker".into()));
        }
        if c.t_us < origin_us {
            return Err(Error::Replay(format!("line {ln}: command before origin")));
        }
        let stream = "command".to_string();
        if let Some(prev) = self.last_t.get(&stream) {
            if c.t_us < *prev {
                return Err(Error::Replay(format!(
                    "line {ln}: non-monotonic command time"
                )));
            }
        }
        if let Some(prev) = self.last_seq.get(&stream) {
            if c.seq <= *prev {
                return Err(Error::Replay(format!(
                    "line {ln}: non-increasing command seq"
                )));
            }
        }
        self.last_t.insert(stream.clone(), c.t_us);
        self.last_seq.insert(stream, c.seq);
        self.commands.push((Micros(c.t_us), c.command));
        Ok(())
    }

    fn push_midi(&mut self, m: ReplayMidiLine, ln: usize) -> Result<()> {
        let h = self
            .header
            .as_ref()
            .ok_or_else(|| Error::Replay("midi before header".into()))?;
        if self.end_us.is_some() {
            return Err(Error::Replay("midi after end marker".into()));
        }
        self.validate_midi(&m, h.origin_us, ln)?;
        self.last_t.insert(m.source_id.clone(), m.t_us);
        self.last_seq.insert(m.source_id.clone(), m.seq);
        let src = source_handle(&mut self.names, &m.source_id);
        let msg = parse_bytes(&m.bytes)?;
        self.events.push(TransportEvent {
            t_us: Micros(m.t_us),
            seq: Sequence(m.seq),
            source: SourceIdRef(src),
            message: msg,
        });
        Ok(())
    }

    fn validate_midi(&self, m: &ReplayMidiLine, origin_us: u64, ln: usize) -> Result<()> {
        if m.bytes.is_empty() || m.bytes.len() > 3 {
            return Err(Error::Replay(format!(
                "line {}: supported MIDI message length 1..3, got {}",
                ln,
                m.bytes.len()
            )));
        }
        if m.t_us < origin_us {
            return Err(Error::Replay(format!("line {}: event before origin", ln)));
        }
        if let Some(prev) = self.last_t.get(&m.source_id) {
            if m.t_us < *prev {
                return Err(Error::Replay(format!(
                    "line {}: non-monotonic time for source {}",
                    ln, m.source_id
                )));
            }
        }
        if let Some(prev) = self.last_seq.get(&m.source_id) {
            if m.seq <= *prev {
                return Err(Error::Replay(format!(
                    "line {}: non-increasing seq for source {}",
                    ln, m.source_id
                )));
            }
        }
        Ok(())
    }

    fn push_end(&mut self, e: ReplayEndLine) -> Result<()> {
        if self.end_us.is_some() {
            return Err(Error::Replay("duplicate end marker".into()));
        }
        self.end_us = Some(Micros(e.t_us));
        Ok(())
    }

    fn finish(mut self) -> Result<ReplayFixture> {
        let header = self
            .header
            .ok_or_else(|| Error::Replay("missing header".into()))?;
        let end_us = self
            .end_us
            .ok_or_else(|| Error::Replay("missing end marker".into()))?;
        self.events.sort_by_key(|e| (e.t_us, e.source.0, e.seq));
        // Timeline: stable order by (t_us, seq); a MIDI line sorts before a
        // command at the same tuple, matching the documented contract.
        let mut timeline: Vec<(u64, u64, u8, TimelineStep)> = Vec::new();
        for e in &self.events {
            timeline.push((e.t_us.0, e.seq.0, 0, TimelineStep::Midi(*e)));
        }
        for (i, (t, cmd)) in self.commands.iter().enumerate() {
            timeline.push((t.0, i as u64, 1, TimelineStep::Command(cmd.clone())));
        }
        timeline.sort_by_key(|(t, seq, rank, _)| (*t, *seq, *rank));
        let timeline = timeline
            .into_iter()
            .map(|(t, _, _, step)| (Micros(t), step))
            .collect();
        Ok(ReplayFixture {
            header,
            events: self.events,
            commands: self.commands,
            end_us,
            source_names: self.names,
            timeline,
            lines: self.lines,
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

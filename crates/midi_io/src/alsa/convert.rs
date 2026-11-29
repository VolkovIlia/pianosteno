//! Conversion from raw ALSA sequencer events to normalized MIDI messages.

use super::ffi::{
    SeqEvent, SND_SEQ_EVENT_CHANPRESS, SND_SEQ_EVENT_CLIENT_EXIT, SND_SEQ_EVENT_CLIENT_START,
    SND_SEQ_EVENT_CONTROLLER, SND_SEQ_EVENT_KEYPRESS, SND_SEQ_EVENT_NOTEOFF, SND_SEQ_EVENT_NOTEON,
    SND_SEQ_EVENT_PGMCHANGE, SND_SEQ_EVENT_PITCHBEND, SND_SEQ_EVENT_PORT_EXIT,
    SND_SEQ_EVENT_PORT_START,
};
use pianosteno_model::{Channel, MidiMessage, Pitch, Velocity};

pub(crate) fn convert_event(ev: &SeqEvent) -> Option<MidiMessage> {
    let ch = ev.data[0];
    if ch > 15 {
        return None;
    }
    let channel = Channel::new(ch).ok()?;
    match ev.type_ {
        SND_SEQ_EVENT_NOTEON => convert_note(ev, channel, true),
        SND_SEQ_EVENT_NOTEOFF | SND_SEQ_EVENT_KEYPRESS => convert_note(ev, channel, false),
        SND_SEQ_EVENT_CONTROLLER => convert_controller(ev, channel),
        SND_SEQ_EVENT_PGMCHANGE => Some(MidiMessage::ProgramChange {
            channel,
            program: ev.data[1].min(127),
        }),
        SND_SEQ_EVENT_PITCHBEND => convert_pitch_bend(ev, channel),
        SND_SEQ_EVENT_CHANPRESS => Some(MidiMessage::Other {
            status: 0xD0 | ch,
            data: [ev.data[1].min(127), 0],
        }),
        SND_SEQ_EVENT_CLIENT_START
        | SND_SEQ_EVENT_CLIENT_EXIT
        | SND_SEQ_EVENT_PORT_START
        | SND_SEQ_EVENT_PORT_EXIT => None,
        _ => None,
    }
}

fn convert_note(ev: &SeqEvent, channel: Channel, is_on: bool) -> Option<MidiMessage> {
    let key = Pitch::new(ev.data[1]).ok()?;
    if is_on {
        let velocity = Velocity::new(ev.data[2]).ok()?;
        if velocity.is_silent() {
            Some(MidiMessage::NoteOff {
                channel,
                key,
                velocity,
            })
        } else {
            Some(MidiMessage::NoteOn {
                channel,
                key,
                velocity,
            })
        }
    } else {
        Some(MidiMessage::NoteOff {
            channel,
            key,
            velocity: Velocity::new(ev.data[3].min(127)).unwrap(),
        })
    }
}

fn convert_controller(ev: &SeqEvent, channel: Channel) -> Option<MidiMessage> {
    let param = u32::from_le_bytes(ev.data[4..8].try_into().ok()?);
    let value = i32::from_le_bytes(ev.data[8..12].try_into().ok()?);
    Some(MidiMessage::ControlChange {
        channel,
        controller: param.min(127) as u8,
        value: value.clamp(0, 127) as u8,
    })
}

fn convert_pitch_bend(ev: &SeqEvent, channel: Channel) -> Option<MidiMessage> {
    let value = i32::from_le_bytes(ev.data[8..12].try_into().ok()?);
    Some(MidiMessage::PitchBend {
        channel,
        value: value.clamp(-8192, 8191) as i16,
    })
}

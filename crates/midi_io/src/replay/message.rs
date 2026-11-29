//! Raw MIDI byte encoding for replay lines.

use pianosteno_model::{MidiMessage, Result};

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

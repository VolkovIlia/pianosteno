//! Pure additive synthesizer: deterministic, device-free and allocation-free
//! while rendering.
//!
//! Thirty-two voices mix three partials at 0.72/0.19/0.09 with a 12 ms attack,
//! a decay to 0.25 by 450 ms and a 220 ms release. Velocity scales the voice
//! gain; when full, the oldest voice is stolen.

use crate::sequence::{ScheduledKind, Sequence};
use crate::AudioCommand;
use std::f32::consts::TAU;

pub const SAMPLE_RATE: u32 = 48_000;
pub const BLOCK_FRAMES: usize = 256;
pub const MAX_VOICES: usize = 32;

const ATTACK_FRAMES: u32 = (SAMPLE_RATE / 1000) * 12; // 576
const DECAY_END_FRAMES: u32 = (SAMPLE_RATE / 1000) * 450; // 21 600
const RELEASE_FRAMES: u32 = (SAMPLE_RATE / 1000) * 220; // 10 560
const CLICK_FRAMES: u32 = (SAMPLE_RATE / 1000) * 30; // 1 440
const SUSTAIN_LEVEL: f32 = 0.25;
const PARTIAL_GAINS: [f32; 3] = [0.72, 0.19, 0.09];
const PARTIAL_RATIOS: [f32; 3] = [1.0, 2.0, 3.0];
const DEFAULT_VELOCITY: u8 = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VoiceKind {
    Piano,
    Click,
}

#[derive(Debug, Clone, Copy)]
struct Voice {
    active: bool,
    kind: VoiceKind,
    pitch: u8,
    gain: f32,
    phase: [f32; 3],
    step: [f32; 3],
    age: u32,
    released: Option<u32>,
    release_from: f32,
    attack_from: f32,
    serial: u64,
}

impl Voice {
    const SILENT: Self = Self {
        active: false,
        kind: VoiceKind::Piano,
        pitch: 0,
        gain: 0.0,
        phase: [0.0; 3],
        step: [0.0; 3],
        age: 0,
        released: None,
        release_from: 0.0,
        attack_from: 0.0,
        serial: 0,
    };

    /// Current envelope level. Continuous at retrigger and note-off.
    fn level(&self) -> f32 {
        if let Some(released) = self.released {
            let progress = (released as f32 / RELEASE_FRAMES as f32).min(1.0);
            return (self.release_from * (1.0 - progress)).max(0.0);
        }
        if self.age < ATTACK_FRAMES {
            let progress = self.age as f32 / ATTACK_FRAMES as f32;
            return self.attack_from + (1.0 - self.attack_from) * progress;
        }
        if self.age < DECAY_END_FRAMES {
            let span = (DECAY_END_FRAMES - ATTACK_FRAMES) as f32;
            let progress = (self.age - ATTACK_FRAMES) as f32 / span;
            return 1.0 - (1.0 - SUSTAIN_LEVEL) * progress;
        }
        SUSTAIN_LEVEL
    }

    fn sample(&mut self) -> f32 {
        if !self.active {
            return 0.0;
        }
        let value = match self.kind {
            VoiceKind::Piano => self.piano_sample(),
            VoiceKind::Click => self.click_sample(),
        };
        self.advance();
        value
    }

    fn piano_sample(&mut self) -> f32 {
        let level = self.level();
        let mut sum = 0.0;
        for (index, gain) in PARTIAL_GAINS.iter().enumerate() {
            sum += (TAU * self.phase[index]).sin() * *gain;
            self.phase[index] += self.step[index];
            if self.phase[index] >= 1.0 {
                self.phase[index] -= 1.0;
            }
        }
        sum * level * self.gain
    }

    fn click_sample(&mut self) -> f32 {
        let progress = self.age as f32 / CLICK_FRAMES as f32;
        let envelope = if progress >= 1.0 {
            0.0
        } else {
            (1.0 - progress) * (1.0 - progress)
        };
        let value = (TAU * self.phase[0]).sin() * self.gain * envelope;
        self.phase[0] += self.step[0];
        if self.phase[0] >= 1.0 {
            self.phase[0] -= 1.0;
        }
        value
    }

    fn advance(&mut self) {
        self.age = self.age.saturating_add(1);
        match self.released {
            Some(released) => {
                let next = released.saturating_add(1);
                if next >= RELEASE_FRAMES {
                    self.active = false;
                } else {
                    self.released = Some(next);
                }
            }
            None if self.kind == VoiceKind::Click && self.age >= CLICK_FRAMES => {
                self.active = false;
            }
            None => {}
        }
    }
}

/// Fixed polyphony and a fixed command target; no audio device involved.
#[derive(Debug)]
pub struct Synth {
    voices: [Voice; MAX_VOICES],
    next_serial: u64,
    volume: f32,
    frames: u64,
    sequence: Sequence,
}

impl Default for Synth {
    fn default() -> Self {
        Self::new()
    }
}

impl Synth {
    pub fn new() -> Self {
        Self {
            voices: [Voice::SILENT; MAX_VOICES],
            next_serial: 1,
            volume: 1.0,
            frames: 0,
            sequence: Sequence::default(),
        }
    }

    /// Apply a command immediately. [`AudioCommand::Shutdown`] only silences.
    pub fn handle(&mut self, command: &AudioCommand) {
        match command {
            AudioCommand::NoteOn { pitch, velocity } => self.note_on(*pitch, *velocity),
            AudioCommand::NoteOff { pitch } => self.note_off(*pitch),
            AudioCommand::AllOff => self.all_off(),
            AudioCommand::SetVolume(volume) => self.set_volume(*volume),
            AudioCommand::PlaySequence { slots, slot_us } => {
                self.play_sequence(slots, *slot_us);
            }
            AudioCommand::Click { accent } => self.click(*accent),
            AudioCommand::Shutdown => self.all_off(),
        }
    }

    /// Clamp to 0..=1; a non-finite value mutes instead of poisoning the mix.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|voice| voice.active).count()
    }

    /// True while the pitch is sounding, including its release tail.
    pub fn pitch_active(&self, pitch: u8) -> bool {
        self.voices
            .iter()
            .any(|voice| voice.active && voice.kind == VoiceKind::Piano && voice.pitch == pitch)
    }

    pub fn render(&mut self, out: &mut [f32]) {
        for sample in out {
            *sample = self.next_sample();
        }
    }

    pub fn render_i16(&mut self, out: &mut [i16]) {
        for sample in out {
            *sample = to_i16(self.next_sample());
        }
    }

    fn next_sample(&mut self) -> f32 {
        let now_us = self.frames * 1_000_000 / u64::from(SAMPLE_RATE);
        self.frames += 1;
        self.apply_due(now_us);
        let mut mix = 0.0;
        for voice in &mut self.voices {
            mix += voice.sample();
        }
        mix * self.volume
    }

    fn apply_due(&mut self, now_us: u64) {
        while let Some(kind) = self.sequence.pop_due(now_us) {
            match kind {
                ScheduledKind::On { pitch } => self.note_on(pitch, DEFAULT_VELOCITY),
                ScheduledKind::Off { pitch } => self.note_off(pitch),
            }
        }
    }

    fn note_on(&mut self, pitch: u8, velocity: u8) {
        let gain = f32::from(velocity) / 127.0;
        let step = partial_steps(pitch);
        let serial = self.next_serial;
        self.next_serial += 1;
        if let Some(index) = self.voices.iter().position(|voice| {
            voice.active && voice.kind == VoiceKind::Piano && voice.pitch == pitch
        }) {
            let voice = &mut self.voices[index];
            voice.attack_from = voice.level();
            voice.age = 0;
            voice.released = None;
            voice.gain = gain;
            voice.step = step;
            voice.serial = serial;
            return;
        }
        let index = self.allocate();
        self.voices[index] = Voice {
            active: true,
            kind: VoiceKind::Piano,
            pitch,
            gain,
            phase: [0.0; 3],
            step,
            age: 0,
            released: None,
            release_from: 0.0,
            attack_from: 0.0,
            serial,
        };
    }

    fn note_off(&mut self, pitch: u8) {
        for voice in &mut self.voices {
            if voice.active
                && voice.kind == VoiceKind::Piano
                && voice.pitch == pitch
                && voice.released.is_none()
            {
                let level = voice.level();
                voice.released = Some(0);
                voice.release_from = level;
            }
        }
    }

    fn release_piano(&mut self) {
        for voice in &mut self.voices {
            if voice.active && voice.kind == VoiceKind::Piano && voice.released.is_none() {
                let level = voice.level();
                voice.released = Some(0);
                voice.release_from = level;
            }
        }
    }

    fn all_off(&mut self) {
        self.sequence.clear();
        self.voices.fill(Voice::SILENT);
    }

    fn play_sequence(&mut self, slots: &[Vec<u8>], slot_us: u64) {
        self.release_piano();
        self.sequence.clear();
        if !slots.is_empty() {
            self.sequence = Sequence::build(slots, slot_us);
        }
    }

    fn click(&mut self, accent: bool) {
        let (frequency, gain) = if accent {
            (1_760.0, 0.9)
        } else {
            (1_320.0, 0.55)
        };
        let serial = self.next_serial;
        self.next_serial += 1;
        let index = self.allocate();
        self.voices[index] = Voice {
            active: true,
            kind: VoiceKind::Click,
            pitch: 0,
            gain,
            phase: [0.0; 3],
            step: [frequency / SAMPLE_RATE as f32, 0.0, 0.0],
            age: 0,
            released: None,
            release_from: 0.0,
            attack_from: 0.0,
            serial,
        };
    }

    /// Reuse a silent slot, otherwise steal the voice with the lowest serial.
    fn allocate(&mut self) -> usize {
        if let Some(index) = self.voices.iter().position(|voice| !voice.active) {
            return index;
        }
        let mut oldest = 0;
        let mut oldest_serial = u64::MAX;
        for (index, voice) in self.voices.iter().enumerate() {
            if voice.serial < oldest_serial {
                oldest_serial = voice.serial;
                oldest = index;
            }
        }
        oldest
    }
}

fn partial_steps(pitch: u8) -> [f32; 3] {
    let frequency = 440.0 * 2.0f32.powf((f32::from(pitch) - 69.0) / 12.0);
    let base = frequency / SAMPLE_RATE as f32;
    [
        base * PARTIAL_RATIOS[0],
        base * PARTIAL_RATIOS[1],
        base * PARTIAL_RATIOS[2],
    ]
}

pub(crate) fn to_i16(sample: f32) -> i16 {
    if !sample.is_finite() {
        return 0;
    }
    (sample.clamp(-1.0, 1.0) * 32_767.0).round() as i16
}

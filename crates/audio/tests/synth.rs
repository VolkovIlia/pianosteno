//! Deterministic synthesis tests: no audio device is opened here.

use pianosteno_audio::synth::{BLOCK_FRAMES, MAX_VOICES};
use pianosteno_audio::{AudioCommand, Synth};

fn render_frames(synth: &mut Synth, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames);
    let mut block = [0.0f32; BLOCK_FRAMES];
    let mut left = frames;
    while left > 0 {
        let count = left.min(BLOCK_FRAMES);
        synth.render(&mut block[..count]);
        out.extend_from_slice(&block[..count]);
        left -= count;
    }
    out
}

fn render_ms(synth: &mut Synth, ms: u32) -> Vec<f32> {
    render_frames(synth, (ms as usize * 48_000) / 1000)
}

fn note_on(pitch: u8, velocity: u8) -> AudioCommand {
    AudioCommand::NoteOn { pitch, velocity }
}

#[test]
fn envelope_reaches_zero_after_release() {
    let mut synth = Synth::new();
    synth.handle(&note_on(60, 100));
    let sustained = render_ms(&mut synth, 500);
    assert!(sustained.iter().all(|value| value.is_finite()));

    synth.handle(&AudioCommand::NoteOff { pitch: 60 });
    let tail = render_ms(&mut synth, 400);
    let last_10_ms = &tail[tail.len() - 480..];
    assert!(
        last_10_ms.iter().all(|value| value.abs() < 1.0e-6),
        "release must reach exactly zero"
    );
    assert_eq!(synth.active_voices(), 0);
    assert!(!synth.pitch_active(60));
}

#[test]
fn rendered_signal_is_continuous_and_finite() {
    let mut synth = Synth::new();
    let mut samples = render_ms(&mut synth, 0);

    synth.handle(&note_on(60, 100));
    samples.extend(render_ms(&mut synth, 100));
    synth.handle(&note_on(60, 100)); // retrigger while still audible
    samples.extend(render_ms(&mut synth, 100));
    synth.handle(&AudioCommand::NoteOff { pitch: 60 });
    samples.extend(render_ms(&mut synth, 300));

    assert!(samples.iter().all(|value| value.is_finite()));
    let max_step = samples
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(
        max_step < 0.1,
        "sample-to-sample jump of {max_step} indicates a discontinuity"
    );
}

#[test]
fn voice_stealing_keeps_at_most_32_active() {
    let mut synth = Synth::new();
    for pitch in 0..40u8 {
        synth.handle(&note_on(pitch, 90));
        assert!(synth.active_voices() <= MAX_VOICES);
    }
    render_ms(&mut synth, 10);
    assert_eq!(synth.active_voices(), MAX_VOICES);
    assert!(!synth.pitch_active(0), "oldest voice must be stolen first");
    assert!(synth.pitch_active(39));
}

#[test]
fn note_off_silences_that_pitch_only() {
    let mut synth = Synth::new();
    synth.handle(&note_on(60, 100));
    synth.handle(&note_on(64, 100));
    render_ms(&mut synth, 100);

    synth.handle(&AudioCommand::NoteOff { pitch: 60 });
    let tail = render_ms(&mut synth, 300);

    assert!(!synth.pitch_active(60));
    assert!(synth.pitch_active(64));
    assert_eq!(synth.active_voices(), 1);
    let last_10_ms = &tail[tail.len() - 480..];
    assert!(last_10_ms.iter().all(|value| value.abs() > 0.0));
}

#[test]
fn volume_is_clamped_to_unit_range() {
    let mut synth = Synth::new();
    synth.set_volume(-2.0);
    assert_eq!(synth.volume(), 0.0);
    synth.set_volume(7.5);
    assert_eq!(synth.volume(), 1.0);
    synth.set_volume(f32::NAN);
    assert_eq!(synth.volume(), 0.0);
    synth.set_volume(0.4);
    assert_eq!(synth.volume(), 0.4);
}

#[test]
fn play_sequence_triggers_slots_in_order() {
    let mut synth = Synth::new();
    synth.handle(&AudioCommand::PlaySequence {
        slots: vec![vec![60], vec![64], vec![67]],
        slot_us: 100_000,
    });

    render_ms(&mut synth, 10);
    assert!(synth.pitch_active(60));
    assert!(!synth.pitch_active(64));
    assert!(!synth.pitch_active(67));

    render_ms(&mut synth, 100);
    assert!(synth.pitch_active(64));
    assert!(!synth.pitch_active(67));

    render_ms(&mut synth, 100);
    assert!(synth.pitch_active(67));
}

#[test]
fn all_off_silences_immediately() {
    let mut synth = Synth::new();
    synth.handle(&note_on(60, 120));
    synth.handle(&AudioCommand::Click { accent: true });
    render_ms(&mut synth, 50);
    synth.handle(&AudioCommand::AllOff);

    let block = render_frames(&mut synth, BLOCK_FRAMES);
    assert!(block.iter().all(|value| *value == 0.0));
    assert_eq!(synth.active_voices(), 0);
}

#[test]
fn click_is_a_short_tick() {
    let mut synth = Synth::new();
    synth.handle(&AudioCommand::Click { accent: false });
    let audible = render_ms(&mut synth, 20);
    assert!(
        audible.iter().any(|value| value.abs() > 0.01),
        "click must be audible"
    );
    render_ms(&mut synth, 20);
    assert_eq!(synth.active_voices(), 0, "click must end after ~30 ms");
}

#[test]
fn i16_conversion_is_bounded() {
    let mut synth = Synth::new();
    for pitch in 48..80u8 {
        synth.handle(&note_on(pitch, 127));
    }
    synth.handle(&AudioCommand::Click { accent: true });

    let mut block = [0i16; BLOCK_FRAMES];
    let mut peak = 0i16;
    for _ in 0..200 {
        synth.render_i16(&mut block);
        for value in block {
            peak = peak.max(value);
        }
    }
    assert!(peak > 20_000, "loud chords must reach a large amplitude");
    assert!(block.iter().all(|value| *value > -32_768));
}

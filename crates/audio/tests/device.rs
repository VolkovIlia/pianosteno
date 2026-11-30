//! Device probe. Ignored by default because it needs a live PulseAudio or
//! PipeWire server and a working playback sink. Run with
//! `cargo test -p pianosteno-audio --test device -- --ignored --nocapture`
//! to produce `reports/uiux/audio-pulse.log`.

use pianosteno_audio::{AudioCommand, AudioHandle, AudioStatus};
use std::thread::sleep;
use std::time::Duration;

#[test]
#[ignore = "requires a live PulseAudio/PipeWire server and playback device"]
fn opens_device_plays_c4_and_reports_real_status() {
    let handle = AudioHandle::start();
    let status = handle.status();
    println!("AudioStatus: {status:?}");

    match status {
        AudioStatus::Ready { backend } => {
            println!("backend: {backend}");
            assert!(handle.send(AudioCommand::SetVolume(0.8)));
            assert!(handle.send(AudioCommand::NoteOn {
                pitch: 60,
                velocity: 100,
            }));
            sleep(Duration::from_millis(200));
            assert!(handle.send(AudioCommand::AllOff));
            sleep(Duration::from_millis(250));
            println!("played C4 for 200 ms; status: {:?}", handle.status());
        }
        AudioStatus::Unavailable { reason } => {
            panic!("PulseAudio is unavailable: {reason}");
        }
        AudioStatus::Stopped => panic!("audio thread stopped before reporting status"),
    }
}

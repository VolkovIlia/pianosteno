//! Probe: open the real audio backend, play a 200 ms C4, print the status.
//!
//! `cargo run -p pianosteno-audio --example pulse_probe`
//! The status is printed as reported; an unavailable backend is not an error.

use pianosteno_audio::{AudioCommand, AudioHandle, AudioStatus};
use std::thread::sleep;
use std::time::Duration;

fn main() {
    let handle = AudioHandle::start();
    let status = handle.status();
    println!("AudioStatus: {status:?}");

    match status {
        AudioStatus::Ready { ref backend } => {
            println!("backend: {backend}");
            println!(
                "volume accepted: {}",
                handle.send(AudioCommand::SetVolume(0.8))
            );
            let on = handle.send(AudioCommand::NoteOn {
                pitch: 60,
                velocity: 100,
            });
            println!("C4 note accepted: {on}");
            sleep(Duration::from_millis(200));
            let off = handle.send(AudioCommand::AllOff);
            println!("all-off accepted: {off}");
            sleep(Duration::from_millis(250));
            println!("final status: {:?}", handle.status());
        }
        AudioStatus::Unavailable { ref reason } => {
            println!("backend unavailable, no sound attempted: {reason}");
        }
        AudioStatus::Stopped => println!("backend stopped before reporting"),
    }
}

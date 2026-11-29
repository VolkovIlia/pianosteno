//! PianoSteno command line: deterministic encode/decode/replay, device
//! diagnostics, compilation and independent validation.

mod args;
mod decode;
mod dispatch;
mod encode;
mod listen;
mod monitor;
mod util;
mod verify;

use std::process::ExitCode;

fn main() -> ExitCode {
    match dispatch::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

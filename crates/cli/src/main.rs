//! PianoSteno command line: deterministic encode/decode/replay, device
//! diagnostics, compilation and independent validation.

use std::process::ExitCode;

fn main() -> ExitCode {
    match pianosteno_cli::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

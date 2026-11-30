//! PianoSteno command line library: every subcommand is reachable from tests.
//!
//! The binary is a thin wrapper; keeping the commands here lets the replay
//! round-trip tests drive the exact production path.

pub mod args;
pub mod decode;
pub mod dispatch;
pub mod encode;
pub mod listen;
pub mod monitor;
pub mod util;
pub mod verify;

/// Parse argv and run one command.
pub fn run() -> Result<(), String> {
    dispatch::run()
}

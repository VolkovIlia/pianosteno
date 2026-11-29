//! ALSA sequencer access through `libasound.so.2` loaded at runtime.
//!
//! Fedora does not install `alsa-lib-devel` by default, but the runtime library
//! and `/dev/snd/seq` are present. Using `dlopen` keeps the workspace buildable
//! without root or a global header install, and still gives VMPK/FP-10 a real
//! ALSA sequencer path. This is not a virtual audio synth and does not echo
//! events back to the instrument.

#![cfg(target_os = "linux")]

mod convert;
mod ffi;
mod ports;
mod session;

pub use ffi::{availability, SeqEvent};
pub use ports::{list_ports, AlsaPort};
pub use session::{open_input, AlsaSession};

#[cfg(test)]
pub(crate) use convert::convert_event;
#[cfg(test)]
pub(crate) use ffi::*;

#[cfg(test)]
#[path = "../alsa_tests.rs"]
mod tests;

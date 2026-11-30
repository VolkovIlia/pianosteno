//! Deterministic realtime engine: transport events -> quantized cells ->
//! carried digits -> prefix decoder -> semantic text effects.
//!
//! The engine never applies text itself; it emits `Text` effects for the editor
//! journal. Undo therefore cannot rewind notes. Rejection never guesses or
//! autocorrects: it enters `Recovery` and preserves already committed text.

mod attack;
mod cell;
mod decode;
mod engine;
mod events;
mod misc;
mod score;
mod session;
mod state;
mod text;

use crate::cell::CollectingCell;
use pianosteno_carrier::Carrier;
use pianosteno_model::{Lifecycle, Micros, SourceCaps};
use pianosteno_stenocode::{Codec, Decoder};
use std::sync::Arc;

pub use events::{authorized_cells, events_for_cells};
pub use misc::{max_bridge_cells, phase_label};
pub use score::{cells_for_digits, hints_from_codec, score_for_cells, score_for_digits};
pub use session::{RuntimeMetrics, SessionCommand, SessionRuntime};
pub use state::{
    CellObservation, EngineConfig, EngineEffect, EngineSnapshot, EngineState, ObservedAttack,
    RejectReason,
};
pub use text::{apply_simple, effects_to_text};

pub struct Engine {
    config: EngineConfig,
    carrier: Carrier,
    decoder: Decoder<'static>,
    codec: Arc<Codec>,
    checkpoint: Option<Decoder<'static>>,
    checkpoint_cell: Option<u64>,
    state: EngineState,
    lifecycle: Lifecycle,
    origin_us: Micros,
    slot_us: u64,
    cell_index: u64,
    collecting: Option<CollectingCell>,
    recovery: Option<RejectReason>,
    accepted_cells: u64,
    rejected_cells: u64,
    text_actions: u64,
    caps: SourceCaps,
    pending_count_in: bool,
}

#[cfg(test)]
mod tests;

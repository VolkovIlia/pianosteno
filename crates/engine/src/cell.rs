//! A cell under construction before it is recognized as a digit.

use pianosteno_model::{GestureSignature, Micros, Pitch, QuantizedOnset, Slot};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub(crate) struct CollectingCell {
    pub(crate) index: u64,
    pub(crate) origin_us: Micros,
    pub(crate) onsets: BTreeMap<(u32, u8), u32>,
}

impl CollectingCell {
    pub(crate) fn new(index: u64, origin_us: Micros) -> Self {
        Self {
            index,
            origin_us,
            onsets: BTreeMap::new(),
        }
    }

    pub(crate) fn signature(&self) -> GestureSignature {
        GestureSignature::new(
            self.onsets
                .keys()
                .map(|(slot, pitch)| QuantizedOnset {
                    slot: Slot(*slot),
                    pitch: Pitch::new(*pitch).expect("MIDI pitch validated on input"),
                })
                .collect(),
        )
    }

    pub(crate) fn observed(&self) -> String {
        self.onsets
            .iter()
            .map(|((s, p), n)| format!("{s}:{p}x{n}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

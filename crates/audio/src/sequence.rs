//! Deterministic scheduling for [`crate::AudioCommand::PlaySequence`].
//!
//! Events are computed once when the command arrives; rendering only pops due
//! events, so no allocation happens per sample.

/// A sequence note sounds for 85% of its slot, leaving a gap before the next.
pub const NOTE_ON_FRACTION_PERCENT: u64 = 85;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduledKind {
    On { pitch: u8 },
    Off { pitch: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledEvent {
    pub at_us: u64,
    pub kind: ScheduledKind,
}

#[derive(Debug, Default)]
pub struct Sequence {
    events: Vec<ScheduledEvent>,
    next: usize,
}

impl Sequence {
    pub fn build(slots: &[Vec<u8>], slot_us: u64) -> Self {
        let slot_us = slot_us.max(1);
        let mut events = Vec::new();
        for (index, slot) in slots.iter().enumerate() {
            let on_us = index as u64 * slot_us;
            let off_us = on_us + slot_us * NOTE_ON_FRACTION_PERCENT / 100;
            for &pitch in slot {
                events.push(ScheduledEvent {
                    at_us: on_us,
                    kind: ScheduledKind::On { pitch },
                });
                events.push(ScheduledEvent {
                    at_us: off_us,
                    kind: ScheduledKind::Off { pitch },
                });
            }
        }
        events.sort_by_key(|event| event.at_us);
        Self { events, next: 0 }
    }

    pub fn clear(&mut self) {
        self.events.clear();
        self.next = 0;
    }

    /// Pop the next event whose time has come, if any.
    pub fn pop_due(&mut self, now_us: u64) -> Option<ScheduledKind> {
        let event = *self.events.get(self.next)?;
        if event.at_us > now_us {
            return None;
        }
        self.next += 1;
        Some(event.kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(events: &[ScheduledEvent], on: bool) -> Vec<u64> {
        events
            .iter()
            .filter(|event| matches!(event.kind, ScheduledKind::On { .. }) == on)
            .map(|event| event.at_us)
            .collect()
    }

    #[test]
    fn slots_schedule_onsets_and_offsets_at_expected_times() {
        let slots = vec![vec![60], vec![64, 67], vec![72]];
        let sequence = Sequence::build(&slots, 100_000);
        assert_eq!(
            times(&sequence.events, true),
            [0, 100_000, 100_000, 200_000]
        );
        assert_eq!(
            times(&sequence.events, false),
            [85_000, 185_000, 185_000, 285_000]
        );
    }

    #[test]
    fn pop_due_waits_for_event_time() {
        let mut sequence = Sequence::build(&[vec![60]], 100_000);
        assert_eq!(sequence.pop_due(0), Some(ScheduledKind::On { pitch: 60 }));
        assert_eq!(sequence.pop_due(84_999), None);
        assert_eq!(
            sequence.pop_due(85_000),
            Some(ScheduledKind::Off { pitch: 60 })
        );
        assert_eq!(sequence.pop_due(u64::MAX), None);
    }

    #[test]
    fn slots_without_pitches_schedule_nothing() {
        let mut sequence = Sequence::build(&[vec![], vec![]], 100_000);
        assert_eq!(sequence.pop_due(u64::MAX), None);
    }
}

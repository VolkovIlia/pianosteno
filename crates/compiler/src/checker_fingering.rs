//! Fingering certificate checks.

use super::CheckReport;
use crate::bundle::DictionaryBundle;
use pianosteno_model::RuleSeverity;
use std::collections::BTreeSet;

pub(super) fn verify_fingering(b: &DictionaryBundle, r: &mut CheckReport) {
    r.mark("fingering");
    if b.fingering.steps.is_empty() {
        r.add("fingering", "empty fingering certificate");
        return;
    }
    if !b.fingering.unknown_finger_observation {
        r.add(
            "fingering",
            "certificate claims actual finger observation; MIDI cannot provide it",
        );
    }
    r.counts.fingerprint_steps = b.fingering.steps.len();
    for (i, s) in b.fingering.steps.iter().enumerate() {
        if s.fingers.len() != s.pitches.len() || s.pitches.is_empty() {
            r.add("fingering", format!("step {i} finger/pitch cardinality"));
            continue;
        }
        let set: BTreeSet<u8> = s.fingers.iter().copied().collect();
        if set.len() != s.fingers.len() || s.fingers.iter().any(|f| !(1..=5).contains(f)) {
            r.add(
                "fingering",
                format!("step {i} fingers not injective in 1..=5"),
            );
        }
        let ordered = match s.hand {
            pianosteno_model::Hand::Right => s.fingers.windows(2).all(|w| w[0] < w[1]),
            pianosteno_model::Hand::Left => s.fingers.windows(2).all(|w| w[0] > w[1]),
        };
        if !ordered {
            r.add(
                "fingering",
                format!("step {i} violates monotone hand order"),
            );
        }
    }
    if b.fingering.profile_id != b.profile_id {
        r.add(
            "fingering",
            format!(
                "fingerprint profile {} does not match {}",
                b.fingering.profile_id, b.profile_id
            ),
        );
    }
    let _ = RuleSeverity::Hard; // keep the shared severity vocabulary linked
}

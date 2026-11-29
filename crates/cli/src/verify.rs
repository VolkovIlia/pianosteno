//! Carrier and harmony verification commands.

use crate::encode::kind;
use pianosteno_carrier::{Carrier, CarrierKind};
use serde_json::json;

pub fn verify_harmony() -> Result<(), String> {
    use pianosteno_harmony::{
        reference_satb, validate_progression, validate_satb_progression, HarmonyProfile,
    };
    use pianosteno_model::HarmonicFunction;
    let profile = HarmonyProfile::c_major_reference();
    let satb = validate_satb_progression(&reference_satb(), &profile).map_err(|e| e.to_string())?;
    let progression = validate_progression(
        &[
            HarmonicFunction::Tonic,
            HarmonicFunction::Subdominant,
            HarmonicFunction::Dominant,
            HarmonicFunction::TonicClose,
        ],
        false,
    );
    let ok = satb.accepted() && progression.accepted();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "valid": ok,
            "reference_satb": satb,
            "reference_phase_progression": progression,
            "qualification": "finite symbolic rules H-01..H-09; not a universal harmony theory and not human review"
        }))
        .unwrap()
    );
    if ok {
        Ok(())
    } else {
        Err("harmony validation failed".into())
    }
}

pub fn verify_profile(profile: &str) -> Result<(), String> {
    let kind = kind(profile)?;
    let c = Carrier::new(kind);
    let v = c.verify().map_err(|e| e.to_string())?;
    let m = c.mutation_audit().map_err(|e| e.to_string())?;
    let expected = match kind {
        CarrierKind::P2 => (192, 1024, 416, 22528, 36192, 96),
        CarrierKind::R3 => (320, 1024, 544, 33792, 47328, 0),
    };
    let ok = (
        v.internal_steps,
        v.adjacent_cell_pairs,
        m.rejected_single_note_deletions,
        m.rejected_single_note_insertions,
        m.rejected_same_slot_pitch_substitutions,
        m.undetected_single_note_slot_shifts,
    ) == expected;
    let out = json!({
        "valid": ok,
        "carrier": kind.to_string(),
        "verification": v,
        "mutations": m,
        "expected": {
            "internal_steps": expected.0,
            "adjacent_cell_pairs": expected.1,
            "rejected_deletions": expected.2,
            "rejected_insertions": expected.3,
            "rejected_substitutions": expected.4,
            "known_undetected_slot_shifts": expected.5,
        },
        "qualification": "symbolic carrier graph and declared mutation model only; no hardware or human performance"
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
    if ok {
        Ok(())
    } else {
        Err("carrier verification counts do not match the reference experiment".into())
    }
}

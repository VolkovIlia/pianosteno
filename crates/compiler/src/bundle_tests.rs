use super::*;
use crate::corpus::{Document, Manifest};
use pianosteno_stenocode::FrequencyRow;
use std::collections::BTreeMap;

fn tiny_corpus() -> Corpus {
    let manifest = Manifest {
        schema_version: 1,
        sources: vec![],
        frequency_file: String::new(),
        text_manifest: String::new(),
        train_documents: vec!["t1".into()],
        heldout_documents: vec!["h1".into()],
        note: "test".into(),
    };
    let mut docs = BTreeMap::new();
    for (id, text) in [
        ("t1", "я не знаю что это привет мир"),
        ("h1", "привет мир я знаю"),
    ] {
        docs.insert(
            id.into(),
            Document {
                id: id.into(),
                title: id.into(),
                text: text.into(),
                source_id: "test".into(),
                sha256: String::new(),
            },
        );
    }
    let freq = vec![
        FrequencyRow {
            word: "я".into(),
            count: 10,
        },
        FrequencyRow {
            word: "не".into(),
            count: 9,
        },
        FrequencyRow {
            word: "знаю".into(),
            count: 8,
        },
    ];
    Corpus::from_parts(manifest, freq, docs).unwrap()
}

#[test]
fn bundle_is_deterministic_and_hashed() {
    let c = tiny_corpus();
    let a = DictionaryBundle::build(&c, Policy::Benefit, 42, 0, 72).unwrap();
    let b = DictionaryBundle::build(&c, Policy::Benefit, 42, 0, 72).unwrap();
    assert_eq!(a.hash, b.hash);
    a.validate_hash().unwrap();
    let bytes = serde_json::to_vec(&a).unwrap();
    let back: DictionaryBundle = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(a.schema_version, back.schema_version);
    assert_eq!(a.profile_id, back.profile_id);
    assert_eq!(a.carrier, back.carrier);
    assert_eq!(a.seed, back.seed);
    assert_eq!(a.policy, back.policy);
    assert_eq!(a.lexicon, back.lexicon);
    assert_eq!(a.cells, back.cells);
    assert_eq!(a.mutation_audit, back.mutation_audit);
    // Exact f64 equality after JSON round-trip is not guaranteed at the
    // last ulp; the canonical hash rounds measured floats to 1e-6.
    assert_eq!(a.manifest_hash, back.manifest_hash);
    assert_eq!(a.note, back.note);
    assert_eq!(a.hash, back.hash);
    back.validate_hash().unwrap();
    assert!(!a.fingering.steps.is_empty());
    assert!(a.mutation_audit.undetected_single_note_slot_shifts == 0);
}

use super::*;
use crate::bundle::DictionaryBundle;
use crate::corpus::{Corpus, Document, Manifest};
use crate::dictionary::Policy;
use pianosteno_model::TokenKind;
use pianosteno_stenocode::FrequencyRow;
use std::collections::BTreeMap;

fn corpus() -> Corpus {
    let manifest = Manifest {
        schema_version: 1,
        sources: vec![],
        frequency_file: String::new(),
        text_manifest: String::new(),
        train_documents: vec!["t".into()],
        heldout_documents: vec!["h".into()],
        note: "test".into(),
    };
    let mut docs = BTreeMap::new();
    for (id, text) in [("t", "я не знаю привет мир"), ("h", "привет мир")]
    {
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
    Corpus::from_parts(
        manifest,
        vec![FrequencyRow {
            word: "я".into(),
            count: 5,
        }],
        docs,
    )
    .unwrap()
}

#[test]
fn independent_checker_accepts_valid_bundle() {
    let b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
    let r = verify_bundle(&b);
    assert!(r.valid, "{:?}", r.violations);
    assert_eq!(r.counts.rejected_deletions, 544);
    assert_eq!(r.counts.undetected_shifts, 0);
}

#[test]
fn checker_rejects_tampered_cell() {
    let mut b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
    b.cells[0].right[0] = 61;
    let r = verify_bundle(&b);
    assert!(!r.valid);
}

#[test]
fn checker_rejects_code_with_wrong_length() {
    let mut b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
    b.lexicon.entries.push(pianosteno_stenocode::LexiconEntry {
        outline_id: "bad".into(),
        code: "8123".into(),
        literal: "x".into(),
        kind: TokenKind::Word,
        level: 0,
        source_id: "t".into(),
        locked: false,
        aliases: vec![],
    });
    let r = verify_bundle(&b);
    assert!(!r.valid);
}

/// Recompute the canonical hash after a mutation, so the independent checker —
/// not the hash — has to reject it.
fn rehash(b: &mut DictionaryBundle) {
    b.hash = b.recompute_hash().expect("rehash");
}

#[test]
fn checker_rejects_forged_edge_finger() {
    let mut b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
    b.fingering.edges[0].transitions[0].to_fingers[0] = 5;
    rehash(&mut b);
    let r = verify_bundle(&b);
    assert!(!r.valid, "forged edge finger accepted");
    assert!(r.violations.iter().any(|v| v.check == "fingering"));
}

#[test]
fn checker_rejects_forged_edge_timing() {
    let mut b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
    b.fingering.edges[1].transitions[0].required_ms += 1.0;
    rehash(&mut b);
    let r = verify_bundle(&b);
    assert!(!r.valid, "forged edge timing accepted");
}

#[test]
fn checker_rejects_missing_and_duplicated_edges() {
    let mut missing = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
    missing.fingering.edges.pop();
    rehash(&mut missing);
    assert!(!verify_bundle(&missing).valid, "missing edge accepted");

    let mut duplicated = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
    let first = duplicated.fingering.edges[0].clone();
    duplicated.fingering.edges.push(first);
    rehash(&mut duplicated);
    assert!(
        !verify_bundle(&duplicated).valid,
        "duplicated edge accepted"
    );
}

#[test]
fn checker_rejects_wrong_certified_tempo() {
    let mut b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
    b.fingering.certified_bpm = 60;
    rehash(&mut b);
    let r = verify_bundle(&b);
    assert!(!r.valid, "certificate at the wrong tempo accepted");
}

#[test]
fn checker_rejects_a_substituted_hand_profile() {
    let mut b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
    b.fingering.profile.prepare_ms += 10.0;
    rehash(&mut b);
    let r = verify_bundle(&b);
    assert!(!r.valid, "substituted hand profile accepted");
}

#[test]
fn schema_one_bundles_are_rejected_with_a_clear_message() {
    let mut b = DictionaryBundle::build(&corpus(), Policy::Benefit, 1, 0, 72).unwrap();
    b.schema_version = 1;
    rehash(&mut b);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.json");
    std::fs::write(&path, serde_json::to_vec(&b).unwrap()).unwrap();
    let err = DictionaryBundle::read(&path).unwrap_err().to_string();
    assert!(err.contains("schema 1 is obsolete"), "{err}");
}

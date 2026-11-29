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

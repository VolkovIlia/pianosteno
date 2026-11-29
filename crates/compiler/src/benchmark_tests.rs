use super::*;
use crate::dictionary::{build, Policy};
use std::collections::BTreeMap;

fn doc(id: &str, text: &str) -> Document {
    Document {
        id: id.into(),
        title: id.into(),
        text: text.into(),
        source_id: "test".into(),
        sha256: String::new(),
    }
}

#[test]
fn evaluation_is_deterministic_and_coverage_bounded() {
    let mut words = BTreeMap::new();
    for (i, w) in ["я", "не", "знаю", "привет", "мир"].iter().enumerate() {
        words.insert((*w).into(), 100 - i as u64);
    }
    let b = build(crate::dictionary::BuildRequest {
        words: &words,
        bigrams: &BTreeMap::new(),
        policy: Policy::Benefit,
        seed: 1,
        version: "test",
        source_id: "test",
        iterations: 0,
    })
    .unwrap();
    let d = doc("d1", "я не знаю привет мир");
    let a = evaluate(&b.lexicon, &[&d], &[&d], 72, 3, 10).unwrap();
    let c = evaluate(&b.lexicon, &[&d], &[&d], 72, 3, 10).unwrap();
    assert_eq!(a, c);
    assert!(a.aggregate_heldout.coverage > 0.9);
}

#[test]
fn literal_baseline_is_larger_than_optimized() {
    let mut words = BTreeMap::new();
    for (i, w) in ["я", "не", "знаю", "привет", "мир"].iter().enumerate() {
        words.insert((*w).into(), 100 - i as u64);
    }
    let b = build(crate::dictionary::BuildRequest {
        words: &words,
        bigrams: &BTreeMap::new(),
        policy: Policy::Benefit,
        seed: 1,
        version: "test",
        source_id: "test",
        iterations: 0,
    })
    .unwrap();
    let lit = crate::dictionary::literal_only_lexicon("lit").unwrap();
    let d = doc("d1", "привет мир ".repeat(20).as_str());
    let opt = evaluate(&b.lexicon, &[&d], &[&d], 72, 3, 10).unwrap();
    let base = evaluate(&lit, &[&d], &[&d], 72, 3, 10).unwrap();
    assert!(opt.aggregate_heldout.dictionary_cells < base.aggregate_heldout.dictionary_cells);
}

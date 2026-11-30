use super::*;
use crate::dictionary::{build, Policy};
use pianosteno_stenocode::Codec;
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
    let a = evaluate(&b.lexicon, &[&d], &[&d], 72, 3, "document", "test").unwrap();
    let c = evaluate(&b.lexicon, &[&d], &[&d], 72, 3, "document", "test").unwrap();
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
    let opt = evaluate(&b.lexicon, &[&d], &[&d], 72, 3, "document", "test").unwrap();
    let base = evaluate(&lit, &[&d], &[&d], 72, 3, "document", "test").unwrap();
    assert!(opt.aggregate_heldout.payload_cells < base.aggregate_heldout.payload_cells);
}

#[test]
fn metrics_are_independently_recomputable_from_the_text() {
    // Two hand-written documents; every number must equal a fresh encode.
    let mut words = BTreeMap::new();
    for (i, w) in ["я", "не", "знаю", "привет", "мир"].iter().enumerate() {
        words.insert((*w).into(), 100 - i as u64);
    }
    let b = build(crate::dictionary::BuildRequest {
        words: &words,
        bigrams: &BTreeMap::new(),
        policy: Policy::Benefit,
        seed: 7,
        version: "test",
        source_id: "test",
        iterations: 0,
    })
    .unwrap();
    let codec = Codec::new(b.lexicon.clone()).unwrap();
    let docs = [doc("d1", "я не знаю."), doc("d2", "Привет, мир! 2026")];
    let refs: Vec<&Document> = docs.iter().collect();
    let report = evaluate(&b.lexicon, &refs[..1], &refs, 72, 3, "document", "test").unwrap();
    validate_metrics(&report).expect("report is self-consistent");

    for (m, d) in report.heldout.iter().zip(docs.iter()) {
        let (body, end) = codec.encode_parts(&d.text).unwrap();
        assert_eq!(m.payload_cells, body.chars().count() as u64, "{}", d.id);
        assert_eq!(m.end_cells, end.chars().count() as u64, "{}", d.id);
        assert_eq!(m.exact_cells, (body.len() + end.len()) as u64, "{}", d.id);
        assert!(m.roundtrip_ok);
        assert!(m.error.is_none());
        assert_eq!(
            m.literal_payload_cells,
            codec.literal_payload_cells(&d.text).unwrap()
        );
        assert_eq!(m.beats, m.exact_cells as f64 * 3.0);
        assert_eq!(
            codec
                .decode_production_text(&format!("{body}{end}"))
                .unwrap(),
            d.text
        );
    }

    // A document that cannot round-trip must make the report invalid.
    let mut broken = report.clone();
    broken.heldout[0].roundtrip_ok = false;
    assert!(validate_metrics(&broken).is_err());
    let mut bad_cells = report.clone();
    bad_cells.heldout[0].exact_cells += 1;
    assert!(validate_metrics(&bad_cells).is_err());
}

#[test]
fn heldout_authors_and_split_are_visible() {
    let mut words = BTreeMap::new();
    words.insert("я".to_string(), 100u64);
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
    let mut d = doc("d1", "я");
    d.source_id = "dostoevsky".into();
    let report = evaluate(&b.lexicon, &[&d], &[&d], 72, 3, "document", "data/texts").unwrap();
    assert_eq!(report.split_kind, "document");
    assert_eq!(report.data_provenance, "data/texts");
    assert!(report.heldout_authors.contains("dostoevsky"));
    assert!(report.disjoint_genre_author_split.starts_with("NOT_RUN"));
}

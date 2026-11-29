use super::*;

#[test]
fn tokenizer_preserves_case_and_hyphen() {
    assert_eq!(
        tokenize_words("Привет, мир-друг! Ёж 123"),
        vec!["Привет", "мир-друг", "Ёж"]
    );
}

#[test]
fn split_rejects_missing_reference() {
    let m = Manifest {
        schema_version: 1,
        sources: vec![],
        frequency_file: "x".into(),
        text_manifest: "y".into(),
        train_documents: vec!["missing".into()],
        heldout_documents: vec![],
        note: String::new(),
    };
    let c = Corpus::from_parts(m, vec![], BTreeMap::new());
    assert!(c.is_err());
}

use super::*;

fn test_build(
    words: &BTreeMap<String, u64>,
    bigrams: &BTreeMap<(String, String), u64>,
    policy: Policy,
    seed: u64,
    version: &str,
    source: &str,
    iterations: usize,
) -> Result<BuiltLexicon> {
    build(BuildRequest {
        words,
        bigrams,
        policy,
        seed,
        version,
        source_id: source,
        iterations,
    })
}

fn words() -> BTreeMap<String, u64> {
    let mut m = BTreeMap::new();
    for (i, w) in [
        "я",
        "не",
        "что",
        "в",
        "и",
        "ты",
        "это",
        "на",
        "с",
        "он",
        "привет",
        "мир",
        "слово",
        "друг",
    ]
    .iter()
    .enumerate()
    {
        m.insert((*w).to_string(), 10_000 - i as u64 * 100);
    }
    m
}

#[test]
fn production_dictionary_is_prefix_free_and_deterministic() {
    let a = test_build(
        &words(),
        &BTreeMap::new(),
        Policy::Benefit,
        42,
        "test-v1",
        "test",
        0,
    )
    .unwrap();
    let b = test_build(
        &words(),
        &BTreeMap::new(),
        Policy::Benefit,
        42,
        "test-v1",
        "test",
        0,
    )
    .unwrap();
    assert_eq!(a.lexicon.entries.len(), b.lexicon.entries.len());
    a.lexicon.validate().unwrap();
    assert!(a.stats.direct >= 1);
}

#[test]
fn extension_codes_are_five_hex_digits() {
    let mut m = BTreeMap::new();
    for i in 0..1000 {
        m.insert(format!("слово{i}"), (1000 - i) as u64);
    }
    let b = test_build(
        &m,
        &BTreeMap::new(),
        Policy::Benefit,
        7,
        "test-v1",
        "test",
        0,
    )
    .unwrap();
    for e in &b.lexicon.entries {
        if e.code.starts_with('F') && e.kind == TokenKind::Word {
            assert_eq!(e.code.len(), 5, "{}", e.code);
        }
    }
}

#[test]
fn transition_swaps_preserve_prefix_safety() {
    let mut m = BTreeMap::new();
    for i in 0..200 {
        m.insert(format!("слово{i}"), (1000 - i) as u64);
    }
    let mut bg = BTreeMap::new();
    for i in 0..199 {
        bg.insert((format!("слово{i}"), format!("слово{}", i + 1)), 100);
    }
    let b = build(BuildRequest {
        words: &m,
        bigrams: &bg,
        policy: Policy::TransitionAware,
        seed: 9,
        version: "test-v1",
        source_id: "test",
        iterations: 50,
    })
    .unwrap();
    b.lexicon.validate().unwrap();
}

#[test]
fn literal_only_has_no_word_codes() {
    let l = literal_only_lexicon("literal-v1").unwrap();
    assert!(l.entries.iter().all(|e| e.kind != TokenKind::Word));
    l.validate().unwrap();
}

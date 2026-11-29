use super::*;

#[test]
fn base_char_table_matches_oracle_size_and_uniqueness() {
    let c = base_chars();
    assert!(c.len() <= 256);
    let set: BTreeSet<char> = c.iter().copied().collect();
    assert_eq!(set.len(), c.len());
}

#[test]
fn frequency_parser_rejects_noise() {
    let text = "я 100\nне 90\nПлохо 10\nx1 3\nаб-вг 2\n-аб 1\nаб- 1\nаб--вг 1\n";
    let rows = parse_frequency_tsv(text);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].word, "я");
    assert_eq!(rows[1].word, "не");
    assert_eq!(rows[2].word, "аб-вг");
}

#[test]
fn reference_lexicon_is_prefix_free() {
    let rows = vec![FrequencyRow {
        word: "я".into(),
        count: 1,
    }];
    let lex = Lexicon::reference_from_rows(&rows).unwrap();
    lex.validate().unwrap();
    assert!(lex.entries.len() > 150);
}

use super::*;
use crate::lexicon::parse_frequency_tsv;

fn sample_codec() -> Codec {
    let rows = parse_frequency_tsv(
        "я 100\nне 90\nчто 80\nв 70\nи 60\nты 50\nэто 40\nна 30\nс 20\nон 10\n",
    );
    Codec::reference_from_rows(&rows).unwrap()
}

#[test]
fn empty_text_is_f000() {
    let c = sample_codec();
    let e = c.encode("").unwrap();
    println!("empty encode = {e:?}");
    assert_eq!(e, "F000");
    println!("decode = {:?}", c.decode_reference("F000"));
}

fn direct_word_code(codec: &Codec) -> String {
    codec.encode("я не знаю.").unwrap()
}

#[test]
fn direct_word_starts_on_the_leading_cell() {
    let d = direct_word_code(&sample_codec());
    assert!(d.starts_with("1"));
    assert_eq!(d.len() % 4, 0);
}

#[test]
fn direct_word_and_cadence_roundtrip() {
    let c = sample_codec();
    let d = direct_word_code(&c);
    assert_eq!(c.decode_reference(&d).unwrap(), "я не знаю.");
}

#[test]
fn unicode_escape_roundtrip() {
    let c = sample_codec();
    for ch in ['😀', '𠀀', '\u{10FFFF}', '\0'] {
        let d = c.encode(&ch.to_string()).unwrap();
        assert!(d.contains("F1"));
        assert_eq!(c.decode_reference(&d).unwrap(), ch.to_string());
    }
    for s in ["ё", "Ё"] {
        let d = c.encode(s).unwrap();
        assert_eq!(c.decode_reference(&d).unwrap(), s);
    }
}

#[test]
fn rejects_surrogate_and_reserved() {
    let c = sample_codec();
    assert!(c.decode_reference("F100D800F000").is_err());
    assert!(c.decode_reference("F20000").is_err());
    assert!(c.decode_reference("F1FFFFFFF000").is_err());
}

#[test]
fn dictionary_prefix_free_and_reference_size() {
    let c = sample_codec();
    c.lexicon.validate().unwrap();
    assert!(c.lexicon.entries.len() > 150);
}

#[test]
fn encode_actions_controls() {
    let c = sample_codec();
    let acts = vec![
        Action::InsertLiteral {
            text: "я".into(),
            kind: Some(TokenKind::Word),
            outline_id: None,
        },
        Action::UndoToken,
        Action::Finish,
    ];
    let s = c.encode_actions(&acts).unwrap();
    let ev = c.decode_v1(&s).unwrap();
    assert!(ev.iter().any(|e| matches!(
        e,
        crate::decoder::DecodeEvent::Action {
            action: Action::UndoToken,
            ..
        }
    )));
}

#[test]
fn transactional_controls_decode_in_order() {
    let c = sample_codec();
    let acts = vec![
        Action::insert_literal("я", TokenKind::Word),
        Action::UndoToken,
        Action::insert_literal("не", TokenKind::Word),
        Action::FinishParagraph {
            newline: NewlineKind::Lf,
        },
        Action::Finish,
    ];
    let s = c.encode_actions(&acts).unwrap();
    let ev = c.decode_v1(&s).unwrap();
    let kinds: Vec<String> = ev
        .iter()
        .map(|e| match e {
            crate::decoder::DecodeEvent::Text { text, .. } => format!("text:{text}"),
            crate::decoder::DecodeEvent::Action { action, .. } => format!("action:{action}"),
            crate::decoder::DecodeEvent::End => "end".into(),
        })
        .collect();
    assert!(kinds.iter().any(|k| k == "action:UndoToken"));
    assert!(kinds
        .iter()
        .any(|k| k.starts_with("action:FinishParagraph")));
    assert_eq!(kinds.last().map(String::as_str), Some("end"));
}

#[test]
fn encode_body_matches_full_without_end() {
    let c = sample_codec();
    let full = c.encode("привет, мир!").unwrap();
    let (body, p) = c.encode_body("привет, мир!", 0).unwrap();
    assert!(full.starts_with(&body));
    let pad = close_padding((p + 2) % 4);
    assert_eq!(&full[body.len()..], format!("F0{}", "0".repeat(pad)));
}

#[test]
fn exact_unicode_is_not_normalized() {
    let c = sample_codec();
    let text = "Е ё Е\u{0308} \r\n\u{a0}";
    assert_eq!(c.decode_reference(&c.encode(text).unwrap()).unwrap(), text);
}

fn fixture_codec() -> Codec {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/frequency_sample.tsv"
    ))
    .unwrap();
    Codec::reference_from_rows(&parse_frequency_tsv(&text)).unwrap()
}

#[test]
fn every_production_entry_roundtrips() {
    let c = fixture_codec();
    let mut checked = 0;
    for entry in &c.lexicon.entries {
        if entry.kind == pianosteno_model::TokenKind::Control {
            continue;
        }
        let (body, end) = c.encode_parts(&entry.literal).unwrap();
        let digits = format!("{body}{end}");
        assert_eq!(
            c.decode_production_text(&digits).unwrap(),
            entry.literal,
            "entry {} {:?}",
            entry.code,
            entry.literal
        );
        checked += 1;
    }
    assert!(checked > 10, "only {checked} production entries");
}

#[test]
fn reference_decoder_rejects_production_controls_and_extensions() {
    let c = fixture_codec();
    for stream in ["F80000", "F20000", "F50000", "F70000"] {
        assert!(
            c.decode_reference(stream).is_err(),
            "{stream} must not decode in reference mode"
        );
    }
    // The production decoder accepts extension words but still refuses controls
    // in a text-only stream.
    assert!(c.decode_production_text("F20000").is_err());
}

type Step = Option<(String, usize, usize)>;

/// Every code that can be placed at `chars[i]`: lexicon words plus the escape.
fn brute_force_options(codec: &Codec, chars: &[char], i: usize) -> Vec<(String, String, bool)> {
    let rest: String = chars[i..].iter().collect();
    let mut opts: Vec<(String, String, bool)> = Vec::new();
    for e in &codec.lexicon.entries {
        if e.kind == pianosteno_model::TokenKind::Control {
            continue;
        }
        if rest.starts_with(&e.literal) {
            opts.push((
                e.code.clone(),
                e.literal.clone(),
                crate::lexicon::is_cadence_literal(&e.literal),
            ));
        }
    }
    opts.push((
        format!("F1{:06X}", chars[i] as u32),
        chars[i].to_string(),
        crate::lexicon::CADENCE.contains(chars[i]),
    ));
    opts
}

/// Cheapest option at position `i`, phase `p`; ties break on the tuple order.
fn brute_force_best(
    opts: &[(String, String, bool)],
    p: usize,
    cost: &[[u64; 4]],
    i: usize,
) -> (u64, String, String, usize, usize) {
    let mut chosen: Option<(u64, String, String, usize, usize)> = None;
    for (code, literal, cadence) in opts {
        let after = (p + code.len()) % 4;
        let pad = if *cadence {
            close_padding(after as u8)
        } else {
            0
        };
        let q = (after + pad) % 4;
        let c = (code.len() + pad) as u64;
        let lit_chars = literal.chars().count();
        let total = c + cost[i + lit_chars][q];
        let cand = (total, code.clone(), literal.clone(), pad, lit_chars);
        chosen = Some(match chosen {
            None => cand,
            Some(cur) => {
                if (cand.0, &cand.1, &cand.2, cand.3, cand.4)
                    < (cur.0, &cur.1, &cur.2, cur.3, cur.4)
                {
                    cand
                } else {
                    cur
                }
            }
        });
    }
    chosen.unwrap()
}

fn brute_force_encode(codec: &Codec, text: &str) -> String {
    // Independent implementation: scan the whole lexicon at every position.
    // (code, pad, literal char count) per (position, phase).
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut cost = vec![[0u64; 4]; n + 1];
    let mut best: Vec<[Step; 4]> = vec![std::array::from_fn(|_| None); n + 1];
    for i in (0..n).rev() {
        let opts = brute_force_options(codec, &chars, i);
        for p in 0..4usize {
            let (total, code, _literal, pad, lit_chars) = brute_force_best(&opts, p, &cost, i);
            cost[i][p] = total;
            best[i][p] = Some((code, pad, lit_chars));
        }
    }
    brute_force_assemble(&best, n)
}

/// Walk the chosen steps and append the closing `F0` padding.
fn brute_force_assemble(best: &[[Step; 4]], n: usize) -> String {
    let mut out = String::new();
    let mut i = 0;
    let mut p = 0usize;
    while i < n {
        let (code, pad, lit_chars) = best[i][p].as_ref().unwrap();
        out.push_str(code);
        out.push_str(&"0".repeat(*pad));
        p = (p + code.len() + pad) % 4;
        i += lit_chars;
    }
    let mut end = String::from("F0");
    end.push_str(&"0".repeat(close_padding(((p + 2) % 4) as u8)));
    out.push_str(&end);
    out
}

#[test]
fn trie_encoder_matches_brute_force() {
    let c = fixture_codec();
    let alphabet: Vec<char> = "абвгдежзиклмнопрстуфхцчшщыьэюяёЁ .,!?—«»()0123ABCxyz😀\u{301}"
        .chars()
        .collect();
    let mut rng = 0x9E3779B97F4A7C15u64;
    let mut next = |bound: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % bound as u64) as usize
    };
    for case in 0..10_000 {
        let len = 1 + next(12);
        let text: String = (0..len).map(|_| alphabet[next(alphabet.len())]).collect();
        let got = c.encode(&text).unwrap();
        let want = brute_force_encode(&c, &text);
        assert_eq!(got, want, "case {case} text {text:?}");
        assert_eq!(c.decode_production_text(&got).unwrap(), text, "case {case}");
    }
}

#[test]
fn heldout_chapters_roundtrip_through_production_decode() {
    let c = fixture_codec();
    for chapter in ["dostoevsky_ch4.txt", "dostoevsky_ch5.txt"] {
        let path = format!("{}/../../data/texts/{chapter}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap();
        let (body, end) = c.encode_parts(&text).unwrap();
        let digits = format!("{body}{end}");
        assert_eq!(
            digits.chars().count(),
            body.chars().count() + end.chars().count()
        );
        assert_eq!(
            c.decode_production_text(&digits).unwrap(),
            text,
            "{chapter} must round-trip exactly"
        );
    }
}

#[path = "codec_legacy_tests.rs"]
mod legacy;
#[test]
fn segments_concatenate_and_advance_the_phase() {
    let c = fixture_codec();
    for text in [
        "я не знаю.",
        "Привет, мир! Как дела?",
        "Е ё Е\u{0308} \r\n\u{a0}",
        "😀ё!",
    ] {
        for start in 0..4u8 {
            let segments = c.encode_segments(text, start).unwrap();
            let (body, end_phase) = c.encode_body(text, start).unwrap();
            let mut phase = start % 4;
            let mut code = String::new();
            let mut literal = String::new();
            for s in &segments {
                assert_eq!(s.bridge_cells, 0);
                let step = (s.code.chars().count() % 4) as u8;
                assert_eq!(
                    s.phase_after,
                    (phase + step) % 4,
                    "text {text:?} start {start}"
                );
                phase = s.phase_after;
                code.push_str(&s.code);
                literal.push_str(&s.literal);
            }
            assert_eq!(literal, text);
            assert_eq!(code, body);
            assert_eq!(end_phase, phase);
        }
    }
}

#[test]
fn empty_text_has_no_segments() {
    let c = sample_codec();
    for start in 0..4u8 {
        assert!(c.encode_segments("", start).unwrap().is_empty());
        assert_eq!(c.encode_body("", start).unwrap(), (String::new(), start));
    }
}

#[test]
fn single_oov_scalar_is_one_escape_segment() {
    let c = sample_codec();
    for start in 0..4u8 {
        let segments = c.encode_segments("😀", start).unwrap();
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].literal, "😀");
        assert_eq!(segments[0].code, "F101F600");
        assert_eq!(segments[0].bridge_cells, 0);
        assert_eq!(segments[0].phase_after, (start + 8) % 4);
    }
}

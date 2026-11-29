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
    println!("decode = {:?}", c.decode("F000"));
}

#[test]
fn direct_word_and_cadence_roundtrip() {
    let c = sample_codec();
    let d = c.encode("я не знаю.").unwrap();
    assert!(d.starts_with('1'));
    assert_eq!(c.decode(&d).unwrap(), "я не знаю.");
    assert_eq!(d.len() % 4, 0);
}

#[test]
fn unicode_escape_roundtrip() {
    let c = sample_codec();
    for ch in ['😀', '𠀀', '\u{10FFFF}', '\0'] {
        let d = c.encode(&ch.to_string()).unwrap();
        assert!(d.contains("F1"));
        assert_eq!(c.decode(&d).unwrap(), ch.to_string());
    }
    for ch in ['ё', 'Ё'] {
        let d = c.encode(&ch.to_string()).unwrap();
        assert_eq!(c.decode(&d).unwrap(), ch.to_string());
    }
}

#[test]
fn rejects_surrogate_and_reserved() {
    let c = sample_codec();
    assert!(c.decode("F100D800F000").is_err());
    assert!(c.decode("F20000").is_err());
    assert!(c.decode("F1FFFFFFF000").is_err());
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
    assert_eq!(c.decode(&c.encode(text).unwrap()).unwrap(), text);
}

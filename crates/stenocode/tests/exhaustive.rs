use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};

fn codec() -> Codec {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/frequency_sample.tsv"
    ))
    .unwrap();
    let rows = parse_frequency_tsv(&text);
    Codec::new(Lexicon::reference_from_rows(&rows).unwrap()).unwrap()
}

#[test]
#[ignore = "exhaustive 1,112,064 scalar audit; run with --ignored --release"]
fn every_unicode_scalar_roundtrips_through_f1() {
    let c = codec();
    let mut checked = 0u64;
    for cp in 0u32..=0x10FFFF {
        if (0xD800..=0xDFFF).contains(&cp) {
            continue;
        }
        let ch = char::from_u32(cp).unwrap();
        let stream = if ".\u{21}?\u{2026}\n".contains(ch) {
            // At phase 0 an F1 token is eight digits, so the cadence bridge is
            // zero digits; END still needs its own bridge.
            format!("F1{cp:06X}F000")
        } else {
            format!("F1{cp:06X}F000")
        };
        let decoded = c.decode_reference(&stream).unwrap();
        assert_eq!(decoded, ch.to_string(), "U+{cp:04X}");
        checked += 1;
    }
    assert_eq!(checked, 1_112_064);
}

#[test]
#[ignore = "10k adversarial property corpus; run with --ignored --release"]
fn ten_thousand_adversarial_strings_roundtrip() {
    let c = codec();
    let mut state = 0x1234_5678_9ABC_DEF0u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let pool: Vec<char> =
        "абвгдеёжзийклмнопрстуфхцчшщъыьэюяАБВЁ ABC0123.,!?—\n\r\t😀€\u{301}\u{a0}«»№₽\0"
            .chars()
            .collect();
    for case in 0..10_000 {
        let len = (next() % 80) as usize;
        let s: String = (0..len)
            .map(|_| pool[(next() as usize) % pool.len()])
            .collect();
        let digits = c.encode(&s).unwrap();
        assert_eq!(c.decode_reference(&digits).unwrap(), s, "case {case}");
    }
}

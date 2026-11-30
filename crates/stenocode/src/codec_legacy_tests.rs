use super::*;
use crate::lexicon::{is_cadence_literal, CADENCE};

/// Test-only verbatim copy of the DP walk that produced `encode_body` before
/// `encode_segments` existed. It shares only the trie walk with production.
#[derive(Clone, Copy)]
struct LegacyStep {
    entry: u32,
    pad: u8,
    next_phase: u8,
    lit_chars: u32,
}

const LEGACY_FALLBACK: u32 = u32::MAX;

/// `(code, literal, cadence)` for one DP option, including the F1 escape.
fn legacy_option<'a>(
    c: &'a Codec,
    entry: u32,
    fallback: (&'a str, &'a str, bool),
) -> (&'a str, &'a str, bool) {
    if entry == LEGACY_FALLBACK {
        fallback
    } else {
        let e = &c.lexicon.entries[entry as usize];
        (
            e.code.as_str(),
            e.literal.as_str(),
            is_cadence_literal(&e.literal),
        )
    }
}

fn legacy_choose(
    c: &Codec,
    chars: &[char],
    i: usize,
    p: usize,
    entries: &[u32],
    cost: &[[u64; 4]],
) -> (u64, u32, usize, usize) {
    let fb_code = format!("F1{:06X}", chars[i] as u32);
    let fb_lit = chars[i].to_string();
    let fallback = (
        fb_code.as_str(),
        fb_lit.as_str(),
        CADENCE.contains(chars[i]),
    );
    let mut chosen: Option<(u64, u32, usize, usize)> = None;
    for entry in entries
        .iter()
        .copied()
        .chain(std::iter::once(LEGACY_FALLBACK))
    {
        let (code, literal, cadence) = legacy_option(c, entry, fallback);
        let after = (p + code.len()) % 4;
        let pad = if cadence {
            close_padding(after as u8)
        } else {
            0
        };
        let q = (after + pad) % 4;
        let total = (code.len() + pad) as u64 + cost[i + literal.chars().count()][q];
        let cand = (total, entry, pad, q);
        chosen = Some(match chosen {
            None => cand,
            Some(cur) => {
                let (ca, la, _) = legacy_option(c, cand.1, fallback);
                let (cb, lb, _) = legacy_option(c, cur.1, fallback);
                if (cand.0, ca, la, cand.2, cand.3) < (cur.0, cb, lb, cur.2, cur.3) {
                    cand
                } else {
                    cur
                }
            }
        });
    }
    chosen.unwrap()
}

fn legacy_table(c: &Codec, chars: &[char]) -> Vec<[Option<LegacyStep>; 4]> {
    let n = chars.len();
    let mut cost = vec![[0u64; 4]; n + 1];
    let mut best = vec![[None; 4]; n + 1];
    let mut entries = Vec::new();
    for i in (0..n).rev() {
        c.matching_entries(chars, i, &mut entries);
        for p in 0..4usize {
            let (total, entry, pad, q) = legacy_choose(c, chars, i, p, &entries, &cost);
            cost[i][p] = total;
            let lit_chars = if entry == LEGACY_FALLBACK {
                1
            } else {
                c.lexicon.entries[entry as usize].literal.chars().count() as u32
            };
            best[i][p] = Some(LegacyStep {
                entry,
                pad: pad as u8,
                next_phase: q as u8,
                lit_chars,
            });
        }
    }
    best
}

fn encode_body_legacy(c: &Codec, text: &str, start_phase: u8) -> (String, u8) {
    let chars: Vec<char> = text.chars().collect();
    let best = legacy_table(c, &chars);
    let mut out = String::new();
    let mut i = 0usize;
    let mut p = (start_phase % 4) as usize;
    while i < chars.len() {
        let step = best[i][p].unwrap();
        if step.entry == LEGACY_FALLBACK {
            out.push_str(&format!("F1{:06X}", chars[i] as u32));
        } else {
            out.push_str(&c.lexicon.entries[step.entry as usize].code);
        }
        for _ in 0..step.pad {
            out.push('0');
        }
        i += step.lit_chars as usize;
        p = step.next_phase as usize;
    }
    (out, p as u8)
}

fn assert_legacy_body(c: &Codec, text: &str, start: u8) {
    let (body, phase) = c.encode_body(text, start).unwrap();
    let (legacy, legacy_phase) = encode_body_legacy(c, text, start);
    assert_eq!(
        (body.as_str(), phase),
        (legacy.as_str(), legacy_phase),
        "phase {start} text {text:?}"
    );
    let segments = c.encode_segments(text, start).unwrap();
    let codes: String = segments.iter().map(|s| s.code.clone()).collect();
    let literals: String = segments.iter().map(|s| s.literal.clone()).collect();
    assert_eq!(
        codes, body,
        "segment codes differ, phase {start} text {text:?}"
    );
    assert_eq!(literals, text, "segment literals differ, phase {start}");
    assert!(segments.iter().all(|s| s.bridge_cells == 0));
}

#[test]
fn legacy_encoder_is_byte_identical() {
    let c = fixture_codec();
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/reference_goldens.json"
    ))
    .unwrap();
    let goldens: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let mut corpus: Vec<String> = goldens["texts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| case["text"].as_str().unwrap().to_string())
        .collect();
    corpus.extend(
        c.lexicon
            .entries
            .iter()
            .filter(|e| e.kind != pianosteno_model::TokenKind::Control)
            .map(|e| e.literal.clone()),
    );
    for ch in ['😀', '𠀀', '\u{10FFFF}', '\0', 'ё', 'Ё'] {
        corpus.push(ch.to_string());
    }
    corpus.push("Е ё Е\u{0308} \r\n\u{a0}".into());
    let pool: Vec<char> =
        "абвгдеёжзийклмнопрстуфхцчшщъыьэюяАБВЁ ABC0123.,!?—\n\r\t😀€\u{301}\u{a0}«»№₽\0"
            .chars()
            .collect();
    let mut state = 0x1234_5678_9ABC_DEF0u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..32 {
        let len = (next() % 24) as usize;
        corpus.push(
            (0..len)
                .map(|_| pool[(next() as usize) % pool.len()])
                .collect(),
        );
    }
    for chapter in ["dostoevsky_ch4.txt", "dostoevsky_ch5.txt"] {
        let path = format!("{}/../../data/texts/{chapter}", env!("CARGO_MANIFEST_DIR"));
        corpus.push(std::fs::read_to_string(path).unwrap());
    }
    for text in &corpus {
        for start in 0..4u8 {
            assert_legacy_body(&c, text, start);
        }
    }
}

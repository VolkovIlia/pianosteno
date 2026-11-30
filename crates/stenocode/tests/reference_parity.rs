use pianosteno_carrier::{Carrier, CarrierKind};
use pianosteno_model::Phase;
use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn goldens() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reference_goldens.json");
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

fn codec() -> Codec {
    let text = std::fs::read_to_string(root().join("fixtures/frequency_sample.tsv")).unwrap();
    let rows = parse_frequency_tsv(&text);
    Codec::new(Lexicon::reference_from_rows(&rows).unwrap()).unwrap()
}

#[test]
fn dictionary_is_byte_exact_with_oracle() {
    let g = goldens();
    let oracle: BTreeMap<String, String> = serde_json::from_value(g["dictionary"].clone()).unwrap();
    let ours: BTreeMap<String, String> = codec()
        .lexicon
        .entries
        .iter()
        .map(|e| (e.code.clone(), e.literal.clone()))
        .collect();
    assert_eq!(oracle.len(), 404);
    assert_eq!(ours.len(), oracle.len());
    for (code, literal) in &oracle {
        assert_eq!(ours.get(code), Some(literal), "code {code}");
    }
}

#[test]
fn encoder_and_decoder_match_oracle_on_all_golden_texts() {
    let g = goldens();
    let c = codec();
    for case in g["texts"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        let digits = case["digits"].as_str().unwrap();
        assert_eq!(c.encode(text).unwrap(), digits, "encode {text:?}");
        assert_eq!(c.decode_reference(digits).unwrap(), text, "decode {text:?}");
    }
}

#[test]
fn p2_and_r3_materialized_cells_match_oracle() {
    let g = goldens();
    for (key, kind) in [("p2_cells", CarrierKind::P2), ("r3_cells", CarrierKind::R3)] {
        let c = Carrier::new(kind);
        let cells = g[key].as_array().unwrap();
        assert_eq!(cells.len(), 64);
        for item in cells {
            let phase = item["phase"].as_u64().unwrap() as u8;
            let digit = item["digit"].as_u64().unwrap() as u8;
            let cell = c
                .cell(Phase(phase), pianosteno_model::Digit::new(digit).unwrap())
                .unwrap();
            let right: Vec<u8> = item["right"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as u8)
                .collect();
            let left: Vec<u8> = item["left_attacks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as u8)
                .collect();
            assert_eq!(cell.right, right, "{kind} {phase}/{digit} right");
            assert_eq!(cell.left_attacks, left, "{kind} {phase}/{digit} left");
            assert_eq!(cell.bass, item["bass"].as_u64().unwrap() as u8);
            let onsets: Vec<Vec<u32>> = item["onsets"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| {
                    pair.as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v.as_u64().unwrap() as u32)
                        .collect()
                })
                .collect();
            let ours: Vec<Vec<u32>> = cell
                .onsets()
                .onsets()
                .iter()
                .map(|o| vec![o.slot.0, o.pitch.get() as u32])
                .collect();
            assert_eq!(ours, onsets, "{kind} {phase}/{digit} onsets");
        }
    }
}

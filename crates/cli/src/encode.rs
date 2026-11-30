//! Encode command: text to cells, MIDI, replay, and summary output.

use crate::util::atomic_write;
use pianosteno_carrier::{CarrierKind, Cell};
use pianosteno_compiler::DictionaryBundle;
use pianosteno_engine::{authorized_cells, Engine, EngineConfig};
use pianosteno_midi_io::replay::{fixture_from_cells, ReplayBuildConfig};
use pianosteno_midi_io::write_score_smf;
use pianosteno_model::Score;
use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

struct Encoded {
    kind: CarrierKind,
    cells: Vec<Cell>,
    score: Score,
    summary: Value,
}

pub fn kind(profile: &str) -> Result<CarrierKind, String> {
    match profile.to_ascii_uppercase().as_str() {
        "P2" => Ok(CarrierKind::P2),
        "R3" => Ok(CarrierKind::R3),
        other => Err(format!("unknown profile {other}; use P2 or R3")),
    }
}

fn reference_lexicon() -> Result<Lexicon, String> {
    let p = Path::new("fixtures/frequency_sample.tsv");
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let rows = parse_frequency_tsv(&text);
    Lexicon::reference_from_rows(&rows).map_err(|e| e.to_string())
}

fn write_reference_lexicon(l: &Lexicon) -> Result<PathBuf, String> {
    let p = PathBuf::from("target/reference-lexicon.json");
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, serde_json::to_vec_pretty(l).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(p)
}

pub(crate) fn load_lexicon(path: Option<&Path>) -> Result<Lexicon, String> {
    let Some(p) = path else {
        return reference_lexicon();
    };
    let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if v.get("lexicon").is_some() {
        let bundle: DictionaryBundle = serde_json::from_value(v).map_err(|e| e.to_string())?;
        bundle.validate_hash().map_err(|e| e.to_string())?;
        Ok(bundle.lexicon)
    } else {
        serde_json::from_value(v).map_err(|e| e.to_string())
    }
}

pub struct EncodeRequest {
    pub text: Option<String>,
    pub text_file: Option<PathBuf>,
    pub profile: String,
    pub lexicon: Option<PathBuf>,
    pub bpm: u16,
    pub out: Option<PathBuf>,
    pub midi: Option<PathBuf>,
    pub replay: Option<PathBuf>,
}

pub fn encode_command(req: EncodeRequest) -> Result<(), String> {
    let EncodeRequest {
        text,
        text_file,
        profile,
        lexicon,
        bpm,
        out,
        midi,
        replay,
    } = req;
    let text = match (text, text_file) {
        (Some(t), None) => t,
        (None, Some(p)) => {
            std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?
        }
        _ => return Err("provide exactly one of --text or --text-file".into()),
    };
    encode(
        &text,
        &profile,
        lexicon.as_deref(),
        bpm,
        out.as_deref(),
        midi.as_deref(),
        replay.as_deref(),
    )
}

pub fn demo(text: &str, profile: &str, bpm: u16, out: &Path) -> Result<(), String> {
    let lex = reference_lexicon()?;
    encode(
        text,
        profile,
        Some(&write_reference_lexicon(&lex)?),
        bpm,
        None,
        None,
        Some(out),
    )
}

fn encode(
    text: &str,
    profile: &str,
    lexicon: Option<&Path>,
    bpm: u16,
    out: Option<&Path>,
    midi: Option<&Path>,
    replay: Option<&Path>,
) -> Result<(), String> {
    let encoded = compute_encode(text, profile, lexicon, bpm)?;
    write_outputs(&encoded, bpm, out, midi, replay)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&encoded.summary).unwrap()
    );
    Ok(())
}

fn compute_encode(
    text: &str,
    profile: &str,
    lexicon: Option<&Path>,
    bpm: u16,
) -> Result<Encoded, String> {
    if bpm == 0 {
        return Err("bpm must be positive".into());
    }
    let kind = kind(profile)?;
    let lex = load_lexicon(lexicon)?;
    let codec = Codec::new(lex.clone()).map_err(|e| e.to_string())?;
    let digits = codec.encode(text).map_err(|e| e.to_string())?;
    let config = EngineConfig {
        bpm,
        ..EngineConfig::strict(kind, bpm)
    };
    let engine = Engine::new(config, lex.clone()).map_err(|e| e.to_string())?;
    let cells = engine
        .cells_for_digits(&digits)
        .map_err(|e| e.to_string())?;
    let score = engine.score_from_cells(&cells).map_err(|e| e.to_string())?;
    let summary = encode_summary(text, kind, &digits, &cells, bpm, &score, &engine, &lex);
    Ok(Encoded {
        kind,
        cells,
        score,
        summary,
    })
}

// A private summary builder with one argument per emitted JSON field; a
// struct would only rename the same eight values.
#[allow(clippy::too_many_arguments)]
fn encode_summary(
    text: &str,
    kind: CarrierKind,
    digits: &str,
    cells: &[Cell],
    bpm: u16,
    score: &Score,
    engine: &Engine,
    lex: &Lexicon,
) -> Value {
    json!({
        "text": text,
        "profile": kind.profile_id(),
        "digits": digits,
        "cells": cells.len(),
        "bpm": bpm,
        "duration_s": cells.len() as f64 * kind.beats_per_cell() as f64 * 60.0 / bpm as f64,
        "score_notes": score.notes.len(),
        "codebook_sha256": engine.carrier_hash().map(|h| h.to_hex()).unwrap_or_default(),
        "lexicon_sha256": lex.content_hash().map(|h| h.to_hex()).unwrap_or_default(),
    })
}

fn write_outputs(
    encoded: &Encoded,
    bpm: u16,
    out: Option<&Path>,
    midi: Option<&Path>,
    replay: Option<&Path>,
) -> Result<(), String> {
    if let Some(p) = out {
        atomic_write(
            p,
            &serde_json::to_vec_pretty(&encoded.summary).map_err(|e| e.to_string())?,
        )?;
    }
    if let Some(p) = midi {
        write_score_smf(&encoded.score, p).map_err(|e| e.to_string())?;
    }
    if let Some(p) = replay {
        write_replay(encoded, bpm, p)?;
    }
    Ok(())
}

fn write_replay(encoded: &Encoded, bpm: u16, path: &Path) -> Result<(), String> {
    let cfg = ReplayBuildConfig {
        session: "cli-encode".into(),
        profile_id: encoded.kind.profile_id().into(),
        codebook_sha256: encoded.summary["codebook_sha256"]
            .as_str()
            .unwrap_or("")
            .into(),
        lexicon_sha256: encoded.summary["lexicon_sha256"]
            .as_str()
            .unwrap_or("")
            .into(),
        bpm,
        origin_us: 0,
        jitter_us: 0,
        drop_note_on: 0,
        duplicate_note_on: 0,
        seed: 42,
        velocity_rng: false,
        ..ReplayBuildConfig::default()
    };
    let f = fixture_from_cells(
        &authorized_cells(&encoded.cells),
        encoded.kind.slots_per_cell(),
        &cfg,
    )
    .map_err(|e| e.to_string())?;
    atomic_write(path, f.to_jsonl().map_err(|e| e.to_string())?.as_bytes())
}

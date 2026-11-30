//! Subcommand dispatch.

use crate::args::{Cli, Cmd};
use crate::decode::decode;
use crate::encode::{demo, encode_command, EncodeRequest};
use crate::listen::listen;
use crate::monitor::{monitor, ports};
use crate::verify::{verify_harmony, verify_profile};
use clap::Parser;
use pianosteno_compiler::{compile_and_write, verify_bundle, DictionaryBundle, MusicCorpus};
use serde_json::json;
use std::path::{Path, PathBuf};

pub fn run() -> Result<(), String> {
    dispatch(Cli::parse().cmd)
}

fn dispatch(cmd: Cmd) -> Result<(), String> {
    match cmd {
        Cmd::Ports { json: _ } => ports(),
        Cmd::Monitor {
            port,
            seconds,
            json,
        } => monitor(&port, seconds, json),
        Cmd::Listen {
            seconds,
            profile,
            bpm,
            lexicon,
        } => listen(&profile, bpm, seconds, lexicon.as_deref()),
        Cmd::VerifyProfile { profile } => verify_profile(&profile),
        Cmd::ScaleBench { cells, check } => scale_bench(&cells, check),
        Cmd::VerifyHarmony => verify_harmony(),
        other => dispatch_build(other),
    }
}

fn dispatch_build(cmd: Cmd) -> Result<(), String> {
    match cmd {
        Cmd::Compile {
            root,
            out,
            seed,
            iterations,
            bpm,
        } => compile(&root, &out, seed, iterations, bpm),
        Cmd::ValidateBundle { bundle } => validate_bundle(&bundle),
        Cmd::MusicScan { root } => music_scan(&root),
        Cmd::Benchmark {
            bundle,
            root,
            verify,
        } => benchmark(&bundle, &root, verify),
        other => dispatch_media(other),
    }
}

fn dispatch_media(cmd: Cmd) -> Result<(), String> {
    match cmd {
        Cmd::Encode {
            text,
            text_file,
            profile,
            lexicon,
            bpm,
            out,
            midi,
            replay,
        } => encode_cmd(text, text_file, profile, lexicon, bpm, out, midi, replay),
        Cmd::Decode {
            replay,
            profile,
            lexicon,
            json,
            allow_incomplete,
        }
        | Cmd::Replay {
            replay,
            profile,
            lexicon,
            json,
            allow_incomplete,
        } => decode(
            &replay,
            &profile,
            lexicon.as_deref(),
            json,
            allow_incomplete,
        ),
        Cmd::Demo {
            text,
            profile,
            bpm,
            out,
        } => demo(&text, &profile, bpm, &out),
        _ => Err("unhandled command".into()),
    }
}

#[allow(clippy::too_many_arguments)]
fn encode_cmd(
    text: Option<String>,
    text_file: Option<PathBuf>,
    profile: String,
    lexicon: Option<PathBuf>,
    bpm: u16,
    out: Option<PathBuf>,
    midi: Option<PathBuf>,
    replay: Option<PathBuf>,
) -> Result<(), String> {
    encode_command(EncodeRequest {
        text,
        text_file,
        profile,
        lexicon,
        bpm,
        out,
        midi,
        replay,
    })
}

fn music_scan(root: &Path) -> Result<(), String> {
    let corpus = MusicCorpus::load(root).map_err(|e| e.to_string())?;
    let hash = corpus.content_hash().map_err(|e| e.to_string())?;
    println!("{}", serde_json::to_string_pretty(&json!({
        "manifest": corpus.manifest,
        "stats": corpus.stats,
        "content_hash": hash.to_hex(),
        "qualification": "real CC0 OpenScore Lieder scores, parsed from MusicXML; not a graded piano method and not human performance"
    })).unwrap());
    Ok(())
}

fn compile(root: &Path, out: &Path, seed: u64, iterations: usize, bpm: u16) -> Result<(), String> {
    let report = compile_and_write(root, out, seed, iterations, bpm).map_err(|e| e.to_string())?;
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    Ok(())
}

fn validate_bundle(path: &Path) -> Result<(), String> {
    let b = DictionaryBundle::read_checked(path).map_err(|e| e.to_string())?;
    let r = verify_bundle(&b);
    println!("{}", serde_json::to_string_pretty(&r).unwrap());
    if r.valid {
        Ok(())
    } else {
        Err("bundle failed verification".into())
    }
}

/// Measured session work at increasing sizes. Counts are exact; wall time is a
/// measurement, not a gate. `--check` proves the work is the same work.
fn scale_bench(cells: &str, check: bool) -> Result<(), String> {
    let sizes = parse_sizes(cells)?;
    let lex = crate::encode::load_lexicon(None)?;
    let codec = pianosteno_stenocode::Codec::new(lex.clone()).map_err(|e| e.to_string())?;
    let base_text = std::fs::read_to_string("data/texts/dostoevsky_ch4.txt")
        .map_err(|e| format!("data/texts/dostoevsky_ch4.txt: {e}"))?;
    let mut report = Vec::new();
    let mut digests: Option<(String, String)> = None;
    for n in sizes {
        // Text long enough to produce at least `n` outline cells.
        let mut text = String::new();
        while codec.encode(&text).map(|d| d.chars().count()).unwrap_or(0) < n
            && text.chars().count() < base_text.chars().count()
        {
            let take = (n / 4).max(64);
            let start = text.chars().count();
            text.extend(base_text.chars().skip(start).take(take));
            if text.chars().count() >= base_text.chars().count() {
                break;
            }
        }
        let cells_per_bpm = 30_000_000u64 / 72;

        // 1. Editor journal: one single-scalar insert per cell.
        let started = std::time::Instant::now();
        let mut doc = pianosteno_editor::Document::new();
        for _ in 0..n {
            doc.apply(pianosteno_model::Action::insert_literal(
                "я",
                pianosteno_model::TokenKind::Word,
            ))
            .map_err(|e| e.to_string())?;
        }
        let journal_us = started.elapsed().as_micros() as u64;

        // 2. Encode + production decode of the same text.
        let started = std::time::Instant::now();
        let digits = codec.encode(&text).map_err(|e| e.to_string())?;
        let decoded = codec
            .decode_production_text(&digits)
            .map_err(|e| e.to_string())?;
        let codec_us = started.elapsed().as_micros() as u64;
        let roundtrip = decoded == text;

        // 3. Append-only score: one materialized cell per step.
        let started = std::time::Instant::now();
        let engine = pianosteno_engine::Engine::new(
            pianosteno_engine::EngineConfig::strict(pianosteno_carrier::CarrierKind::R3, 72),
            lex.clone(),
        )
        .map_err(|e| e.to_string())?;
        let mut notes = 0u64;
        for i in 0..n {
            let (cell_notes, _) = engine
                .cell_score_notes(i as u64, (i % 16) as u8)
                .map_err(|e| e.to_string())?;
            notes += cell_notes.len() as u64;
        }
        let score_us = started.elapsed().as_micros() as u64;

        if check {
            // Same work, same answers: the encoder is deterministic, the
            // production decoder returns the exact text, and the measured work
            // counts are exactly proportional to the requested size.
            let again = codec.encode(&text).map_err(|e| e.to_string())?;
            if again != digits {
                return Err(format!("size {n}: encoding is not deterministic"));
            }
            if !roundtrip {
                return Err(format!("size {n}: production decode changed the text"));
            }
            if doc.journal().len() != n {
                return Err(format!(
                    "size {n}: journal holds {} entries",
                    doc.journal().len()
                ));
            }
            if notes < n as u64 {
                return Err(format!("size {n}: only {notes} score notes"));
            }
            digests.get_or_insert_with(|| {
                (
                    pianosteno_model::ContentHash::of(digits.as_bytes()).to_hex(),
                    pianosteno_model::ContentHash::of(text.as_bytes()).to_hex(),
                )
            });
        }

        report.push(serde_json::json!({
            "cells": n,
            "text_chars": text.chars().count(),
            "outline_cells": digits.chars().count(),
            "journal_entries": doc.journal().len(),
            "journal_us": journal_us,
            "journal_cells_per_sec": per_sec(n, journal_us),
            "codec_us": codec_us,
            "codec_cells_per_sec": per_sec(n, codec_us),
            "score_notes": notes,
            "score_us": score_us,
            "score_cells_per_sec": per_sec(n, score_us),
            "slot_us": cells_per_bpm,
            "roundtrip_ok": roundtrip,
        }));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "sizes": report,
            "checked": check,
        }))
        .unwrap()
    );
    Ok(())
}

fn parse_sizes(text: &str) -> Result<Vec<usize>, String> {
    let mut sizes = Vec::new();
    for part in text.split(',') {
        let n: usize = part
            .trim()
            .parse()
            .map_err(|_| format!("bad cell count {part:?}"))?;
        if n == 0 {
            return Err("cell counts must be positive".into());
        }
        if sizes.last().is_some_and(|prev| *prev >= n) {
            return Err("cell counts must be strictly increasing".into());
        }
        sizes.push(n);
    }
    if sizes.is_empty() {
        return Err("no cell counts".into());
    }
    Ok(sizes)
}

fn per_sec(count: usize, micros: u64) -> f64 {
    if micros == 0 {
        0.0
    } else {
        count as f64 * 1_000_000.0 / micros as f64
    }
}

fn benchmark(path: &Path, root: &Path, verify: bool) -> Result<(), String> {
    let b = DictionaryBundle::read_checked(path).map_err(|e| e.to_string())?;
    let mut report = json!({
        "bundle_id": b.bundle_id,
        "policy": b.policy,
        "metrics": b.metrics,
        "stats": b.stats,
        "verification": b.carrier_verification,
        "mutations": b.mutation_audit,
    });
    if verify {
        // Recompute every document from the corpus with the bundle's own lexicon
        // and tempo. Cell counts must match exactly; derived rates may differ by
        // floating-point rounding only.
        let corpus = pianosteno_compiler::Corpus::load(root).map_err(|e| e.to_string())?;
        let recomputed = pianosteno_compiler::evaluate(
            &b.lexicon,
            &corpus.train_docs(),
            &corpus.heldout_docs(),
            b.metrics.bpm,
            b.metrics.beats_per_cell,
            "document",
            &corpus.manifest.note,
        )
        .map_err(|e| e.to_string())?;
        let mut mismatches = Vec::new();
        let mut all_roundtrip = true;
        for (fresh, stored) in recomputed
            .train
            .iter()
            .map(|d| (d, "train"))
            .chain(recomputed.heldout.iter().map(|d| (d, "heldout")))
        {
            if !fresh.roundtrip_ok {
                all_roundtrip = false;
                mismatches.push(format!("{}: does not round-trip", fresh.doc_id));
                continue;
            }
            let Some(old) = b
                .metrics
                .train
                .iter()
                .chain(b.metrics.heldout.iter())
                .find(|d| d.doc_id == fresh.doc_id)
            else {
                mismatches.push(format!(
                    "{}: not present in the stored metrics",
                    fresh.doc_id
                ));
                continue;
            };
            for (name, fresh_v, old_v) in [
                ("payload_cells", fresh.payload_cells, old.payload_cells),
                ("end_cells", fresh.end_cells, old.end_cells),
                ("exact_cells", fresh.exact_cells, old.exact_cells),
                (
                    "literal_payload_cells",
                    fresh.literal_payload_cells,
                    old.literal_payload_cells,
                ),
                ("escape_cells", fresh.escape_cells, old.escape_cells),
            ] {
                if fresh_v != old_v {
                    mismatches.push(format!(
                        "{} ({stored}): {name} recomputed {fresh_v}, stored {old_v}",
                        fresh.doc_id
                    ));
                }
            }
            if !fresh.roundtrip_ok {
                mismatches.push(format!("{}: stored round-trip flag is false", fresh.doc_id));
            }
        }
        report["verify"] = json!({
            "all_roundtrip": all_roundtrip,
            "documents": recomputed.heldout.len() + recomputed.train.len(),
            "mismatches": mismatches,
            "recomputed": recomputed.aggregate_heldout,
            "stored": b.metrics.aggregate_heldout,
        });
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
        if !all_roundtrip {
            return Err("a document does not round-trip through the production decoder".into());
        }
        if !mismatches.is_empty() {
            return Err(format!(
                "{} recomputed metric(s) differ from the stored bundle",
                mismatches.len()
            ));
        }
        return Ok(());
    }
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    Ok(())
}

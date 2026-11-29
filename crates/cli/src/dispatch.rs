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
        Cmd::Benchmark { bundle } => benchmark(&bundle),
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
        }
        | Cmd::Replay {
            replay,
            profile,
            lexicon,
            json,
        } => decode(&replay, &profile, lexicon.as_deref(), json),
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
    let b = DictionaryBundle::read(path).map_err(|e| e.to_string())?;
    let r = verify_bundle(&b);
    println!("{}", serde_json::to_string_pretty(&r).unwrap());
    if r.valid {
        Ok(())
    } else {
        Err("bundle failed verification".into())
    }
}

fn benchmark(path: &Path) -> Result<(), String> {
    let b = DictionaryBundle::read(path).map_err(|e| e.to_string())?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "bundle_id": b.bundle_id,
            "policy": b.policy,
            "metrics": b.metrics,
            "stats": b.stats,
            "verification": b.carrier_verification,
            "mutations": b.mutation_audit,
        }))
        .unwrap()
    );
    Ok(())
}

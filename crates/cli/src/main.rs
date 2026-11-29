//! PianoSteno command line: deterministic encode/decode/replay, device
//! diagnostics, compilation and independent validation.

use clap::{Parser, Subcommand};
use pianosteno_carrier::{Carrier, CarrierKind};
use pianosteno_compiler::{compile_and_write, verify_bundle, DictionaryBundle};
use pianosteno_editor::Document;
use pianosteno_engine::{authorized_cells, Engine, EngineConfig, EngineEffect};
use pianosteno_midi_io::replay::{fixture_from_cells, ReplayBuildConfig, ReplayFixture};
use pianosteno_midi_io::write_score_smf;
use pianosteno_model::{Micros, SourceCaps, TokenKind};
use pianosteno_stenocode::{parse_frequency_tsv, Codec, Lexicon};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "pianosteno",
    version,
    about = "Offline musical stenography research prototype"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List ALSA sequencer MIDI ports.
    Ports {
        #[arg(long)]
        json: bool,
    },
    /// Monitor one ALSA port for N seconds (no text side effects).
    Monitor {
        /// client:port, e.g. 128:0 (discover with `ports`).
        port: String,
        #[arg(long, default_value_t = 5)]
        seconds: u64,
        #[arg(long)]
        json: bool,
    },
    /// Exhaustively verify a carrier's finite graph and mutation model.
    VerifyProfile {
        #[arg(long, default_value = "R3")]
        profile: String,
    },
    /// Encode exact UTF-8 text into musical cells and optional MIDI/replay.
    Encode {
        #[arg(long, conflicts_with = "text_file")]
        text: Option<String>,
        #[arg(long, value_name = "FILE")]
        text_file: Option<PathBuf>,
        #[arg(long, default_value = "R3")]
        profile: String,
        #[arg(long, value_name = "FILE", help = "lexicon JSON or compiled bundle")]
        lexicon: Option<PathBuf>,
        #[arg(long, default_value_t = 72)]
        bpm: u16,
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        midi: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        replay: Option<PathBuf>,
    },
    /// Decode a replay fixture through the deterministic engine.
    Decode {
        #[arg(long, value_name = "FILE")]
        replay: PathBuf,
        #[arg(long, default_value = "R3")]
        profile: String,
        #[arg(long, value_name = "FILE")]
        lexicon: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Alias for `decode` with the virtual fixed clock.
    Replay {
        #[arg(long, value_name = "FILE")]
        replay: PathBuf,
        #[arg(long, default_value = "R3")]
        profile: String,
        #[arg(long, value_name = "FILE")]
        lexicon: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Validate the reference SATB grammar and the carrier's phase progression.
    VerifyHarmony,
    /// Compile compared dictionaries and write versioned bundles.
    Compile {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long, default_value = "profiles")]
        out: PathBuf,
        #[arg(long, default_value_t = 42)]
        seed: u64,
        #[arg(long, default_value_t = 30)]
        iterations: usize,
        #[arg(long, default_value_t = 72)]
        bpm: u16,
    },
    /// Independently validate a compiled bundle.
    ValidateBundle {
        #[arg(long, value_name = "FILE")]
        bundle: PathBuf,
    },
    /// Print held-out metrics from a compiled bundle.
    Benchmark {
        #[arg(long, value_name = "FILE")]
        bundle: PathBuf,
    },
    /// Generate a replay fixture from a text using the reference lexicon.
    Demo {
        #[arg(long, default_value = "я не знаю.")]
        text: String,
        #[arg(long, default_value = "R3")]
        profile: String,
        #[arg(long, default_value_t = 72)]
        bpm: u16,
        #[arg(long, default_value = "target/demo.replay.jsonl")]
        out: PathBuf,
    },
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), String> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Ports { json: _ } => {
            #[cfg(target_os = "linux")]
            {
                match pianosteno_midi_io::alsa::list_ports() {
                    Ok(ports) => {
                        println!("{}", serde_json::to_string_pretty(&ports).unwrap());
                        Ok(())
                    }
                    Err(e) => {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({"error": e.to_string()})).unwrap()
                        );
                        Err(e.to_string())
                    }
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                Err("ALSA ports are only implemented on Linux".into())
            }
        }
        Cmd::Monitor {
            port,
            seconds,
            json,
        } => monitor(&port, seconds, json),
        Cmd::VerifyProfile { profile } => verify_profile(&profile),
        Cmd::Encode {
            text,
            text_file,
            profile,
            lexicon,
            bpm,
            out,
            midi,
            replay,
        } => {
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
        Cmd::VerifyHarmony => verify_harmony(),
        Cmd::Compile {
            root,
            out,
            seed,
            iterations,
            bpm,
        } => {
            let report =
                compile_and_write(&root, &out, seed, iterations, bpm).map_err(|e| e.to_string())?;
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
            Ok(())
        }
        Cmd::ValidateBundle { bundle } => {
            let b = DictionaryBundle::read(&bundle).map_err(|e| e.to_string())?;
            let r = verify_bundle(&b);
            println!("{}", serde_json::to_string_pretty(&r).unwrap());
            if r.valid {
                Ok(())
            } else {
                Err("bundle failed verification".into())
            }
        }
        Cmd::Benchmark { bundle } => {
            let b = DictionaryBundle::read(&bundle).map_err(|e| e.to_string())?;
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
        Cmd::Demo {
            text,
            profile,
            bpm,
            out,
        } => {
            let lex = reference_lexicon()?;
            encode(
                &text,
                &profile,
                Some(&write_reference_lexicon(&lex)?),
                bpm,
                None,
                None,
                Some(&out),
            )
        }
    }
}

fn kind(profile: &str) -> Result<CarrierKind, String> {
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

fn load_lexicon(path: Option<&Path>) -> Result<Lexicon, String> {
    let Some(p) = path else {
        return reference_lexicon();
    };
    let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if v.get("lexicon").is_some() {
        let bundle: DictionaryBundle = serde_json::from_value(v).map_err(|e| e.to_string())?;
        bundle.validate_hash().map_err(|e| e.to_string())?;
        Ok(bundle.lexicon)
    } else {
        serde_json::from_value(v).map_err(|e| e.to_string())
    }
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
    let summary = json!({
        "text": text,
        "profile": kind.profile_id(),
        "digits": digits,
        "cells": cells.len(),
        "bpm": bpm,
        "duration_s": cells.len() as f64 * kind.beats_per_cell() as f64 * 60.0 / bpm as f64,
        "score_notes": score.notes.len(),
        "codebook_sha256": engine.carrier_hash().map(|h| h.to_hex()).unwrap_or_default(),
        "lexicon_sha256": lex.content_hash().map(|h| h.to_hex()).unwrap_or_default(),
    });
    if let Some(p) = out {
        atomic_write(
            p,
            &serde_json::to_vec_pretty(&summary).map_err(|e| e.to_string())?,
        )?;
    }
    if let Some(p) = midi {
        write_score_smf(&score, p).map_err(|e| e.to_string())?;
    }
    if let Some(p) = replay {
        let cfg = ReplayBuildConfig {
            session: "cli-encode".into(),
            profile_id: kind.profile_id().into(),
            codebook_sha256: summary["codebook_sha256"].as_str().unwrap_or("").into(),
            lexicon_sha256: summary["lexicon_sha256"].as_str().unwrap_or("").into(),
            bpm,
            origin_us: 0,
            jitter_us: 0,
            drop_note_on: 0,
            duplicate_note_on: 0,
            seed: 42,
            velocity_rng: false,
        };
        let f = fixture_from_cells(&authorized_cells(&cells), kind.slots_per_cell(), &cfg)
            .map_err(|e| e.to_string())?;
        atomic_write(p, f.to_jsonl().map_err(|e| e.to_string())?.as_bytes())?;
    }
    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
    Ok(())
}

fn decode(
    path: &Path,
    profile: &str,
    lexicon: Option<&Path>,
    json_out: bool,
) -> Result<(), String> {
    let kind = kind(profile)?;
    let lex = load_lexicon(lexicon)?;
    let fixture = ReplayFixture::from_path(path).map_err(|e| e.to_string())?;
    let bpm = (fixture.header.bpm_milli / 1000).clamp(1, 400) as u16;
    if fixture.header.profile_id != kind.profile_id() {
        return Err(format!(
            "replay profile {} does not match requested {}",
            fixture.header.profile_id,
            kind.profile_id()
        ));
    }
    let config = EngineConfig {
        bpm,
        source_filter: Some(0),
        ..EngineConfig::strict(kind, bpm)
    };
    let mut engine = Engine::new(config.clone(), lex).map_err(|e| e.to_string())?;
    let mut doc = Document::new();
    let mut effects = Vec::new();
    effects.extend(engine.start(Micros(fixture.header.origin_us), fixture.caps()));
    for ev in &fixture.events {
        effects.extend(engine.step(*ev));
    }
    let cell_us = 30_000_000u64 / bpm as u64 * kind.slots_per_cell() as u64;
    effects.extend(
        engine.tick(Micros(
            fixture
                .end_us
                .0
                .saturating_add(cell_us + config.clock_window_us),
        )),
    );
    for e in &effects {
        if let EngineEffect::Text { action, .. } = e {
            doc.apply(action.clone()).map_err(|x| x.to_string())?;
        }
    }
    let finished = engine.state() == pianosteno_engine::EngineState::Finished;
    let result = json!({
        "text": doc.text(),
        "finished": finished,
        "state": engine.snapshot(),
        "effects": effects,
        "actions": doc.journal().len(),
    });
    if json_out {
        println!("{}", serde_json::to_string_pretty(&result).unwrap());
    } else {
        println!("{}", doc.text());
    }
    if !finished {
        return Err("replay did not reach an explicit END; session remains incomplete".into());
    }
    Ok(())
}

fn verify_harmony() -> Result<(), String> {
    use pianosteno_harmony::{
        reference_satb, validate_progression, validate_satb_progression, HarmonyProfile,
    };
    use pianosteno_model::HarmonicFunction;
    let profile = HarmonyProfile::c_major_reference();
    let satb = validate_satb_progression(&reference_satb(), &profile).map_err(|e| e.to_string())?;
    let progression = validate_progression(
        &[
            HarmonicFunction::Tonic,
            HarmonicFunction::Subdominant,
            HarmonicFunction::Dominant,
            HarmonicFunction::TonicClose,
        ],
        false,
    );
    let ok = satb.accepted() && progression.accepted();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "valid": ok,
            "reference_satb": satb,
            "reference_phase_progression": progression,
            "qualification": "finite symbolic rules H-01..H-09; not a universal harmony theory and not human review"
        }))
        .unwrap()
    );
    if ok {
        Ok(())
    } else {
        Err("harmony validation failed".into())
    }
}

fn verify_profile(profile: &str) -> Result<(), String> {
    let kind = kind(profile)?;
    let c = Carrier::new(kind);
    let v = c.verify().map_err(|e| e.to_string())?;
    let m = c.mutation_audit().map_err(|e| e.to_string())?;
    let expected = match kind {
        CarrierKind::P2 => (192, 1024, 416, 22528, 36192, 96),
        CarrierKind::R3 => (320, 1024, 544, 33792, 47328, 0),
    };
    let ok = (
        v.internal_steps,
        v.adjacent_cell_pairs,
        m.rejected_single_note_deletions,
        m.rejected_single_note_insertions,
        m.rejected_same_slot_pitch_substitutions,
        m.undetected_single_note_slot_shifts,
    ) == expected;
    let out = json!({
        "valid": ok,
        "carrier": kind.to_string(),
        "verification": v,
        "mutations": m,
        "expected": {
            "internal_steps": expected.0,
            "adjacent_cell_pairs": expected.1,
            "rejected_deletions": expected.2,
            "rejected_insertions": expected.3,
            "rejected_substitutions": expected.4,
            "known_undetected_slot_shifts": expected.5,
        },
        "qualification": "symbolic carrier graph and declared mutation model only; no hardware or human performance"
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
    if ok {
        Ok(())
    } else {
        Err("carrier verification counts do not match the reference experiment".into())
    }
}

fn monitor(port: &str, seconds: u64, json_out: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let (client, p) = port
            .split_once(':')
            .ok_or_else(|| "port must be client:port".to_string())?;
        let client: u8 = client.parse().map_err(|_| "bad client id")?;
        let p: u8 = p.parse().map_err(|_| "bad port id")?;
        let (tx, mut rx) = pianosteno_midi_io::bounded_queue(4096);
        let mut session = pianosteno_midi_io::alsa::open_input(Some((client, p)), tx, 0)
            .map_err(|e| e.to_string())?;
        let start = std::time::Instant::now();
        let mut seen = 0usize;
        while start.elapsed().as_secs() < seconds {
            for ev in rx.drain(256) {
                seen += 1;
                if json_out {
                    println!("{}", serde_json::to_string(&ev).unwrap());
                } else {
                    println!("{:>10} {:?}", ev.t_us.0, ev.message);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let metrics = rx.metrics();
        session.stop();
        eprintln!("captured {seen} events; queue metrics {metrics:?}");
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (port, seconds, json_out);
        Err("ALSA monitor is only implemented on Linux".into())
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}

// Keep the synthetic-source marker visible in encode summaries.
#[allow(dead_code)]
fn source_caps(qwerty: bool) -> SourceCaps {
    if qwerty {
        SourceCaps::qwerty()
    } else {
        SourceCaps::replay()
    }
}

#[allow(dead_code)]
fn token_kind(_: TokenKind) {}

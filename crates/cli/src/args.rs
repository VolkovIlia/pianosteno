//! Command-line arguments.

use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "pianosteno",
    version,
    about = "Offline musical stenography research prototype"
)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand)]
pub enum Cmd {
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
    /// Open a virtual ALSA input and decode live notes to text.
    Listen {
        #[arg(long, default_value_t = 30)]
        seconds: u64,
        #[arg(long, default_value = "R3")]
        profile: String,
        #[arg(long, default_value_t = 40)]
        bpm: u16,
        #[arg(long, value_name = "FILE")]
        lexicon: Option<PathBuf>,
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
        /// Exit 0 even when the session never reached an explicit END.
        #[arg(long)]
        allow_incomplete: bool,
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
        #[arg(long)]
        allow_incomplete: bool,
    },
    /// Measure session-scale work on synthetic input of increasing size.
    ScaleBench {
        /// Comma-separated cell counts, strictly increasing.
        #[arg(long, default_value = "1000,10000,100000")]
        cells: String,
        /// Fail unless every size produces identical output for the same text.
        #[arg(long)]
        check: bool,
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
    /// Load and verify the pinned CC0 music corpus, print statistics.
    MusicScan {
        #[arg(long, default_value = ".")]
        root: PathBuf,
    },
    /// Print held-out metrics from a compiled bundle.
    Benchmark {
        #[arg(long, value_name = "FILE")]
        bundle: PathBuf,
        /// Corpus root used to recompute every document.
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// Recompute all metrics from the corpus and fail on any mismatch.
        #[arg(long)]
        verify: bool,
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

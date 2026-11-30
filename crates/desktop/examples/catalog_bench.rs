//! Paired benchmark for the two catalog ranking implementations.
//!
//! `catalog_bench full [iterations]` is the baseline (collect all matches, sort,
//! truncate). `catalog_bench bounded [iterations]` is the candidate (single scan
//! with bounded top-k insertion). Both print the same digest so the output is a
//! correctness oracle, and only the implementation name is differenced by argv.

use pianosteno_desktop::catalog::Catalog;
use pianosteno_stenocode::{parse_frequency_tsv, Lexicon};
use std::io::Read;
use std::path::PathBuf;

fn fixture_path() -> PathBuf {
    let candidates = [
        std::env::var_os("PIANOSTENO_FIXTURES_DIR").map(PathBuf::from),
        Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")),
        Some(PathBuf::from("fixtures")),
    ];
    for dir in candidates.into_iter().flatten() {
        let path = dir.join("frequency_sample.tsv");
        if path.is_file() {
            return path;
        }
    }
    panic!("frequency_sample.tsv not found; set PIANOSTENO_FIXTURES_DIR");
}

/// Read the lexicon from stdin when the runner feeds the workload file, else
/// from the packaged fixture directory. Both paths parse the same TSV bytes.
fn lexicon_text() -> String {
    let mut stdin = String::new();
    if std::io::stdin().read_to_string(&mut stdin).is_ok() && stdin.contains('\t') {
        return stdin;
    }
    std::fs::read_to_string(fixture_path()).expect("fixture readable")
}

fn load_catalog() -> Catalog {
    let text = lexicon_text();
    let lexicon = Lexicon::reference_from_rows(&parse_frequency_tsv(&text)).expect("fixture valid");
    Catalog::from_lexicon(&lexicon)
}

fn queries(cat: &Catalog) -> Vec<String> {
    let mut out: Vec<String> = vec![
        String::new(),
        "0".into(),
        "F".into(),
        "я".into(),
        "не".into(),
        "Пробел".into(),
        "привет".into(),
        "zzzz".into(),
        "ё".into(),
        " ".into(),
        ".".into(),
    ];
    let step = (cat.len() / 48).max(1);
    for (i, entry) in cat.iter().enumerate().step_by(step).take(48) {
        let _ = i;
        out.push(entry.literal.clone());
        if let Some(first) = entry.literal.chars().next() {
            out.push(first.to_string());
        }
    }
    out
}

fn digest(hits: &[&pianosteno_desktop::catalog::CatalogEntry], acc: &mut u64) {
    for h in hits {
        for b in h.code.bytes().chain(h.literal.bytes()) {
            *acc ^= b as u64;
            *acc = acc.wrapping_mul(0x100_0000_01b3);
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let implementation = args.next().unwrap_or_else(|| "bounded".into());
    let iterations: usize = args.next().and_then(|v| v.parse().ok()).unwrap_or(500);
    let cat = load_catalog();
    let probes = queries(&cat);
    let mut acc: u64 = 0xcbf2_9ce4_8422_2325;
    let started = std::time::Instant::now();
    for _ in 0..iterations {
        for q in &probes {
            match implementation.as_str() {
                "full" => digest(&cat.search_full_sort(q, 12), &mut acc),
                "bounded" => digest(&cat.search(q, 12), &mut acc),
                other => {
                    eprintln!("unknown implementation {other}");
                    std::process::exit(2);
                }
            }
        }
    }
    let elapsed = started.elapsed();
    // Timing is diagnostics only: stdout is the deterministic correctness
    // oracle that both implementations must match byte for byte.
    eprintln!("elapsed_ns={}", elapsed.as_nanos());
    println!(
        "digest={acc:016x} queries={} iterations={iterations}",
        probes.len()
    );
}

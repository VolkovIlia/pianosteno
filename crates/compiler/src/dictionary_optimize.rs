//! Transition-aware swap optimizer and boundary-cost proxy over the R3 carrier.

use pianosteno_carrier::{Carrier, CarrierKind};
use pianosteno_model::{Digit, Error, Phase, Result, TokenKind};
use pianosteno_stenocode::Lexicon;
use std::collections::BTreeMap;

use pianosteno_midi_io::replay::XorShift64;

/// Average right-hand center and span of a code over all four starting phases.
/// This is an offline ergonomic proxy derived from actual cell pitches; it is
/// not a measurement of human motor cost. R3's outer anchors are fixed, so
/// using first/last pitches alone would make every assignment look identical.
fn code_boundary(carrier: &Carrier, code: &str) -> Result<(f64, f64)> {
    let mut center = 0.0;
    let mut span = 0.0;
    let n = code.chars().count();
    for start in 0..4u8 {
        let first = Digit::from_hex(code.chars().next().unwrap())
            .ok_or_else(|| Error::Optimizer(format!("bad code {code}")))?;
        let last = Digit::from_hex(code.chars().last().unwrap())
            .ok_or_else(|| Error::Optimizer(format!("bad code {code}")))?;
        let _ = (first, last);
        let mut notes = Vec::new();
        for (i, ch) in code.chars().enumerate() {
            let d =
                Digit::from_hex(ch).ok_or_else(|| Error::Optimizer(format!("bad code {code}")))?;
            let cell = carrier.cell(Phase((start as usize + i) as u8 % 4), d)?;
            notes.extend(cell.right.iter().map(|p| *p as f64));
        }
        if !notes.is_empty() {
            center += notes.iter().sum::<f64>() / notes.len() as f64;
            let lo = notes.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = notes.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            span += hi - lo;
        }
        let _ = n;
    }
    Ok((center / 4.0, span / 4.0))
}

/// Boundary cost between two word codes inside the R3 carrier. Lower is better.
pub fn boundary_cost(lexicon: &Lexicon, bigrams: &BTreeMap<(String, String), u64>) -> Result<f64> {
    let carrier = Carrier::new(CarrierKind::R3);
    let mut code_of: BTreeMap<&str, (&str, f64, f64)> = BTreeMap::new();
    for e in &lexicon.entries {
        if e.kind != TokenKind::Word {
            continue;
        }
        let (en, ex) = code_boundary(&carrier, &e.code)?;
        code_of.insert(e.literal.as_str(), (e.code.as_str(), en, ex));
    }
    let mut cost = 0.0;
    for ((a, b), f) in bigrams {
        if let (Some((_, ca, sa)), Some((_, cb, sb))) =
            (code_of.get(a.as_str()), code_of.get(b.as_str()))
        {
            cost += *f as f64 * ((ca - cb).abs() + sa + sb + 12.0);
        }
    }
    Ok(cost)
}

pub(super) fn optimize_swaps(
    lexicon: &mut Lexicon,
    bigrams: &BTreeMap<(String, String), u64>,
    seed: u64,
    iterations: usize,
) -> Result<(f64, f64, usize)> {
    let before = boundary_cost(lexicon, bigrams)?;
    let idx = swap_candidates(lexicon, bigrams);
    let mut rng = XorShift64(seed | 1);
    let mut best = before;
    let mut accepted = 0usize;
    for _ in 0..iterations {
        if idx.len() < 2 {
            break;
        }
        let (a, b) = pick_pair(&idx, &mut rng);
        if a == b || lexicon.entries[a].code.len() != lexicon.entries[b].code.len() {
            continue;
        }
        swap_literals(lexicon, a, b);
        let cost = boundary_cost(lexicon, bigrams)?;
        if cost + 1e-9 < best {
            best = cost;
            accepted += 1;
        } else {
            swap_literals(lexicon, a, b);
        }
    }
    lexicon.entries.sort_by(|a, b| a.code.cmp(&b.code));
    lexicon.validate()?;
    Ok((before, best, accepted))
}

// Focus swaps on words that actually occur in training bigrams. Random swaps
// across all 25k slots almost never touch a useful pair.
fn swap_candidates(lexicon: &Lexicon, bigrams: &BTreeMap<(String, String), u64>) -> Vec<usize> {
    let mut weight: BTreeMap<&str, u64> = BTreeMap::new();
    for ((a, b), f) in bigrams {
        *weight.entry(a.as_str()).or_insert(0) += *f;
        *weight.entry(b.as_str()).or_insert(0) += *f;
    }
    let mut idx: Vec<usize> = lexicon
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind == TokenKind::Word && (e.code.len() == 3 || e.code.len() == 5))
        .map(|(i, _)| i)
        .collect();
    // Only the long and extension tiers participate; direct/short semantics are
    // frequency-first by product policy.
    idx.sort_by_key(|i| {
        let e = &lexicon.entries[*i];
        (
            std::cmp::Reverse(*weight.get(e.literal.as_str()).unwrap_or(&0)),
            e.code.clone(),
        )
    });
    idx.truncate(600);
    idx
}

fn pick_pair(idx: &[usize], rng: &mut XorShift64) -> (usize, usize) {
    let a = idx[rng.bounded(idx.len() as u64) as usize];
    let b = idx[rng.bounded(idx.len() as u64) as usize];
    (a, b)
}

fn swap_literals(lexicon: &mut Lexicon, a: usize, b: usize) {
    let wa = lexicon.entries[a].literal.clone();
    let wb = lexicon.entries[b].literal.clone();
    lexicon.entries[a].literal = wb;
    lexicon.entries[b].literal = wa;
}

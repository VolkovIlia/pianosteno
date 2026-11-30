//! The reference shortest-path encoder. `encode_body` and `encode_segments`
//! share this one planner, so the hex body has exactly one production encoder.

use crate::codec::{close_padding, Codec};
use crate::lexicon::{is_cadence_literal, CADENCE};
use pianosteno_model::{Error, Result};

/// DP decision for one (text position, phase). The code and literal strings are
/// reconstructed after the DP, so the inner loop allocates nothing.
#[derive(Debug, Clone, Copy)]
struct Step {
    /// Index into `lexicon.entries`, or `FALLBACK` for the F1 escape.
    entry: u32,
    pad: u8,
    next_phase: u8,
    lit_chars: u32,
}

const FALLBACK: u32 = u32::MAX;

/// The universal F1 escape for the character at one text position.
struct Fallback {
    code: String,
    literal: String,
    cadence: bool,
}

impl Fallback {
    fn at(ch: char) -> Self {
        Fallback {
            code: format!("F1{:06X}", ch as u32),
            literal: ch.to_string(),
            cadence: CADENCE.contains(ch),
        }
    }
}

/// One chosen step: the emitted `code` (cadence padding inside), the `literal`
/// it consumes, and the phase after it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PlannedStep {
    code: String,
    literal: String,
    phase_after: u8,
}

/// One encoded slice of the input text, as planned by the reference DP.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EncodedSegment {
    /// Hex outline for this slice, cadence padding included.
    pub code: String,
    /// The exact input text this slice consumes.
    pub literal: String,
    /// Always `0`: cadence padding is inside `code`, not a separate bridge cell.
    pub bridge_cells: u8,
    /// Phase after this slice: `(previous phase + code.len()) % 4`.
    pub phase_after: u8,
}

impl Codec {
    /// Exact reference encoding with shortest-path DP over text position and
    /// phase. Tie-break is `(cost, code, literal, pad, next_phase)`.
    pub fn encode(&self, text: &str) -> Result<String> {
        let (mut body, end) = self.encode_parts(text)?;
        body.push_str(&end);
        Ok(body)
    }

    /// Body and `F0` terminator separately. Metrics must count them apart: the
    /// terminator is not part of the text payload.
    pub fn encode_parts(&self, text: &str) -> Result<(String, String)> {
        let (body, phase) = self.encode_body(text, 0)?;
        let mut end = String::from("F0");
        for _ in 0..close_padding((phase + 2) % 4) {
            end.push('0');
        }
        Ok((body, end))
    }

    /// Encode a text segment starting at an arbitrary phase, without the final
    /// F0. Returns the body and the phase after it: exactly the concatenation
    /// of [`Codec::encode_segments`] codes.
    pub fn encode_body(&self, text: &str, start_phase: u8) -> Result<(String, u8)> {
        let mut out = String::new();
        let mut phase = start_phase % 4;
        for segment in self.encode_segments(text, start_phase)? {
            out.push_str(&segment.code);
            phase = segment.phase_after;
        }
        Ok((out, phase))
    }

    /// The same encoding as [`Codec::encode_body`], one segment per chosen
    /// token, so a caller can plan a gesture without splitting hex by hand.
    pub fn encode_segments(&self, text: &str, start_phase: u8) -> Result<Vec<EncodedSegment>> {
        let steps = self.plan_steps(text, start_phase)?;
        Ok(steps
            .into_iter()
            .map(|step| EncodedSegment {
                code: step.code,
                literal: step.literal,
                bridge_cells: 0,
                phase_after: step.phase_after,
            })
            .collect())
    }

    fn plan_steps(&self, text: &str, start_phase: u8) -> Result<Vec<PlannedStep>> {
        let chars: Vec<char> = text.chars().collect();
        let best = self.plan_table(&chars)?;
        let mut steps = Vec::new();
        let mut i = 0usize;
        let mut p = (start_phase % 4) as usize;
        while i < chars.len() {
            let missing = || Error::Codec(format!("no path at char {i}, phase {p}"));
            let step = best[i][p].ok_or_else(missing)?;
            let (mut code, literal) = match step.entry {
                FALLBACK => (format!("F1{:06X}", chars[i] as u32), chars[i].to_string()),
                entry => {
                    let e = &self.lexicon.entries[entry as usize];
                    (e.code.clone(), e.literal.clone())
                }
            };
            for _ in 0..step.pad {
                code.push('0');
            }
            steps.push(PlannedStep {
                code,
                literal,
                phase_after: step.next_phase,
            });
            i += step.lit_chars as usize;
            p = step.next_phase as usize;
        }
        Ok(steps)
    }

    /// Cost table over (position, phase) and the chosen step at every cell.
    fn plan_table(&self, chars: &[char]) -> Result<Vec<[Option<Step>; 4]>> {
        let n = chars.len();
        let mut cost = vec![[0u64; 4]; n + 1];
        let mut best = vec![[None; 4]; n + 1];
        let mut entries: Vec<u32> = Vec::new();
        for i in (0..n).rev() {
            // Only entries that really start here, plus the universal escape.
            self.matching_entries(chars, i, &mut entries);
            let fallback = Fallback::at(chars[i]);
            // A pathological caller could request phase >= 4; normalize to the
            // only four semantic phases.
            for p in 0..4u8 {
                let (total, entry, pad, q) = self.choose_step(i, p, &entries, &fallback, &cost)?;
                cost[i][p as usize] = total;
                best[i][p as usize] = Some(Step {
                    entry,
                    pad: pad as u8,
                    next_phase: q,
                    lit_chars: match entry {
                        FALLBACK => 1,
                        e => self.lexicon.entries[e as usize].literal.chars().count() as u32,
                    },
                });
            }
        }
        Ok(best)
    }

    /// Best step leaving char `i` in phase `p`: `(cost, entry, pad, next_phase)`.
    fn choose_step(
        &self,
        i: usize,
        p: u8,
        entries: &[u32],
        fallback: &Fallback,
        cost: &[[u64; 4]],
    ) -> Result<(u64, u32, usize, u8)> {
        let mut chosen: Option<(u64, u32, usize, u8)> = None;
        for entry in entries.iter().copied().chain(std::iter::once(FALLBACK)) {
            let (code_len, lit_chars, cadence) = if entry == FALLBACK {
                (fallback.code.len(), 1usize, fallback.cadence)
            } else {
                let e = &self.lexicon.entries[entry as usize];
                (
                    e.code.len(),
                    e.literal.chars().count(),
                    is_cadence_literal(&e.literal),
                )
            };
            let after = ((p as usize + code_len) % 4) as u8;
            let pad = if cadence { close_padding(after) } else { 0 };
            let q = ((after as usize + pad) % 4) as u8;
            let c = (code_len + pad) as u64;
            let total = c
                .checked_add(cost[i + lit_chars][q as usize])
                .ok_or_else(|| Error::Codec("cost overflow".into()))?;
            let candidate = (total, entry, pad, q);
            chosen = Some(match chosen {
                None => candidate,
                Some(cur) => {
                    if self.better_entry(&candidate, &cur, &fallback.code, &fallback.literal) {
                        candidate
                    } else {
                        cur
                    }
                }
            });
        }
        chosen.ok_or_else(|| Error::Codec("no encoding option".into()))
    }

    /// Documented tie-break: `(cost, code, literal, pad, next_phase)`.
    fn better_entry(
        &self,
        candidate: &(u64, u32, usize, u8),
        current: &(u64, u32, usize, u8),
        fallback_code: &str,
        fallback_literal: &str,
    ) -> bool {
        let (code_a, literal_a) = self.entry_text(candidate.1, fallback_code, fallback_literal);
        let (code_b, literal_b) = self.entry_text(current.1, fallback_code, fallback_literal);
        (candidate.0, code_a, literal_a, candidate.2, candidate.3)
            < (current.0, code_b, literal_b, current.2, current.3)
    }

    fn entry_text<'a>(
        &'a self,
        entry: u32,
        fallback_code: &'a str,
        fallback_literal: &'a str,
    ) -> (&'a str, &'a str) {
        if entry == FALLBACK {
            (fallback_code, fallback_literal)
        } else {
            let e = &self.lexicon.entries[entry as usize];
            (e.code.as_str(), e.literal.as_str())
        }
    }
}

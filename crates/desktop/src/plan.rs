//! A prepared musical plan: the exact digit sequence for a target text, plus
//! the segments that explain it. A plan never commits text; the engine does.

use crate::catalog::CatalogEntry;
use pianosteno_carrier::{Carrier, Cell};
use pianosteno_model::{Digit, Phase};
use pianosteno_stenocode::{close_padding, is_cadence_literal, Codec};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanSegment {
    pub code: String,
    pub literal: String,
    pub bridge_cells: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub text: String,
    pub digits: String,
    pub start_phase: u8,
    /// Absolute engine cell at which this plan starts. Set by the UI when it
    /// prepares the plan; used only for progress display.
    pub start_cell: u64,
    pub segments: Vec<PlanSegment>,
}

impl Plan {
    /// Exact plan for arbitrary text. Unknown scalars use the universal `F1`
    /// literals chosen by the codec; nothing is guessed.
    pub fn from_text(codec: &Codec, text: &str, start_phase: u8) -> Result<Self, String> {
        let segments = codec
            .encode_segments(text, start_phase)
            .map_err(|e| e.to_string())?;
        let mut digits = String::new();
        let mut out = Vec::with_capacity(segments.len());
        for s in segments {
            digits.push_str(&s.code);
            out.push(PlanSegment {
                code: s.code,
                literal: s.literal,
                bridge_cells: s.bridge_cells,
            });
        }
        Ok(Self {
            text: text.to_string(),
            digits,
            start_phase,
            start_cell: 0,
            segments: out,
        })
    }

    /// Exact plan for one catalog entry: the entry's own code, plus cadence
    /// padding. A word is never re-encoded through a cheaper code here.
    pub fn from_entry(entry: &CatalogEntry, start_phase: u8) -> Self {
        let extra = if is_cadence_literal(&entry.literal) {
            close_padding(start_phase + entry.code.len() as u8)
        } else {
            0
        };
        let digits = format!("{}{}", entry.code, "0".repeat(extra));
        Self {
            text: entry.literal.clone(),
            digits,
            start_phase,
            start_cell: 0,
            segments: vec![PlanSegment {
                code: entry.code.clone(),
                literal: entry.literal.clone(),
                bridge_cells: 0,
            }],
        }
    }

    pub fn len(&self) -> usize {
        self.digits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.digits.is_empty()
    }

    /// Digit expected after `accepted_inside` accepted cells.
    pub fn expected_digit(&self, accepted_inside: usize) -> Option<char> {
        self.digits.chars().nth(accepted_inside)
    }

    /// Phase of the cell at `accepted_inside`: one digit advances one cell.
    pub fn phase_at(&self, accepted_inside: usize) -> u8 {
        ((self.start_phase as usize + accepted_inside) % 4) as u8
    }

    pub fn expected_cell(&self, accepted_inside: usize, carrier: &Carrier) -> Option<Cell> {
        let digit = Digit::from_hex(self.expected_digit(accepted_inside)?)?;
        let phase = Phase::new(self.phase_at(accepted_inside)).ok()?;
        carrier.cell(phase, digit).ok().cloned()
    }

    /// True when every accepted digit matched the plan's prefix.
    pub fn matches_prefix(&self, accepted: &str) -> bool {
        self.digits.starts_with(accepted)
    }

    /// How many characters of the target are fully committed after `accepted`
    /// cells. A segment counts only once all of its digits were accepted.
    pub fn literal_progress(&self, accepted: usize) -> usize {
        let mut cells = 0usize;
        let mut chars = 0usize;
        for seg in &self.segments {
            cells += seg.code.chars().count() + seg.bridge_cells as usize;
            if accepted >= cells {
                chars += seg.literal.chars().count();
            } else {
                break;
            }
        }
        chars
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianosteno_carrier::CarrierKind;
    use pianosteno_stenocode::{parse_frequency_tsv, Lexicon};

    fn codec() -> Codec {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/frequency_sample.tsv"
        ))
        .unwrap();
        Codec::new(Lexicon::reference_from_rows(&parse_frequency_tsv(&text)).unwrap()).unwrap()
    }

    #[test]
    fn text_plan_matches_the_encoder_exactly() {
        let c = codec();
        for phase in 0..4u8 {
            let plan = Plan::from_text(&c, "я не знаю.", phase).unwrap();
            let (digits, _) = c.encode_body("я не знаю.", phase).unwrap();
            assert_eq!(plan.digits, digits);
            assert!(plan.segments.iter().all(|s| s.bridge_cells == 0));
            assert_eq!(
                plan.segments
                    .iter()
                    .map(|s| s.literal.as_str())
                    .collect::<String>(),
                "я не знаю."
            );
        }
    }

    #[test]
    fn entry_plan_uses_the_entry_code_and_cadence_padding() {
        let c = codec();
        let entry = c
            .entry_by_code("0")
            .or_else(|| c.lexicon.entries.first())
            .unwrap();
        let plan = Plan::from_entry(
            &CatalogEntry {
                code: entry.code.clone(),
                literal: entry.literal.clone(),
                kind: entry.kind,
                level: entry.level,
            },
            1,
        );
        assert!(plan.digits.starts_with(&entry.code));
        assert_eq!(
            plan.digits.len(),
            entry.code.len()
                + if is_cadence_literal(&entry.literal) {
                    close_padding(1 + entry.code.len() as u8)
                } else {
                    0
                }
        );
        let carrier = Carrier::new(CarrierKind::R3);
        for i in 0..plan.len() {
            assert!(plan.expected_cell(i, &carrier).is_some(), "cell {i}");
        }
        assert_eq!(plan.phase_at(0), 1);
        assert_eq!(plan.phase_at(4), 1);
    }

    #[test]
    fn invalid_plan_lookup_is_explicit() {
        let plan = Plan::from_text(&codec(), "я", 0).unwrap();
        let carrier = Carrier::new(CarrierKind::R3);
        assert!(plan.expected_cell(plan.len(), &carrier).is_none());
        assert!(plan.expected_digit(plan.len()).is_none());
    }
}

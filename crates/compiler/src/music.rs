//! CC0 OpenScore Lieder corpus loader and statistics.

use pianosteno_model::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MusicEntry {
    pub piece_id: String,
    pub composer: String,
    pub title: String,
    pub part_count: usize,
    pub notes: usize,
    pub mxl_url: String,
    pub mxl_sha256: String,
    pub notes_sha256: String,
    pub license: String,
    pub source: String,
    pub transformation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MusicManifest {
    pub schema_version: u32,
    pub source: String,
    pub repo: String,
    pub revision: String,
    pub license: String,
    pub retrieved_at: String,
    pub transformation: String,
    pub pieces: Vec<MusicEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MusicNote {
    pub part: String,
    pub staff: u8,
    pub voice: String,
    pub onset: u32,
    pub duration: u32,
    pub pitch: u8,
    pub chord: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MusicPiece {
    pub schema_version: u32,
    pub piece_id: String,
    pub composer: String,
    pub title: String,
    pub source: String,
    pub license: String,
    pub source_url: String,
    pub divisions: u32,
    pub parts: BTreeMap<String, String>,
    pub notes: Vec<MusicNote>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicStats {
    pub pieces: usize,
    pub composers: usize,
    pub parts: usize,
    pub notes: usize,
    pub chord_notes: usize,
    pub unique_pitches: usize,
    pub min_pitch: u8,
    pub max_pitch: u8,
    pub total_ticks_480: u64,
    pub mean_duration_ticks: f64,
    pub stepwise_motion: usize,
    pub leaps: usize,
    pub staff_notes: BTreeMap<u8, usize>,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicCorpus {
    pub manifest: MusicManifest,
    pub pieces: Vec<MusicPiece>,
    pub stats: MusicStats,
}

impl MusicCorpus {
    pub fn load(root: &Path) -> Result<Self> {
        let manifest_path = root.join("data/music/manifest.json");
        let manifest: MusicManifest = serde_json::from_slice(&std::fs::read(&manifest_path)?)
            .map_err(|e| Error::Validation(format!("music manifest: {e}")))?;
        if manifest.schema_version != 1 || manifest.license != "CC0-1.0" {
            return Err(Error::Validation(
                "music corpus must be schema 1 and CC0-1.0".into(),
            ));
        }
        if manifest.pieces.len() < 50 {
            return Err(Error::Validation(format!(
                "music corpus has {} pieces, minimum 50",
                manifest.pieces.len()
            )));
        }
        let mut pieces = Vec::with_capacity(manifest.pieces.len());
        for entry in &manifest.pieces {
            let path = root
                .join("data/music")
                .join(format!("{}.jsonl", entry.piece_id));
            let bytes = std::fs::read(&path)?;
            verify(&bytes, &entry.notes_sha256, &path)?;
            let piece: MusicPiece = serde_json::from_slice(&bytes)
                .map_err(|e| Error::Validation(format!("{}: {e}", path.display())))?;
            validate_piece(&piece)?;
            if piece.notes.len() != entry.notes {
                return Err(Error::Validation(format!(
                    "{} note count {} != manifest {}",
                    entry.piece_id,
                    piece.notes.len(),
                    entry.notes
                )));
            }
            pieces.push(piece);
        }
        let stats = stats(&manifest, &pieces);
        Ok(MusicCorpus {
            manifest,
            pieces,
            stats,
        })
    }

    pub fn content_hash(&self) -> Result<pianosteno_model::ContentHash> {
        pianosteno_model::canonical_json_hash(self)
    }
}

fn verify(bytes: &[u8], expected: &str, path: &Path) -> Result<()> {
    let mut h = Sha256::new();
    h.update(bytes);
    let got = hex::encode(h.finalize());
    if got != expected.to_ascii_lowercase() {
        return Err(Error::Validation(format!(
            "checksum mismatch for {}: expected {}, got {got}",
            path.display(),
            expected
        )));
    }
    Ok(())
}

pub fn validate_piece(piece: &MusicPiece) -> Result<()> {
    if piece.schema_version != 1 || piece.divisions != 480 {
        return Err(Error::Validation(format!(
            "{}: unsupported schema/divisions",
            piece.piece_id
        )));
    }
    if piece.license != "CC0-1.0" || piece.source != "OpenScore Lieder Corpus" {
        return Err(Error::Validation(format!(
            "{}: license/source mismatch",
            piece.piece_id
        )));
    }
    if piece.notes.is_empty() {
        return Err(Error::Validation(format!(
            "{}: empty piece",
            piece.piece_id
        )));
    }
    for n in &piece.notes {
        if n.pitch > 127 || n.duration == 0 {
            return Err(Error::Validation(format!(
                "{}: invalid note pitch/duration",
                piece.piece_id
            )));
        }
        if !piece.parts.contains_key(&n.part) {
            return Err(Error::Validation(format!(
                "{}: note references unknown part {}",
                piece.piece_id, n.part
            )));
        }
    }
    Ok(())
}

struct Acc {
    pitches: BTreeSet<u8>,
    staff_notes: BTreeMap<u8, usize>,
    notes: usize,
    chord_notes: usize,
    total_ticks: u64,
    total_duration: u64,
    stepwise: usize,
    leaps: usize,
    composers: BTreeSet<String>,
    parts: usize,
}

fn add_motion(list: &mut [&MusicNote], stepwise: &mut usize, leaps: &mut usize) {
    list.sort_by_key(|n| (n.onset, n.pitch));
    for w in list.windows(2) {
        let d = (w[1].pitch as i16 - w[0].pitch as i16).abs();
        if d <= 2 {
            *stepwise += 1;
        } else if d > 4 {
            *leaps += 1;
        }
    }
}

fn add_piece(piece: &MusicPiece, acc: &mut Acc) {
    acc.composers.insert(piece.composer.clone());
    acc.parts += piece.parts.len();
    let mut by_part: BTreeMap<&str, Vec<&MusicNote>> = BTreeMap::new();
    for n in &piece.notes {
        acc.notes += 1;
        acc.pitches.insert(n.pitch);
        *acc.staff_notes.entry(n.staff).or_insert(0) += 1;
        acc.total_duration += n.duration as u64;
        acc.total_ticks = acc.total_ticks.max((n.onset + n.duration) as u64);
        if n.chord {
            acc.chord_notes += 1;
        }
        by_part.entry(n.part.as_str()).or_default().push(n);
    }
    for list in by_part.values_mut() {
        add_motion(list, &mut acc.stepwise, &mut acc.leaps);
    }
}

pub fn stats(manifest: &MusicManifest, pieces: &[MusicPiece]) -> MusicStats {
    let mut acc = Acc {
        pitches: BTreeSet::new(),
        staff_notes: BTreeMap::new(),
        notes: 0,
        chord_notes: 0,
        total_ticks: 0,
        total_duration: 0,
        stepwise: 0,
        leaps: 0,
        composers: BTreeSet::new(),
        parts: 0,
    };
    for p in pieces {
        add_piece(p, &mut acc);
    }
    MusicStats {
        pieces: pieces.len(),
        composers: acc.composers.len(),
        parts: acc.parts,
        notes: acc.notes,
        chord_notes: acc.chord_notes,
        unique_pitches: acc.pitches.len(),
        min_pitch: acc.pitches.first().copied().unwrap_or(0),
        max_pitch: acc.pitches.last().copied().unwrap_or(0),
        total_ticks_480: acc.total_ticks,
        mean_duration_ticks: if acc.notes == 0 {
            0.0
        } else {
            acc.total_duration as f64 / acc.notes as f64
        },
        stepwise_motion: acc.stepwise,
        leaps: acc.leaps,
        staff_notes: acc.staff_notes,
        revision: manifest.revision.clone(),
    }
}

#[cfg(test)]
#[path = "music_tests.rs"]
mod tests;

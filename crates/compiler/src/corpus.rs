//! Reproducible corpus loading with license and checksum manifests.
//!
//! Raw texts are never assumed to be a representative sample. The manifest
//! records source, license, attribution, retrieval date and transformation.
//! Document-level splits happen before any vocabulary statistic is computed.

use pianosteno_model::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRecord {
    pub id: String,
    pub kind: String,
    pub url: String,
    pub retrieved_at: String,
    pub sha256: String,
    pub data_license: String,
    pub attribution: String,
    pub allowed_use: String,
    pub redistribution: String,
    pub transformation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub sources: Vec<SourceRecord>,
    pub frequency_file: String,
    pub text_manifest: String,
    pub train_documents: Vec<String>,
    pub heldout_documents: Vec<String>,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextFileRecord {
    pub file: String,
    pub title: String,
    pub url: String,
    pub sha256: String,
    pub chars: usize,
    pub license: String,
    pub source: String,
    #[serde(default)]
    pub retrieved_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    pub id: String,
    pub title: String,
    pub text: String,
    pub source_id: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Corpus {
    pub manifest: Manifest,
    pub frequency: Vec<pianosteno_stenocode::FrequencyRow>,
    pub documents: BTreeMap<String, Document>,
}

impl Corpus {
    pub fn load(root: &Path) -> Result<Self> {
        let manifest_path = root.join("data/manifest.json");
        let manifest: Manifest = serde_json::from_slice(&std::fs::read(&manifest_path)?)
            .map_err(|e| Error::Validation(format!("manifest: {e}")))?;
        if manifest.schema_version != 1 {
            return Err(Error::Validation(format!(
                "unknown manifest schema {}",
                manifest.schema_version
            )));
        }
        let freq_path = root.join(&manifest.frequency_file);
        let freq_bytes = std::fs::read(&freq_path)?;
        verify_sha(&freq_bytes, &manifest.sources[0].sha256, &freq_path)?;
        let freq_text = String::from_utf8(freq_bytes)
            .map_err(|e| Error::Validation(format!("frequency UTF-8: {e}")))?;
        let frequency = pianosteno_stenocode::parse_frequency_tsv(&freq_text);
        if frequency.is_empty() {
            return Err(Error::Validation("frequency corpus is empty".into()));
        }
        let text_manifest_path = root.join(&manifest.text_manifest);
        let texts: Vec<TextFileRecord> =
            serde_json::from_slice(&std::fs::read(&text_manifest_path)?)
                .map_err(|e| Error::Validation(format!("text manifest: {e}")))?;
        let mut documents = BTreeMap::new();
        for t in texts {
            let p = root.join(&t.file);
            if !p.exists() {
                return Err(Error::Validation(format!(
                    "missing text {}; rerun tools/corpus/fetch_texts.py",
                    p.display()
                )));
            }
            let bytes = std::fs::read(&p)?;
            verify_sha(&bytes, &t.sha256, &p)?;
            let text = String::from_utf8(bytes)
                .map_err(|e| Error::Validation(format!("text UTF-8 {}: {e}", p.display())))?;
            let id = Path::new(&t.file)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("doc")
                .to_string();
            documents.insert(
                id.clone(),
                Document {
                    id,
                    title: t.title,
                    text,
                    source_id: t.source,
                    sha256: t.sha256,
                },
            );
        }
        let c = Corpus {
            manifest,
            frequency,
            documents,
        };
        c.validate_split()?;
        Ok(c)
    }

    pub fn from_parts(
        manifest: Manifest,
        frequency: Vec<pianosteno_stenocode::FrequencyRow>,
        documents: BTreeMap<String, Document>,
    ) -> Result<Self> {
        let c = Corpus {
            manifest,
            frequency,
            documents,
        };
        c.validate_split()?;
        Ok(c)
    }

    fn validate_split(&self) -> Result<()> {
        for id in self
            .manifest
            .train_documents
            .iter()
            .chain(self.manifest.heldout_documents.iter())
        {
            if !self.documents.contains_key(id) {
                return Err(Error::Validation(format!(
                    "manifest references missing document {id}"
                )));
            }
        }
        let mut all = HashSet::new();
        for id in self
            .manifest
            .train_documents
            .iter()
            .chain(self.manifest.heldout_documents.iter())
        {
            if !all.insert(id) {
                return Err(Error::Validation(format!("document {id} appears twice")));
            }
        }
        Ok(())
    }

    pub fn train_docs(&self) -> Vec<&Document> {
        self.manifest
            .train_documents
            .iter()
            .filter_map(|id| self.documents.get(id))
            .collect()
    }

    pub fn heldout_docs(&self) -> Vec<&Document> {
        self.manifest
            .heldout_documents
            .iter()
            .filter_map(|id| self.documents.get(id))
            .collect()
    }

    pub fn combined_word_counts(&self) -> BTreeMap<String, u64> {
        let mut m = BTreeMap::new();
        for r in &self.frequency {
            *m.entry(r.word.clone()).or_insert(0) += r.count;
        }
        for d in self.train_docs() {
            for w in tokenize_words(&d.text) {
                *m.entry(w).or_insert(0) += 1;
            }
        }
        m
    }

    pub fn bigrams(&self) -> BTreeMap<(String, String), u64> {
        let mut m = BTreeMap::new();
        for d in self.train_docs() {
            let words: Vec<String> = tokenize_words(&d.text)
                .into_iter()
                .map(|w| w.to_lowercase())
                .collect();
            for w in words.windows(2) {
                *m.entry((w[0].clone(), w[1].clone())).or_insert(0) += 1;
            }
        }
        m
    }

    pub fn manifest_hash(&self) -> Result<pianosteno_model::ContentHash> {
        pianosteno_model::json_hash(&self.manifest)
    }
}

fn verify_sha(bytes: &[u8], expected: &str, path: &Path) -> Result<()> {
    if expected.is_empty() || expected.starts_with("see ") {
        return Ok(());
    }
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

/// Russian word tokenization for corpus statistics. It preserves case and ё;
/// callers may lowercase only for lookup statistics, never for output.
pub fn tokenize_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        let is_word = c.is_alphabetic() || c == '-' || c == '\u{0301}';
        if is_word {
            cur.push(c);
        } else if !cur.is_empty() {
            let trimmed = cur.trim_matches('-').to_string();
            if !trimmed.is_empty() && trimmed.chars().any(|x| x.is_alphabetic()) {
                out.push(trimmed);
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        let trimmed = cur.trim_matches('-').to_string();
        if !trimmed.is_empty() {
            out.push(trimmed);
        }
    }
    out
}

/// Count exact characters (Unicode scalar values) and word tokens.
pub fn text_stats(text: &str) -> (usize, usize) {
    (text.chars().count(), tokenize_words(text).len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizer_preserves_case_and_hyphen() {
        assert_eq!(
            tokenize_words("Привет, мир-друг! Ёж 123"),
            vec!["Привет", "мир-друг", "Ёж"]
        );
    }

    #[test]
    fn split_rejects_missing_reference() {
        let m = Manifest {
            schema_version: 1,
            sources: vec![],
            frequency_file: "x".into(),
            text_manifest: "y".into(),
            train_documents: vec!["missing".into()],
            heldout_documents: vec![],
            note: String::new(),
        };
        let c = Corpus::from_parts(m, vec![], BTreeMap::new());
        assert!(c.is_err());
    }
}

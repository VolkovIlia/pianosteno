//! Manifest and corpus file reading with checksum verification.

use super::{Document, Manifest, TextFileRecord};
use pianosteno_model::{Error, Result};
use pianosteno_stenocode::FrequencyRow;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

pub(super) fn read_manifest(root: &Path) -> Result<Manifest> {
    let manifest_path = root.join("data/manifest.json");
    let manifest: Manifest = serde_json::from_slice(&std::fs::read(&manifest_path)?)
        .map_err(|e| Error::Validation(format!("manifest: {e}")))?;
    if manifest.schema_version != 1 {
        return Err(Error::Validation(format!(
            "unknown manifest schema {}",
            manifest.schema_version
        )));
    }
    Ok(manifest)
}

pub(super) fn read_frequency(root: &Path, manifest: &Manifest) -> Result<Vec<FrequencyRow>> {
    let freq_path = root.join(&manifest.frequency_file);
    let freq_bytes = std::fs::read(&freq_path)?;
    verify_sha(&freq_bytes, &manifest.sources[0].sha256, &freq_path)?;
    let freq_text = String::from_utf8(freq_bytes)
        .map_err(|e| Error::Validation(format!("frequency UTF-8: {e}")))?;
    let frequency = pianosteno_stenocode::parse_frequency_tsv(&freq_text);
    if frequency.is_empty() {
        return Err(Error::Validation("frequency corpus is empty".into()));
    }
    Ok(frequency)
}

pub(super) fn read_documents(
    root: &Path,
    manifest: &Manifest,
) -> Result<BTreeMap<String, Document>> {
    let text_manifest_path = root.join(&manifest.text_manifest);
    let texts: Vec<TextFileRecord> =
        serde_json::from_slice(&std::fs::read(&text_manifest_path)?)
            .map_err(|e| Error::Validation(format!("text manifest: {e}")))?;
    let mut documents = BTreeMap::new();
    for t in texts {
        let (id, document) = read_document(root, t)?;
        documents.insert(id, document);
    }
    Ok(documents)
}

fn read_document(root: &Path, t: TextFileRecord) -> Result<(String, Document)> {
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
    Ok((
        id.clone(),
        Document {
            id,
            title: t.title,
            text,
            source_id: t.source,
            sha256: t.sha256,
        },
    ))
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

//! Shared filesystem and capability helpers.

use pianosteno_model::{SourceCaps, TokenKind};
use std::path::Path;

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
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

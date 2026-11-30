//! Vocabulary loading: the manifest's `selected` bundle is the only source.
//!
//! There is no implicit fallback to a different bundle, and no filename
//! ordering. A missing or unverifiable production vocabulary blocks input with
//! a visible banner unless the operator explicitly opts into the reference
//! fixture lexicon.

use pianosteno_carrier::CarrierKind;
use pianosteno_compiler::DictionaryBundle;
use pianosteno_stenocode::{parse_frequency_tsv, Lexicon};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Everything the app needs from the selected vocabulary.
#[derive(Debug)]
pub struct Vocabulary {
    pub bundle: DictionaryBundle,
    pub profile: CarrierKind,
    pub lexicon_hash: String,
    pub carrier_hash: String,
}

/// `PIANOSTENO_PROFILES_DIR`, else `<exe dir>/profiles`, else `<cwd>/profiles`.
pub fn resolve_profiles_dir(get: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut tried = Vec::new();
    if let Some(dir) = get("PIANOSTENO_PROFILES_DIR").filter(|d| !d.is_empty()) {
        tried.push(PathBuf::from(dir));
        return tried;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            tried.push(parent.join("profiles"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        tried.push(cwd.join("profiles"));
    }
    tried
}

/// `PIANOSTENO_FIXTURES_DIR`, else `<exe dir>/fixtures`, else `<cwd>/fixtures`.
/// The first existing directory wins; none existing returns the cwd candidate
/// so the caller's error names a concrete path.
pub fn resolve_fixtures_dir(get: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    if let Some(dir) = get("PIANOSTENO_FIXTURES_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    let mut fallback = None;
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let p = parent.join("fixtures");
            if p.is_dir() {
                return p;
            }
            fallback = Some(p);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let p = cwd.join("fixtures");
        if p.is_dir() {
            return p;
        }
        fallback.get_or_insert(p);
    }
    fallback.unwrap_or_else(|| PathBuf::from("fixtures"))
}

pub fn load_vocabulary(get: impl Fn(&str) -> Option<OsString>) -> Result<Vocabulary, String> {
    let candidates = resolve_profiles_dir(get);
    let mut tried = Vec::new();
    for dir in &candidates {
        let manifest = dir.join("manifest.json");
        tried.push(manifest.display().to_string());
        if !manifest.is_file() {
            continue;
        }
        return load_from_manifest(dir, &manifest);
    }
    Err(format!(
        "no profiles/manifest.json found; tried: {}",
        tried.join(", ")
    ))
}

fn load_from_manifest(dir: &Path, manifest_path: &Path) -> Result<Vocabulary, String> {
    let (file, expected_sha) = selected_entry(manifest_path)?;
    let path = dir.join(&file);
    if !path.is_file() {
        return Err(format!(
            "{}: selected bundle {file} is missing",
            manifest_path.display()
        ));
    }
    verify_sha(&path, &expected_sha)?;
    let bundle =
        DictionaryBundle::read_checked(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    vocabulary_from_bundle(bundle, &path)
}

fn selected_entry(manifest_path: &Path) -> Result<(String, String), String> {
    let bytes =
        std::fs::read(manifest_path).map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let manifest: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let selected = manifest.get("selected").ok_or_else(|| {
        format!(
            "{}: no selected bundle; recompile profiles",
            manifest_path.display()
        )
    })?;
    let file = selected
        .get("file")
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("{}: selected entry has no file", manifest_path.display()))?;
    let sha = selected
        .get("sha256")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    Ok((file.to_string(), sha.to_string()))
}

fn verify_sha(path: &Path, expected_sha: &str) -> Result<(), String> {
    let bundle_bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let actual = pianosteno_model::ContentHash::of(&bundle_bytes).to_hex();
    if !expected_sha.is_empty() && actual != expected_sha {
        return Err(format!(
            "{}: sha256 {actual} does not match the manifest pin {expected_sha}",
            path.display()
        ));
    }
    Ok(())
}

fn vocabulary_from_bundle(bundle: DictionaryBundle, path: &Path) -> Result<Vocabulary, String> {
    let profile = CarrierKind::R3;
    if bundle.profile_id != profile.profile_id() {
        return Err(format!(
            "{}: bundle profile {} does not match the carrier {}",
            path.display(),
            bundle.profile_id,
            profile.profile_id()
        ));
    }
    let lexicon_hash = bundle
        .lexicon
        .content_hash()
        .map(|h| h.to_hex())
        .unwrap_or_default();
    Ok(Vocabulary {
        profile,
        carrier_hash: pianosteno_carrier::Carrier::new(bundle.carrier)
            .content_hash()
            .map(|h| h.to_hex())
            .unwrap_or_default(),
        lexicon_hash,
        bundle,
    })
}

/// Explicit fallback: the packaged reference fixture lexicon. The caller
/// resolves the directory; nothing here guesses a working directory.
pub fn reference_lexicon(fixtures_dir: &Path) -> Lexicon {
    let rows = std::fs::read_to_string(fixtures_dir.join("frequency_sample.tsv"))
        .ok()
        .map(|t| parse_frequency_tsv(&t))
        .unwrap_or_default();
    Lexicon::reference_from_rows(&rows).unwrap_or_else(|_| Lexicon::new("empty", "none", vec![]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianosteno_compiler::{Corpus, DictionaryBundle, Policy};
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, OsString> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), OsString::from(*v)))
            .collect()
    }

    fn compile(dir: &Path) -> DictionaryBundle {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let corpus = Corpus::load(&root).expect("corpus");
        let b =
            DictionaryBundle::build(&corpus, Policy::TransitionAware, 42, 0, 72).expect("bundle");
        b.write(&dir.join(format!("{}.json", b.bundle_id))).unwrap();
        b
    }

    fn write_manifest(dir: &Path, bundle: &DictionaryBundle, sha_override: Option<&str>) {
        let file = format!("{}.json", bundle.bundle_id);
        let sha = sha_override.map(|s| s.to_string()).unwrap_or_else(|| {
            let bytes = std::fs::read(dir.join(&file)).unwrap();
            pianosteno_model::ContentHash::of(&bytes).to_hex()
        });
        let manifest = serde_json::json!({
            "schema_version": 1,
            "selected": {"bundle_id": bundle.bundle_id, "file": file, "sha256": sha},
            "items": [],
        });
        std::fs::write(
            dir.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn selects_the_manifest_entry_and_ignores_filename_order() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = compile(dir.path());
        std::fs::write(dir.path().join("zzz-newer.json"), b"not a bundle").unwrap();
        write_manifest(dir.path(), &bundle, None);
        let map = env(&[("PIANOSTENO_PROFILES_DIR", dir.path().to_str().unwrap())]);
        let v = load_vocabulary(|k| map.get(k).cloned()).expect("vocabulary");
        assert_eq!(v.bundle.bundle_id, bundle.bundle_id);
        assert_eq!(v.profile, CarrierKind::R3);
        assert!(!v.lexicon_hash.is_empty());
    }

    #[test]
    fn missing_manifest_or_file_is_explicit() {
        let dir = tempfile::tempdir().unwrap();
        let map = env(&[("PIANOSTENO_PROFILES_DIR", dir.path().to_str().unwrap())]);
        let err = load_vocabulary(|k| map.get(k).cloned()).unwrap_err();
        assert!(err.contains("no profiles/manifest.json"), "{err}");

        let bundle = compile(dir.path());
        write_manifest(dir.path(), &bundle, None);
        std::fs::remove_file(dir.path().join(format!("{}.json", bundle.bundle_id))).unwrap();
        let err = load_vocabulary(|k| map.get(k).cloned()).unwrap_err();
        assert!(err.contains("missing"), "{err}");
    }

    #[test]
    fn sha_pin_mismatch_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = compile(dir.path());
        write_manifest(dir.path(), &bundle, Some(&"0".repeat(64)));
        let map = env(&[("PIANOSTENO_PROFILES_DIR", dir.path().to_str().unwrap())]);
        let err = load_vocabulary(|k| map.get(k).cloned()).unwrap_err();
        assert!(err.contains("does not match the manifest pin"), "{err}");
    }

    #[test]
    fn profiles_dir_is_explicit_and_cwd_independent() {
        let dirs = resolve_profiles_dir(|k| {
            if k == "PIANOSTENO_PROFILES_DIR" {
                Some(OsString::from("/opt/pianosteno/profiles"))
            } else {
                None
            }
        });
        assert_eq!(dirs, vec![PathBuf::from("/opt/pianosteno/profiles")]);
    }

    #[test]
    fn fixtures_dir_env_wins() {
        assert_eq!(
            resolve_fixtures_dir(|k| {
                if k == "PIANOSTENO_FIXTURES_DIR" {
                    Some(OsString::from("/opt/fx"))
                } else {
                    None
                }
            }),
            PathBuf::from("/opt/fx")
        );
    }
}

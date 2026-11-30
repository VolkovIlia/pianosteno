//! User settings: defaults, atomic persistence, and honest failure reporting.

use crate::ui::shell::Page;
use pianosteno_model::TimingMode;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HintLevel {
    #[default]
    Full,
    NotesOnly,
    Off,
}

impl HintLevel {
    pub fn label(self) -> &'static str {
        match self {
            HintLevel::Full => "Полные: ноты, пальцы и клавиши",
            HintLevel::NotesOnly => "Только ноты",
            HintLevel::Off => "Скрыть подсказки",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub bpm: u16,
    pub timing: TimingMode,
    pub count_in_beats: u8,
    pub sound: bool,
    pub volume: f32,
    pub hint_level: HintLevel,
    pub compact_keyboard: bool,
    pub ui_scale: f32,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub metronome: bool,
    pub onboarding_seen: bool,
    pub start_page: Page,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            bpm: 72,
            timing: TimingMode::Elastic,
            count_in_beats: 0,
            sound: true,
            volume: 0.35,
            hint_level: HintLevel::Full,
            compact_keyboard: true,
            ui_scale: 1.0,
            high_contrast: false,
            reduced_motion: false,
            metronome: false,
            onboarding_seen: false,
            start_page: Page::Learn,
        }
    }
}

impl Settings {
    pub fn sanitized(mut self) -> Self {
        self.bpm = self.bpm.clamp(30, 200);
        if !self.volume.is_finite() {
            self.volume = 0.35;
        }
        self.volume = self.volume.clamp(0.0, 1.0);
        if !self.ui_scale.is_finite() {
            self.ui_scale = 1.0;
        }
        self.ui_scale = self.ui_scale.clamp(0.75, 2.0);
        if self.count_in_beats > 4 {
            self.count_in_beats = 0;
        }
        self
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let settings: Settings =
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(settings.sanitized())
    }

    /// Write a temp file in the same directory, fsync it, then rename. A
    /// partial write can never replace the last good settings file.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let dir = path.parent().ok_or("settings path has no directory")?;
        std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(&self.clone().sanitized())
            .map_err(|e| format!("settings json: {e}"))?;
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)
                .map_err(|e| format!("create {}: {e}", tmp.display()))?;
            f.write_all(&bytes)
                .map_err(|e| format!("write {}: {e}", tmp.display()))?;
            f.sync_all()
                .map_err(|e| format!("sync {}: {e}", tmp.display()))?;
        }
        std::fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_contract() {
        let s = Settings::default();
        assert_eq!(s.bpm, 72);
        assert_eq!(s.timing, TimingMode::Elastic);
        assert_eq!(s.count_in_beats, 0);
        assert!(s.sound);
        assert!((s.volume - 0.35).abs() < 1e-6);
        assert_eq!(s.hint_level, HintLevel::Full);
        assert!(s.compact_keyboard);
        assert!((s.ui_scale - 1.0).abs() < 1e-6);
        assert!(!s.high_contrast);
        assert!(!s.onboarding_seen);
        assert_eq!(s.start_page, Page::Learn);
    }

    #[test]
    fn round_trip_survives_and_replaces_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let s = Settings {
            bpm: 96,
            high_contrast: true,
            volume: 2.0,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        let loaded = Settings::load(&path).unwrap();
        assert_eq!(loaded.bpm, 96);
        assert!(loaded.high_contrast);
        assert!((loaded.volume - 1.0).abs() < 1e-6, "clamped on save");
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn corrupt_file_is_an_error_not_a_silent_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, b"{not json").unwrap();
        assert!(Settings::load(&path).is_err());
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, br#"{"bpm":120}"#).unwrap();
        let loaded = Settings::load(&path).unwrap();
        assert_eq!(loaded.bpm, 120);
        assert_eq!(loaded.volume, Settings::default().volume);
    }
}

//! Reproducible UI configuration from the environment. Parsing is pure so the
//! startup contract is testable without a window or a process environment.

use super::shell::Page;

pub const DEFAULT_WINDOW: (f32, f32) = (1000.0, 700.0);
pub const MIN_WINDOW: (f32, f32) = (860.0, 580.0);

#[derive(Debug, Clone, PartialEq)]
pub struct UiConfig {
    pub window: (f32, f32),
    pub start_page: Option<Page>,
    pub ui_scale: Option<f32>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            window: DEFAULT_WINDOW,
            start_page: None,
            ui_scale: None,
        }
    }
}

/// Parse `WxH` in logical pixels. Rejects zero, non-finite and absurd sizes.
pub fn parse_window(text: &str) -> Result<(f32, f32), String> {
    let (w, h) = text
        .split_once(['x', 'X'])
        .ok_or_else(|| format!("window must be WxH, got {text:?}"))?;
    let w: f32 = w
        .trim()
        .parse()
        .map_err(|_| format!("bad width in {text:?}"))?;
    let h: f32 = h
        .trim()
        .parse()
        .map_err(|_| format!("bad height in {text:?}"))?;
    if !(MIN_WINDOW.0..=10_000.0).contains(&w) || !(MIN_WINDOW.1..=10_000.0).contains(&h) {
        return Err(format!(
            "window {w}x{h} outside {}x{}..10000x10000",
            MIN_WINDOW.0, MIN_WINDOW.1
        ));
    }
    Ok((w, h))
}

pub fn parse_scale(text: &str) -> Result<f32, String> {
    let v: f32 = text
        .trim()
        .parse()
        .map_err(|_| format!("bad scale {text:?}"))?;
    if !(0.75..=2.0).contains(&v) || !v.is_finite() {
        return Err(format!("scale {v} outside 0.75..=2.0"));
    }
    Ok(v)
}

impl UiConfig {
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Self {
        let mut cfg = UiConfig::default();
        if let Some(text) = get("PIANOSTENO_WINDOW") {
            if let Ok(w) = parse_window(&text) {
                cfg.window = w;
            }
        }
        if let Some(text) = get("PIANOSTENO_START_PAGE") {
            if let Some(p) = Page::from_id(&text) {
                cfg.start_page = Some(p);
            }
        }
        if let Some(text) = get("PIANOSTENO_UI_SCALE") {
            if let Ok(s) = parse_scale(&text) {
                cfg.ui_scale = Some(s);
            }
        }
        cfg
    }

    pub fn from_process_env() -> Self {
        Self::from_env(|k| std::env::var(k).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn window_parses_only_valid_sizes() {
        assert_eq!(parse_window("1000x700").unwrap(), (1000.0, 700.0));
        assert!(parse_window("1000").is_err());
        assert!(parse_window("100x100").is_err());
        assert!(parse_window("0x700").is_err());
        assert!(parse_window("nanx700").is_err());
    }

    #[test]
    fn env_values_are_independent_and_fall_back() {
        let map: HashMap<&str, &str> = [
            ("PIANOSTENO_WINDOW", "1280x800"),
            ("PIANOSTENO_START_PAGE", "write"),
            ("PIANOSTENO_UI_SCALE", "1.25"),
        ]
        .into_iter()
        .collect();
        let cfg = UiConfig::from_env(|k| map.get(k).map(|s| s.to_string()));
        assert_eq!(cfg.window, (1280.0, 800.0));
        assert_eq!(cfg.start_page, Some(Page::Write));
        assert_eq!(cfg.ui_scale, Some(1.25));

        let bad = UiConfig::from_env(|k| match k {
            "PIANOSTENO_WINDOW" => Some("broken".into()),
            "PIANOSTENO_START_PAGE" => Some("nowhere".into()),
            _ => None,
        });
        assert_eq!(bad, UiConfig::default());
    }

    #[test]
    fn page_ids_round_trip() {
        for p in Page::ALL {
            assert_eq!(Page::from_id(p.id()), Some(*p));
        }
    }
}

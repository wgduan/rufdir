use crate::prelude::*;
use crate::*;

/// System settings: edited through the interface opened by the rightmost settings button in the toolbar.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct SystemConfig {
    /// Whether the file list shows entries with Hidden / System attributes.
    pub(crate) show_hidden_system: bool,
    /// UI language, English by default.
    pub(crate) language: Language,
    /// UI font ID (a font file name from the system Fonts directory); the UI shows its full font name.
    /// The default is chosen from the system language.
    pub(crate) font: String,
    /// UI font size (integer px, 8-32).
    pub(crate) font_size: u8,
}

/// Read the `[System]` section. Missing section, fields or unknown values fall back to defaults
/// (hide system entries + English UI + system default font at 12px).
/// Command line / environment variables take precedence, and once applied join the three-state management for this session.
pub(crate) fn load_system_config() -> SystemConfig {
    let mut config = SystemConfig {
        show_hidden_system: false,
        language: Language::default(),
        font: default_font_id(),
        font_size: FONT_SIZE_DEFAULT,
    };
    if let Some(path) = config_path() {
        if let Ok(text) = fs::read_to_string(&path) {
            let mut in_section = false;
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                    continue;
                }
                if line.starts_with('[') && line.ends_with(']') {
                    in_section = line[1..line.len() - 1].trim() == "System";
                    continue;
                }
                if !in_section {
                    continue;
                }
                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };
                match key.trim() {
                    "ShowHiddenSystem" => {
                        config.show_hidden_system =
                            matches!(value.trim(), "1" | "true" | "yes" | "on");
                    }
                    "Language" => {
                        if let Some(language) = Language::from_config(value.trim()) {
                            config.language = language;
                        }
                    }
                    "Font" => {
                        if let Some(font) = resolve_font_id(value.trim()) {
                            config.font = font;
                        }
                    }
                    "FontSize" => {
                        if let Ok(size) = value.trim().parse::<f32>() {
                            config.font_size = normalize_font_size(size);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    if let Some(font) = resolve_font_arg() {
        config.font = font;
    }
    if let Some(size) = resolve_font_size_arg() {
        config.font_size = size;
    }
    config
}

//! Color themes: Light / Dark / Rust `Visuals` and config reading.

use crate::prelude::*;
use crate::*;

/// UI themes: Light / Dark / Rust, switchable any time from the toolbar below the title bar;
/// the default can also be set with `--theme=light|dark|rust` / `RUFDIR_THEME`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Theme {
    Dark,
    Light,
    Rust,
}

impl Theme {
    pub(crate) fn visuals(self) -> egui::Visuals {
        match self {
            Self::Dark => egui::Visuals::dark(),
            Self::Light => egui::Visuals::light(),
            Self::Rust => {
                // Warm black background + rust orange accents; tint on top of the default dark theme, keeping all interaction states.
                let mut visuals = egui::Visuals::dark();
                visuals.panel_fill = egui::Color32::from_rgb(0x24, 0x1D, 0x19);
                visuals.window_fill = egui::Color32::from_rgb(0x1C, 0x16, 0x13);
                visuals.extreme_bg_color = egui::Color32::from_rgb(0x16, 0x11, 0x0F);
                visuals.faint_bg_color = egui::Color32::from_rgb(0x30, 0x25, 0x20);
                visuals.override_text_color = Some(egui::Color32::from_rgb(0xF3, 0xE7, 0xDC));
                // Selection background darkened one step: warm-white text has better contrast on selected rows / the current tab.
                visuals.selection.bg_fill = egui::Color32::from_rgb(0x7A, 0x3B, 0x25);
                visuals.selection.stroke = egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgb(0xBE, 0x6B, 0x48),
                );
                visuals.hyperlink_color = egui::Color32::from_rgb(0xBE, 0x6B, 0x48);
                let hovered = egui::Color32::from_rgba_premultiplied(0x7A, 0x3B, 0x25, 52);
                let active = egui::Color32::from_rgb(0x5E, 0x2C, 0x1C);
                let border = egui::Color32::from_rgb(0x5A, 0x43, 0x37);
                for style in [
                    &mut visuals.widgets.noninteractive,
                    &mut visuals.widgets.inactive,
                ] {
                    style.bg_fill = style.bg_fill.lerp_to_gamma(visuals.panel_fill, 0.45);
                    style.weak_bg_fill = style.weak_bg_fill.lerp_to_gamma(visuals.faint_bg_color, 0.35);
                    style.bg_stroke.color = border;
                }
                visuals.widgets.hovered.bg_fill = hovered;
                visuals.widgets.hovered.weak_bg_fill = hovered;
                visuals.widgets.hovered.bg_stroke.color = visuals.selection.stroke.color;
                visuals.widgets.active.bg_fill = active;
                visuals.widgets.active.weak_bg_fill = active;
                visuals.widgets.active.bg_stroke.color = visuals.selection.stroke.color;
                visuals.widgets.open.bg_fill = hovered;
                visuals.widgets.open.weak_bg_fill = hovered;
                visuals.widgets.open.bg_stroke.color = visuals.selection.stroke.color;
                visuals
            }
        }
    }

    /// Name of this theme (used by the theme menu and hint text).
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Dark => crate::tr("Dark", "深色"),
            Self::Light => crate::tr("Light", "浅色"),
            Self::Rust => crate::tr("Rust", "铁锈"),
        }
    }

    /// List of themes, in menu order.
    pub(crate) const ALL: [Theme; 3] = [Theme::Light, Theme::Dark, Theme::Rust];
}

/// Theme explicitly given on the command line / via environment variable (`--theme=light|dark|rust` / `RUFDIR_THEME`).
/// Return `None` when absent or unrecognized, letting the remembered value in config decide.
pub(crate) fn resolve_theme_arg() -> Option<Theme> {
    let requested = std::env::args()
        .find_map(|a| a.strip_prefix("--theme=").map(|s| s.to_string()))
        .or_else(|| std::env::var("RUFDIR_THEME").ok())?;
    let value = requested.trim().to_ascii_lowercase();
    if value.starts_with("light") || value.starts_with("white") || value.starts_with("浅色") {
        Some(Theme::Light)
    } else if value.starts_with("dark") || value.starts_with("black") || value.starts_with("深色") {
        Some(Theme::Dark)
    } else if value.starts_with("rust") || value.starts_with("铁锈") {
        Some(Theme::Rust)
    } else {
        None
    }
}

/// Read the remembered theme from the `[Theme]` section. Return `None` if the section, field or value is missing/unknown.
/// Legacy localized section/key names for the theme are also accepted.
pub(crate) fn load_theme() -> Option<Theme> {
    let path = config_path()?;
    let text = fs::read_to_string(&path).ok()?;
    let mut in_section = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim();
            in_section = name == "Theme" || name == "主题";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !matches!(key.trim(), "Mode" | "配色" | "模式") {
            continue;
        }
        return match value.trim().to_ascii_lowercase().as_str() {
            "light" | "浅色" => Some(Theme::Light),
            "dark" | "深色" => Some(Theme::Dark),
            "rust" | "铁锈" => Some(Theme::Rust),
            _ => None,
        };
    }
    None
}

/// Startup theme: command line / environment > last used from config > default Rust.
/// Choosing another theme at runtime is written back to config immediately.
pub(crate) fn resolve_theme() -> Theme {
    resolve_theme_arg().or_else(load_theme).unwrap_or(Theme::Rust)
}

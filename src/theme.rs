//! Color themes loaded from `themes/*.json` next to the executable.
//!
//! Each file describes one theme: a short human-readable name, the egui base (`dark` / `light`),
//! optional widget-derivation parameters, and a flat map of at most 11 key colors. Adding a new
//! color scheme only requires dropping another JSON file there — no code change and no rebuild.

use crate::prelude::*;
use crate::*;
use serde_json::Value;
use std::sync::OnceLock;

/// One discovered theme, loaded from a `themes/<code>.json` file.
#[derive(Clone, Debug)]
struct ThemeInfo {
    code: String,
    name: String,
    base_light: bool,
    tint: f32,
    weak_tint: f32,
    accent_strokes: bool,
    colors: HashMap<String, Option<egui::Color32>>,
}

/// All themes discovered in `themes/` at startup, in menu order. Empty until `init_themes` runs.
static THEMES: OnceLock<Vec<ThemeInfo>> = OnceLock::new();
/// Ordered `(code, name)` pairs for the toolbar menu / settings drop-down.
static THEME_CHOICES: OnceLock<Vec<(String, String)>> = OnceLock::new();

/// Directory holding the theme resource files: `themes/` next to the running executable.
fn theme_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join("themes"))
}

/// Parse `#RRGGBB` (opaque) or `#RRGGBBAA` (egui premultiplied alpha) into a Color32.
fn parse_color(text: &str) -> Option<egui::Color32> {
    let hex = text.strip_prefix('#')?;
    let byte = |range: std::ops::Range<usize>| -> Option<u8> {
        u8::from_str_radix(hex.get(range)?, 16).ok()
    };
    match hex.len() {
        6 => Some(egui::Color32::from_rgb(byte(0..2)?, byte(2..4)?, byte(4..6)?)),
        8 => Some(egui::Color32::from_rgba_premultiplied(
            byte(0..2)?,
            byte(2..4)?,
            byte(4..6)?,
            byte(6..8)?,
        )),
        _ => None,
    }
}

fn read_theme_file(path: &Path) -> Option<(String, ThemeInfo)> {
    let bytes = fs::read(path).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let object = value.as_object()?;
    let code = path.file_stem()?.to_str()?.to_owned();
    let name = object
        .get("_theme_name")
        .and_then(Value::as_str)
        .unwrap_or(&code)
        .to_owned();
    let base_light = object
        .get("base")
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("light"));
    let num = |key: &str| -> f32 {
        object
            .get(key)
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0) as f32
    };
    let accent_strokes = object
        .get("accent_strokes")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut colors = HashMap::new();
    if let Some(map) = object.get("colors").and_then(Value::as_object) {
        for (key, val) in map {
            // `null` means "keep the egui base value" (used by text, which is otherwise an override).
            let color = val.as_str().and_then(parse_color);
            colors.insert(key.clone(), color);
        }
    }
    Some((
        code.clone(),
        ThemeInfo {
            code,
            name,
            base_light,
            tint: num("tint"),
            weak_tint: num("weak_tint"),
            accent_strokes,
            colors,
        },
    ))
}

/// Discover all theme files. Called once at startup; `Rust` is put first so it stays the default.
pub(crate) fn init_themes() {
    let mut discovered: Vec<(String, ThemeInfo)> = Vec::new();
    if let Some(dir) = theme_dir() {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                if let Some(pair) = read_theme_file(&path) {
                    discovered.push(pair);
                }
            }
        }
    }
    discovered.sort_by(|a, b| a.0.cmp(&b.0));
    if let Some(pos) = discovered.iter().position(|item| item.0 == "rust") {
        let rust = discovered.remove(pos);
        discovered.insert(0, rust);
    }
    let choices = discovered
        .iter()
        .map(|(code, info)| (code.clone(), info.name.clone()))
        .collect();
    let _ = THEME_CHOICES.set(choices);
    let _ = THEMES.set(discovered.into_iter().map(|(_, info)| info).collect());
}

/// Drop-down / menu options: `(code, name)` for each discovered theme file.
pub(crate) fn theme_choices() -> &'static [(String, String)] {
    THEME_CHOICES.get_or_init(Vec::new).as_slice()
}

/// A theme value stored in the config. Copy so `FileExplorerApp` stays cheap to compare.
/// The `code` is an index into the discovered theme list; index 0 is the default.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Theme {
    code: u8,
}

impl Theme {
    /// Config value: the discovered theme code (file stem) for this index.
    pub(crate) fn config_value(self) -> String {
        THEMES
            .get()
            .and_then(|all| all.get(self.code as usize))
            .map(|info| info.code.clone())
            .unwrap_or_else(|| "rust".to_owned())
    }

    /// Parse a config code into a Theme. Legacy localized names map to the same colors.
    pub(crate) fn from_config(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        let normalized = match normalized.as_str() {
            "white" | "浅色" => "light".to_owned(),
            "black" | "深色" => "dark".to_owned(),
            "铁锈" => "rust".to_owned(),
            other => other.to_owned(),
        };
        let themes = THEMES.get_or_init(Vec::new);
        if let Some(index) = themes.iter().position(|info| info.code == normalized) {
            return Some(Self { code: index as u8 });
        }
        // Before discovery (unit tests / very early config load) accept built-in codes optimistically.
        match normalized.as_str() {
            "rust" => Some(Self { code: 0 }),
            "dark" => Some(Self { code: 1 }),
            "light" => Some(Self { code: 2 }),
            "ocean" => Some(Self { code: 3 }),
            _ => None,
        }
    }

    /// Name shown in the toolbar menu, from the resource file (translated via lang resources).
    pub(crate) fn label(self) -> String {
        THEMES
            .get()
            .and_then(|all| all.get(self.code as usize))
            .map(|info| crate::tr(&info.name).to_owned())
            .unwrap_or_else(|| self.config_value())
    }

    /// Index into the discovered theme list (tests use this to verify code parsing).
    #[cfg(test)]
    pub(crate) fn code(self) -> u8 {
        self.code
    }

    /// The default theme (Rust / the first discovered file).
    pub(crate) fn default() -> Self {
        Self { code: 0 }
    }

    /// Build egui `Visuals` from the resource-file colors. Any color missing from the file keeps
    /// the egui base value, so a partial theme file is still a valid theme.
    pub(crate) fn visuals(self) -> egui::Visuals {
        let Some(info) = THEMES.get().and_then(|all| all.get(self.code as usize)) else {
            return egui::Visuals::dark();
        };
        let mut visuals = if info.base_light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        let get = |key: &str| -> Option<egui::Color32> {
            info.colors.get(key).copied().flatten()
        };

        if let Some(c) = get("panel_fill") {
            visuals.panel_fill = c;
        }
        if let Some(c) = get("window_fill") {
            visuals.window_fill = c;
        }
        if let Some(c) = get("extreme_bg") {
            visuals.extreme_bg_color = c;
        }
        if let Some(c) = get("faint_bg") {
            visuals.faint_bg_color = c;
        }
        if let Some(c) = get("text") {
            visuals.override_text_color = Some(c);
        }
        if let Some(c) = get("selection_bg") {
            visuals.selection.bg_fill = c;
        }
        let accent = get("accent");
        if let Some(c) = accent {
            visuals.selection.stroke.color = c;
        }
        if let Some(c) = get("hyperlink") {
            visuals.hyperlink_color = c;
        }
        let border = get("border");
        if let Some(c) = border {
            visuals.widgets.noninteractive.bg_stroke.color = c;
            visuals.window_stroke.color = c;
        }
        if let Some(c) = get("hovered_bg") {
            visuals.widgets.hovered.bg_fill = c;
            visuals.widgets.hovered.weak_bg_fill = c;
        }
        if let Some(c) = get("active_bg") {
            visuals.widgets.active.bg_fill = c;
            visuals.widgets.active.weak_bg_fill = c;
        }

        // Optional derivation used by the Rust theme: blend normal widgets toward the panel colors
        // and unify the hover / active / open strokes. Kept as data-driven switches so a new theme
        // can opt in without any code change.
        if info.tint > 0.0 || info.weak_tint > 0.0 {
            for style in [
                &mut visuals.widgets.noninteractive,
                &mut visuals.widgets.inactive,
            ] {
                if info.tint > 0.0 {
                    style.bg_fill = style.bg_fill.lerp_to_gamma(visuals.panel_fill, info.tint);
                }
                if info.weak_tint > 0.0 {
                    style.weak_bg_fill = style
                        .weak_bg_fill
                        .lerp_to_gamma(visuals.faint_bg_color, info.weak_tint);
                }
            }
        }
        if info.accent_strokes {
            if let Some(c) = border {
                visuals.widgets.noninteractive.bg_stroke.color = c;
                visuals.widgets.inactive.bg_stroke.color = c;
            }
            if let Some(c) = accent {
                visuals.widgets.hovered.bg_stroke.color = c;
                visuals.widgets.active.bg_stroke.color = c;
                visuals.widgets.open.bg_stroke.color = c;
            }
            if let Some(c) = get("hovered_bg") {
                visuals.widgets.open.bg_fill = c;
                visuals.widgets.open.weak_bg_fill = c;
            }
        }
        visuals
    }
}

/// Theme explicitly given on the command line / via environment variable (`--theme=<code>` / `RUFDIR_THEME`).
/// Return `None` when absent or unrecognized, letting the remembered value in config decide.
pub(crate) fn resolve_theme_arg() -> Option<Theme> {
    let requested = std::env::args()
        .find_map(|a| a.strip_prefix("--theme=").map(|s| s.to_string()))
        .or_else(|| std::env::var("RUFDIR_THEME").ok())?;
    Theme::from_config(requested.trim())
}

/// Read the remembered theme code from the `[Theme]` section. Legacy localized section/key names
/// and values are also accepted.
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
        return Theme::from_config(value.trim());
    }
    None
}

/// Startup theme: command line / environment > last used from config > default (Rust).
/// Choosing another theme at runtime is written back to config immediately.
pub(crate) fn resolve_theme() -> Theme {
    resolve_theme_arg().or_else(load_theme).unwrap_or_else(Theme::default)
}

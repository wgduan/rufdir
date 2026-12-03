use crate::prelude::*;
use crate::*;

/// Font explicitly given on the command line / via environment variable (`--font=` / `RUFDIR_FONT`).
/// Accepts a file name (`--font=simhei`), a full font name (`--font="Microsoft YaHei"`)
/// and legacy IDs; takes precedence over config; returns `None` when absent or unrecognized.
pub(crate) fn resolve_font_arg() -> Option<String> {
    let requested = std::env::args()
        .find_map(|a| a.strip_prefix("--font=").map(|s| s.to_string()))
        .or_else(|| std::env::var("RUFDIR_FONT").ok())?;
    resolve_font_id(&requested)
}

/// UI font size range (integer px), matching the slider in the settings window.
pub(crate) const FONT_SIZE_MIN: u8 = 8;

pub(crate) const FONT_SIZE_MAX: u8 = 32;

pub(crate) const FONT_SIZE_DEFAULT: u8 = 12;

pub(crate) fn normalize_font_size(value: f32) -> u8 {
    value
        .round()
        .clamp(f32::from(FONT_SIZE_MIN), f32::from(FONT_SIZE_MAX))
        as u8
}

/// Font size explicitly given on the command line / via environment variable (`--font-size=` / `RUFDIR_FONT_SIZE`).
pub(crate) fn resolve_font_size_arg() -> Option<u8> {
    let requested = std::env::args()
        .find_map(|a| a.strip_prefix("--font-size=").map(|s| s.to_string()))
        .or_else(|| std::env::var("RUFDIR_FONT_SIZE").ok())?;
    requested.parse::<f32>().ok().map(normalize_font_size)
}
/// Only changes the size; the font family, colors and spacing stay the same. Used for both startup and runtime switches.
/// Other TextStyles scale by egui's defaults: Small 0.72x, Heading 1.44x.
///
/// egui keeps one Style each for Dark / Light, and `set_visuals` switches between them according to the current theme.
/// Changing only the current one would silently reset the size to default when setting a theme at startup or
/// switching themes at runtime, so both Styles are changed here.
pub(crate) fn install_font_size(ctx: &egui::Context, size: f32) {
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |style| {
            for (text_style, font_id) in style.text_styles.iter_mut() {
                let new_size = match text_style {
                    egui::TextStyle::Small => size * 0.72,
                    egui::TextStyle::Body
                    | egui::TextStyle::Button
                    | egui::TextStyle::Monospace => size,
                    egui::TextStyle::Heading => size * 1.44,
                    _ => continue,
                };
                font_id.size = new_size;
            }
        });
    }
}

/// Use this for the title bar of EVERY `egui::Window`: system settings, About, delete confirmation,
/// drag-and-drop confirmation, and any future dialog. Titles must use the effective UI font size
/// from settings. egui `Window` titles default to `TextStyle::Heading` (set by `install_font_size`
/// to the current size x 1.44); an explicit `RichText::size` override avoids that extra scaling.
/// The window Id is still derived from the title text and is unaffected.
/// `en` is the lookup key into the active language resource; `zh` is kept for call-site clarity
/// but resolution is entirely resource-driven.
pub(crate) fn configured_window_title(
    en: &'static str,
    _zh: &'static str,
    font_size: u8,
) -> egui::RichText {
    egui::RichText::new(crate::tr(en).to_owned()).size(f32::from(font_size))
}

/// Cache of loaded font bytes, so switching fonts does not repeatedly `set_fonts` and leak the same data.
pub(crate) static FONT_CACHE: OnceLock<Mutex<HashMap<PathBuf, &'static [u8]>>> = OnceLock::new();

pub(crate) fn load_font_bytes(path: &Path) -> Option<&'static [u8]> {
    let cache = FONT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(bytes) = map.get(path) {
            return Some(*bytes);
        }
    }
    let bytes = fs::read(path).ok()?;
    // egui parses fonts after set_fonts and panics on failure; validate once with face 0 here,
    // so unparsable system fonts (including some TTCs) are skipped and the next candidate is tried.
    if ab_glyph::FontRef::try_from_slice_and_index(&bytes, 0).is_err() {
        return None;
    }
    // Leak the font bytes once as a 'static slice. When FontData uses Cow::Owned,
    // FontDefinitions is cloned by egui and again by ab_glyph during parsing, so Chinese fonts
    // would live in memory many times; Cow::Borrowed lets all copies share one buffer
    // (fonts need to stay alive for the whole process anyway).
    let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    if let Ok(mut map) = cache.lock() {
        map.insert(path.to_path_buf(), leaked);
    }
    Some(leaked)
}

/// Install the UI font: put the first few usable candidates into the font family to form a glyph
/// fallback chain by priority. If the preferred font lacks glyphs (e.g. Segoe UI has no Chinese glyphs while the UI is Chinese),
/// egui automatically fills them from later system fonts; if none are usable, keep egui's default font.
/// Used for both startup and runtime switches (`ctx.set_fonts` can be called repeatedly); returns whether it succeeded.
pub(crate) fn install_chinese_font(ctx: &egui::Context, candidates: &[PathBuf]) -> bool {
    let mut fonts = FontDefinitions::default();
    let mut installed: Vec<String> = Vec::new();
    for path in candidates {
        let Some(font_bytes) = load_font_bytes(path) else {
            continue;
        };
        let key = format!("rufdir_font_{}", installed.len());
        fonts
            .font_data
            .insert(key.clone(), FontData::from_static(font_bytes));
        installed.push(key);
        // Two fonts are enough: the selected face plus one fallback for glyphs it lacks.
        // Loading a third multi-megabyte Chinese font adds ~10 MB of permanent resident memory.
        if installed.len() >= 2 {
            break;
        }
    }
    if installed.is_empty() {
        return false;
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let list = fonts.families.entry(family).or_default();
        for (index, key) in installed.iter().enumerate() {
            list.insert(index, key.clone());
        }
    }
    ctx.set_fonts(fonts);
    true
}

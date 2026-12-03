use crate::prelude::*;
use crate::*;

/// Font ID from config / command line -> full font name shown in the drop-down.
/// If not found, return the ID unchanged (e.g. a manually specified font that was uninstalled).
pub(crate) fn font_display_name(id: &str) -> String {
    system_fonts()
        .iter()
        .find(|font| font.id.eq_ignore_ascii_case(id))
        .map(|font| font.label.clone())
        .unwrap_or_else(|| id.to_string())
}

/// UI font: the drop-down lists all TrueType / OpenType fonts in the Windows system font directory (`%SystemRoot%\Fonts`),
/// showing the full name read from the font file's name table
/// (`Microsoft YaHei`, `Segoe UI`...), not a file-name shorthand like `msyh`.
/// Config uses `[System] Font=<font file name without extension>`: the file name is stable and unique, used as an ID;
/// hand-written config and the command line also accept full font names. The default font depends on the system UI language:
/// Microsoft YaHei `msyh` on Chinese systems, Segoe UI `segoeui` elsewhere.
/// Font files are not shipped with the release; when missing or unparsable, fall back to the next candidate in order.
#[derive(Clone, Debug)]
pub(crate) struct SystemFont {
    /// Font file name without extension: the stable ID used in config.
    pub(crate) id: String,
    /// Full font name shown in the drop-down (English Family, with Subfamily when needed).
    pub(crate) label: String,
    pub(crate) path: PathBuf,
}

/// The system font directory is scanned once; the drop-down, config I/O and font installation share the snapshot.
pub(crate) static SYSTEM_FONTS: OnceLock<Vec<SystemFont>> = OnceLock::new();

pub(crate) fn system_fonts() -> &'static [SystemFont] {
    SYSTEM_FONTS.get_or_init(enumerate_system_fonts).as_slice()
}
/// Chinese Windows: the primary language of the system UI language or user UI language is Chinese.
#[cfg(windows)]
pub(crate) fn is_chinese_windows() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDefaultUILanguage() -> u16;
        fn GetUserDefaultUILanguage() -> u16;
    }
    let languages = unsafe { [GetSystemDefaultUILanguage(), GetUserDefaultUILanguage()] };
    languages.iter().any(|lang| lang & 0x3ff == 0x04)
}

#[cfg(not(windows))]
pub(crate) fn is_chinese_windows() -> bool {
    false
}

/// Factory default font ID: Microsoft YaHei on Chinese systems, Segoe UI elsewhere; if neither exists, try
/// common fonts in order and finally fall back to the first scanned entry (use `segoeui` as a placeholder if the list is empty).
pub(crate) fn default_font_id() -> String {
    let preferred = if is_chinese_windows() { "msyh" } else { "segoeui" };
    for id in [
        preferred,
        "msyh",
        "segoeui",
        "simsun",
        "arial",
        "tahoma",
        "calibri",
    ] {
        if let Some(font) = system_fonts()
            .iter()
            .find(|font| font.id.eq_ignore_ascii_case(id))
        {
            return font.id.clone();
        }
    }
    system_fonts()
        .first()
        .map(|font| font.id.clone())
        .unwrap_or_else(|| preferred.to_string())
}

/// Scan the system font directory and list all .ttf / .ttc / .otf / .otc files in the drop-down.
/// Bitmap fonts such as .fon cannot be parsed by egui and are excluded; names are sorted alphabetically with the default font first.
pub(crate) fn enumerate_system_fonts() -> Vec<SystemFont> {
    #[cfg(windows)]
    {
        let dir = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:/Windows"))
            .join("Fonts");
        let preferred = if is_chinese_windows() { "msyh" } else { "segoeui" };
        let mut fonts: Vec<SystemFont> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_file() {
                    return None;
                }
                let extension = path.extension()?.to_str()?.to_ascii_lowercase();
                if !matches!(extension.as_str(), "ttf" | "ttc" | "otf" | "otc") {
                    return None;
                }
                let id = path.file_stem()?.to_str()?.to_string();
                if id.is_empty() {
                    return None;
                }
                // Fall back to the file name when the name table is unreadable (a few corrupt / non-standard fonts).
                let label = read_font_names(&path)
                    .map(|(family, subfamily)| font_label(&family, &subfamily))
                    .filter(|label| !label.is_empty())
                    .unwrap_or_else(|| id.clone());
                Some(SystemFont { id, label, path })
            })
            .collect();
        fonts.sort_by(|a, b| {
            a.label
                .to_ascii_lowercase()
                .cmp(&b.label.to_ascii_lowercase())
                .then_with(|| a.id.to_ascii_lowercase().cmp(&b.id.to_ascii_lowercase()))
        });
        fonts.dedup_by(|a, b| a.id.eq_ignore_ascii_case(&b.id));
        // A few different files may share the same Family; append a file-name suffix so every entry is selectable and distinguishable.
        let mut seen: HashSet<String> = HashSet::new();
        for font in &mut fonts {
            if !seen.insert(font.label.to_ascii_lowercase()) {
                font.label = format!("{} ({})", font.label, font.id);
            }
        }
        if let Some(index) = fonts
            .iter()
            .position(|font| font.id.eq_ignore_ascii_case(preferred))
        {
            let font = fonts.remove(index);
            fonts.insert(0, font);
        }
        fonts
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Name normalization: ignore case, spaces and common separators so `Font=Microsoft YaHei`
/// and `--font="segoe ui"` also match the full name in the drop-down.
pub(crate) fn normalize_font_name(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_whitespace() && !matches!(ch, '-' | '_' | '(' | ')' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Resolve a config / command-line font value into a font ID. Accepts legacy short IDs, built-in IDs and numbers,
/// as well as full font names or file-name fragments; return None if unresolved and the caller uses the default font.
pub(crate) fn resolve_font_id(value: &str) -> Option<String> {
    let requested = value.trim();
    if requested.is_empty() {
        return None;
    }
    let lower = requested.to_ascii_lowercase();
    // Legacy built-in fonts and old numbers: migrate uniformly to the system-chosen default font.
    if lower == "noto-sans-sc-w325"
        || lower == "w325"
        || lower == "noto"
        || requested.parse::<usize>().is_ok()
    {
        return Some(default_font_id());
    }
    let alias: &str = match lower.as_str() {
        "dengxian" => "deng",
        "kaiti" => "simkai",
        "fangsong" => "simfang",
        "microsoft yahei" | "微软雅黑" => "msyh",
        "segoe ui" => "segoeui",
        other => other,
    };
    if let Some(font) = system_fonts()
        .iter()
        .find(|font| font.id.eq_ignore_ascii_case(alias))
    {
        return Some(font.id.clone());
    }
    let normalized = normalize_font_name(alias);
    if !normalized.is_empty() {
        if let Some(font) = system_fonts()
            .iter()
            .find(|font| normalize_font_name(&font.label) == normalized)
        {
            return Some(font.id.clone());
        }
        if let Some(font) = system_fonts()
            .iter()
            .find(|font| normalize_font_name(&font.label).contains(&normalized))
        {
            return Some(font.id.clone());
        }
    }
    system_fonts()
        .iter()
        .find(|font| font.id.to_ascii_lowercase().contains(alias))
        .map(|font| font.id.clone())
}

pub(crate) fn push_font_path(paths: &mut Vec<PathBuf>, wanted: &str) {
    if let Some(font) = system_fonts()
        .iter()
        .find(|font| font.id.eq_ignore_ascii_case(wanted))
    {
        if !paths.iter().any(|path| path == &font.path) {
            paths.push(font.path.clone());
        }
    }
}

/// Font files in priority order: the selected one first, followed by the default and common fallbacks.
/// `install_chinese_font` puts the first few usable fonts into the font family to form a glyph fallback chain
/// (e.g. on an English system showing a Chinese UI with Segoe UI, Chinese glyphs come from a Chinese font in the system).
pub(crate) fn font_candidates_for(id: &str) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = Vec::new();
    push_font_path(&mut paths, id);
    push_font_path(&mut paths, if is_chinese_windows() { "msyh" } else { "segoeui" });
    for fallback in ["msyh", "segoeui", "simsun", "arial", "tahoma"] {
        push_font_path(&mut paths, fallback);
    }
    for font in system_fonts().iter().take(4) {
        if !paths.iter().any(|path| path == &font.path) {
            paths.push(font.path.clone());
        }
    }
    paths
}

//! System fonts: enumerate the font directory, parse sfnt `name` tables, font fallback chain and font size.

use crate::prelude::*;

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

/// Decode raw bytes from the name table into text. Windows / Unicode platforms use UTF-16BE,
/// old Mac names are MacRoman, approximated here as Latin-1 (English names are unaffected).
pub(crate) fn decode_font_name(platform: u16, raw: &[u8]) -> Option<String> {
    let text = match platform {
        0 | 3 => {
            let units: Vec<u16> = raw
                .chunks_exact(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).ok()?
        }
        1 => raw.iter().map(|&byte| char::from(byte)).collect(),
        _ => return None,
    };
    let text = text
        .trim_matches(|ch: char| ch.is_control() || ch == '\0')
        .trim()
        .to_string();
    if text.is_empty() || text.len() > 128 || !text.chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(text)
}

/// Parse an sfnt `name` table and return (Family, Subfamily).
/// The same name often has multi-language records: prefer en-US, then Unicode platform, other English,
/// other Windows languages, then Mac platform; Family takes 16 (Typographic) -> 1 -> 4 (Full),
/// Subfamily takes 17 (Typographic) -> 2. This keeps English full names like `Microsoft YaHei`
/// even on Chinese systems, instead of `msyh` or a localized translation.
pub(crate) fn parse_font_name_table(table: &[u8]) -> Option<(String, String)> {
    if table.len() < 6 {
        return None;
    }
    let count = u16::from_be_bytes([table[2], table[3]]) as usize;
    let string_offset = u16::from_be_bytes([table[4], table[5]]) as usize;
    if count == 0 || count > 1024 || 6 + count * 12 > table.len() {
        return None;
    }
    let mut family: Option<((u8, u8), String)> = None;
    let mut subfamily: Option<((u8, u8), String)> = None;
    let better = |slot: &Option<((u8, u8), String)>, key: (u8, u8)| match slot {
        Some((best, _)) => key < *best,
        None => true,
    };
    for index in 0..count {
        let record = &table[6 + index * 12..6 + (index + 1) * 12];
        let be16 = |at: usize| u16::from_be_bytes([record[at], record[at + 1]]);
        let platform = be16(0);
        let language = be16(4);
        let name_id = be16(6);
        let length = be16(8) as usize;
        let offset = be16(10) as usize;
        let Some(start) = string_offset.checked_add(offset) else {
            continue;
        };
        let Some(end) = start.checked_add(length) else {
            continue;
        };
        if end > table.len() {
            continue;
        }
        let Some(text) = decode_font_name(platform, &table[start..end]) else {
            continue;
        };
        let language_rank: u8 = match (platform, language) {
            (3, 0x0409) => 0,
            (0, _) => 1,
            (3, 0x0809 | 0x0c09 | 0x1009 | 0x1409) => 2,
            (3, _) => 3,
            _ => 4,
        };
        let family_priority = match name_id {
            16 => Some(0),
            1 => Some(1),
            4 => Some(2),
            _ => None,
        };
        if let Some(priority) = family_priority {
            let key = (priority, language_rank);
            if better(&family, key) {
                family = Some((key, text.clone()));
            }
        }
        let subfamily_priority = match name_id {
            17 => Some(0),
            2 => Some(1),
            _ => None,
        };
        if let Some(priority) = subfamily_priority {
            let key = (priority, language_rank);
            if better(&subfamily, key) {
                subfamily = Some((key, text));
            }
        }
    }
    Some((
        family?.1,
        subfamily.map(|(_, text)| text).unwrap_or_default(),
    ))
}

/// Read only the sfnt directory and name table; never load the whole font file into memory (system fonts are often tens of MB).
/// For TTC / OTC take the first face; if parsing fails return None and the caller falls back to the file name.
pub(crate) fn read_font_names(path: &Path) -> Option<(String, String)> {
    let mut file = fs::File::open(path).ok()?;
    let mut header = [0u8; 12];
    file.read_exact(&mut header).ok()?;
    // `ttcf` header: tag(4) + version(4) + numFonts(4) + offsetTable[numFonts],
    // so the u32 immediately after the 12 bytes already read is the sfnt directory offset of the first font.
    let directory = if &header[0..4] == b"ttcf" {
        let mut offset = [0u8; 4];
        file.read_exact(&mut offset).ok()?;
        u64::from(u32::from_be_bytes(offset))
    } else {
        0
    };
    file.seek(SeekFrom::Start(directory)).ok()?;
    let mut sfnt = [0u8; 12];
    file.read_exact(&mut sfnt).ok()?;
    let count = u16::from_be_bytes([sfnt[4], sfnt[5]]) as usize;
    if count == 0 || count > 512 {
        return None;
    }
    let mut records = vec![0u8; count * 16];
    file.read_exact(&mut records).ok()?;
    let mut name_table: Option<(u32, u32)> = None;
    for record in records.chunks_exact(16) {
        if &record[0..4] == b"name" {
            let offset = u32::from_be_bytes([record[8], record[9], record[10], record[11]]);
            let length = u32::from_be_bytes([record[12], record[13], record[14], record[15]]);
            name_table = Some((offset, length));
            break;
        }
    }
    let (offset, length) = name_table?;
    if length < 6 || length > 1 << 20 {
        return None;
    }
    file.seek(SeekFrom::Start(u64::from(offset))).ok()?;
    let mut table = vec![0u8; length as usize];
    file.read_exact(&mut table).ok()?;
    parse_font_name_table(&table)
}

/// Family + Subfamily -> display name. Do not append names like `Regular`; do append weight / slant,
/// so `arial.ttf` and `arialbd.ttf` do not both display as `Arial`.
pub(crate) fn font_label(family: &str, subfamily: &str) -> String {
    let style = subfamily.trim().to_ascii_lowercase();
    let plain = style.is_empty() || matches!(style.as_str(), "regular" | "book" | "normal" | "roman");
    if plain || family.to_ascii_lowercase().contains(&style) {
        family.to_string()
    } else {
        format!("{family} {subfamily}")
    }
}

/// Font ID from config / command line -> full font name shown in the drop-down.
/// If not found, return the ID unchanged (e.g. a manually specified font that was uninstalled).
pub(crate) fn font_display_name(id: &str) -> String {
    system_fonts()
        .iter()
        .find(|font| font.id.eq_ignore_ascii_case(id))
        .map(|font| font.label.clone())
        .unwrap_or_else(|| id.to_string())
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

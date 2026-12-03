//! Config file `config.ini`: paths, favorites, pane layout, window geometry and system settings.

use crate::prelude::*;
use crate::*;

/// Config path: prefer `%APPDATA%\Rufdir\config.ini`; if APPDATA is unavailable, fall back to
/// the executable's directory (portable use). Plain text rather than JSON means backslashes in paths need no escaping,
/// so manual editing does not run into escaping pitfalls.
/// Fixed config location: `config.ini` next to the executable.
/// This lets the whole folder (exe + resources + config.ini) be copied anywhere and work immediately.
pub(crate) fn config_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("config.ini")))
}

/// Older versions kept config in `%APPDATA%\Rufdir\config.ini`. Only when there is no config next to the exe
/// read it once and migrate it, so upgrading does not lose accumulated favorites.
pub(crate) fn legacy_config_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    if appdata.is_empty() {
        return None;
    }
    Some(PathBuf::from(appdata).join("Rufdir").join("config.ini"))
}

/// Factory template shipped next to the exe as `config.default.ini`. The release zip deliberately
/// does NOT contain `config.ini`, so extracting a new version over an old install can never wipe
/// the user's own settings. A fresh install (or a damaged config) is seeded from this template.
pub(crate) fn config_template_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("config.default.ini")))
}

/// Minimal fallback used only when the shipped template is itself missing and a damaged config
/// needs rebuilding. Contains every section the loaders understand.
pub(crate) const MINIMAL_CONFIG: &str = "[Favorites]\n\n[Panes]\nLayout=horizontal\nActivePane=0\n\n[Sidebar]\nCollapsed=0\n\n[System]\nShowHiddenSystem=0\nLanguage=en\nFont=\nFontSize=12\n\n[Theme]\nMode=rust\n\n[Window]\n";

/// Set when a damaged config was rebuilt, so the app can surface one warning at startup.
static CONFIG_REBUILT: AtomicBool = AtomicBool::new(false);

pub(crate) fn config_was_rebuilt() -> bool {
    CONFIG_REBUILT.load(Ordering::Relaxed)
}

/// Canonical name of a config section, accepting the legacy localized spellings.
fn canonical_section(name: &str) -> Option<&'static str> {
    match name {
        "Favorites" | "收藏栏" => Some("Favorites"),
        "Panes" | "分栏" => Some("Panes"),
        "Sidebar" | "侧栏" => Some("Sidebar"),
        "System" => Some("System"),
        "Theme" => Some("Theme"),
        "Window" | "窗口" => Some("Window"),
        _ => None,
    }
}

/// Canonical key inside a section; unknown keys are ignored (and written back as comments on the
/// next save anyway). `Favorites` uses the directory path as its key, so any key is accepted there.
fn canonical_key(section: &str, key: &str) -> Option<String> {
    match section {
        "Favorites" => Some(key.to_string()),
        "Panes" => match key {
            "Layout" | "布局" => Some("Layout".to_string()),
            "ActivePane" | "活动分栏" => Some("ActivePane".to_string()),
            other => {
                let pane = other
                    .strip_prefix("Pane")
                    .or_else(|| other.strip_prefix('栏'))
                    .filter(|index| !index.is_empty() && index.chars().all(|ch| ch.is_ascii_digit()))?;
                Some(format!("Pane{pane}"))
            }
        },
        "Sidebar" => match key {
            "Collapsed" | "收起" => Some("Collapsed".to_string()),
            _ => None,
        },
        "System" => match key {
            "ShowHiddenSystem" | "Language" | "Font" | "FontSize" => Some(key.to_string()),
            _ => None,
        },
        "Theme" => match key {
            "Mode" => Some("Mode".to_string()),
            _ => None,
        },
        "Window" => match key {
            "Position" | "位置" => Some("Position".to_string()),
            "Size" | "大小" => Some("Size".to_string()),
            "Maximized" | "最大化" => Some("Maximized".to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// A config is considered readable when it has at least one recognized section header. Missing
/// individual keys are fine: each loader already falls back to its own default.
pub(crate) fn config_text_is_usable(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim();
        if !(line.starts_with('[') && line.ends_with(']') && line.len() > 2) {
            return false;
        }
        canonical_section(line[1..line.len() - 1].trim()).is_some()
    })
}

/// Pull recognizable `key=value` lines out of a damaged config, normalizing localized names, so
/// the rebuild can keep whatever the user had customized.
pub(crate) fn salvage_config(text: &str) -> Vec<(&'static str, String, String)> {
    let mut section: Option<&'static str> = None;
    let mut recovered = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() > 2 {
            section = canonical_section(line[1..line.len() - 1].trim());
            continue;
        }
        let Some(section) = section else { continue };
        if let Some((key, value)) = line.split_once('=') {
            if let Some(key) = canonical_key(section, key.trim()) {
                recovered.push((section, key, value.trim().to_string()));
            }
        }
    }
    recovered
}

/// Replace an existing `key=` line inside `section`, or insert one just before the next section.
pub(crate) fn set_config_value(text: &mut String, section: &str, key: &str, value: &str) {
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let Some(start) = lines
        .iter()
        .position(|line| line.trim() == format!("[{section}]"))
    else {
        return;
    };
    let end = lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|(_, line)| line.trim().starts_with('[') && line.trim().ends_with(']'))
        .map(|(index, _)| index)
        .unwrap_or(lines.len());
    let existing = (start + 1..end).find(|&index| {
        lines[index]
            .trim()
            .split_once('=')
            .map_or(false, |(candidate, _)| candidate.trim() == key)
    });
    let replacement = format!("{key}={value}");
    let mut rebuilt: Vec<String> = Vec::with_capacity(lines.len() + 1);
    for (index, line) in lines.iter().enumerate() {
        if existing == Some(index) {
            rebuilt.push(replacement.clone());
        } else {
            rebuilt.push(line.clone());
        }
    }
    if existing.is_none() {
        rebuilt.insert(end, replacement);
    }
    *text = rebuilt.join("\n");
    text.push('\n');
}

/// Seed `config.ini` before any loader runs. Called first in `main()`.
///
/// - Healthy config: left completely untouched, so upgrading the app never resets user settings.
/// - Missing config: migrate an old `%APPDATA%\Rufdir\config.ini` if present, else copy the
///   `config.default.ini` template shipped beside the exe.
/// - Damaged config (binary / no recognizable section): back it up as `config.corrupt.<time>.ini`,
///   rebuild from the template, and re-apply every recognizable line from the old file.
pub(crate) fn ensure_config_file() {
    let Some(path) = config_path() else { return };
    if let Ok(bytes) = fs::read(&path) {
        if std::str::from_utf8(&bytes)
            .map(config_text_is_usable)
            .unwrap_or(false)
        {
            return;
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or_default();
        let backup = path.with_file_name(format!("config.corrupt.{stamp}.ini"));
        let _ = fs::write(&backup, &bytes);
        let salvaged = salvage_config(&String::from_utf8_lossy(&bytes));
        let mut rebuilt = config_template_path()
            .and_then(|template| fs::read(&template).ok())
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_else(|| MINIMAL_CONFIG.to_string());
        for (section, key, value) in salvaged {
            set_config_value(&mut rebuilt, section, &key, &value);
        }
        let _ = fs::write(&path, rebuilt);
        CONFIG_REBUILT.store(true, Ordering::Relaxed);
        return;
    }
    // No config.ini: keep the historical APPDATA migration before falling back to the template.
    if let Some(legacy) = legacy_config_path() {
        if let Ok(bytes) = fs::read(&legacy) {
            if std::str::from_utf8(&bytes)
                .map(config_text_is_usable)
                .unwrap_or(false)
            {
                let _ = fs::write(&path, bytes);
                return;
            }
        }
    }
    if let Some(template) = config_template_path() {
        if let Ok(bytes) = fs::read(&template) {
            let _ = fs::write(&path, bytes);
        }
    }
}

/// Read favorites config. Return `None` if the file is missing or unreadable (the caller decides whether to use defaults).
/// Format: in the `[Favorites]` section each line is `path=display name`; the name may be omitted (then the directory name is used);
/// lines starting with `#` / `;` are comments. Display names may contain `=`, so split at the last `=`.
/// Also accepts the legacy localized section name for favorites (converted to English on the next write).
pub(crate) fn load_favorites() -> Option<Vec<(String, PathBuf)>> {
    let path = config_path()?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => {
            // No config next to the exe: check the old location and move it over if present (a write failure is fine,
            // we will retry on the next launch and the in-memory list still works).
            let legacy = fs::read_to_string(legacy_config_path()?).ok()?;
            let _ = fs::write(&path, &legacy);
            legacy
        }
    };
    let mut favorites: Vec<(String, PathBuf)> = Vec::new();
    let mut in_section = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim();
            in_section = name == "Favorites" || name == crate::tr("Favorites");
            continue;
        }
        if !in_section {
            continue;
        }
        let (raw_path, label) = match line.rfind('=') {
            Some(index) => (line[..index].trim(), line[index + 1..].trim()),
            None => (line, ""),
        };
        if raw_path.is_empty() {
            continue;
        }
        let entry_path = PathBuf::from(raw_path);
        let entry_label = if label.is_empty() {
            title_of(&entry_path)
        } else {
            label.to_string()
        };
        if entry_label.is_empty() {
            continue;
        }
        // Keep only the first occurrence when the same directory appears twice.
        if favorites.iter().any(|(_, exist)| exist == &entry_path) {
            continue;
        }
        favorites.push((entry_label, entry_path));
    }
    Some(favorites)
}

/// One pane in config: a list of tab paths (empty path means "drives list") + the active tab index.
pub(crate) struct SavedPane {
    pub(crate) tabs: Vec<PathBuf>,
    pub(crate) active: usize,
}

/// Parsed result of the `[Panes]` section.
pub(crate) struct SavedLayout {
    pub(crate) panes: Vec<SavedPane>,
    pub(crate) layout: PaneLayout,
    pub(crate) active_pane: usize,
}

/// Read the `[Panes]` section: layout direction, active pane, and each pane's tab paths.
/// Return `None` if the file is missing or the section is absent; the caller falls back to the default layout.
/// Format:
/// ```ini
/// [Panes]
/// Layout=horizontal                   # or vertical
/// ActivePane=0
/// Pane0=0|C:\Users\me|D:\work         # active tab index|path|path...; empty path = drives list
/// ```
/// Legacy localized section/key names for panes, layout and active pane are also accepted,
/// as are localized layout values for horizontal / vertical; they are converted to English on the next write.
pub(crate) fn load_saved_layout() -> Option<SavedLayout> {
    let path = config_path()?;
    let text = fs::read_to_string(&path).ok()?;
    let mut in_section = false;
    let mut layout = PaneLayout::Horizontal;
    let mut active_pane = 0usize;
    let mut panes: Vec<SavedPane> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim();
            in_section = name == "Panes" || name == "分栏";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Layout" | "布局" => {
                let value = value.trim();
                layout = if value == "vertical" || value == "上下" {
                    PaneLayout::Vertical
                } else {
                    PaneLayout::Horizontal
                };
            }
            "ActivePane" | "活动分栏" => active_pane = value.trim().parse().unwrap_or(0),
            other => {
                let rest = other
                    .strip_prefix("Pane")
                    .or_else(|| other.strip_prefix('栏'));
                let Some(index) = rest.and_then(|rest| rest.trim().parse::<usize>().ok()) else {
                    continue;
                };
                let mut fields = value.split('|');
                let active = fields
                    .next()
                    .and_then(|item| item.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                // A pane with no paths at all (e.g. only an empty Pane0 entry) still counts as present,
                // and on restore it shows the "drives list" rather than being skipped and falling back to the default directory.
                let tabs: Vec<PathBuf> = fields.map(PathBuf::from).collect();
                if panes.len() <= index {
                    panes.resize_with(index + 1, || SavedPane {
                        tabs: Vec::new(),
                        active: 0,
                    });
                }
                panes[index] = SavedPane { tabs, active };
            }
        }
    }
    if panes.is_empty() {
        return None;
    }
    Some(SavedLayout {
        panes,
        layout,
        active_pane,
    })
}

/// Restore panes from config. If a saved path no longer exists (or was the drives list),
/// that tab falls back to the "drives list" view instead of showing an unopenable empty directory.
pub(crate) fn restore_panes(saved: &SavedLayout) -> Vec<FilePane> {
    let panes: Vec<FilePane> = saved
        .panes
        .iter()
        .map(|saved_pane| {
            let tabs = saved_pane
                .tabs
                .iter()
                .map(|path| {
                    if path.as_os_str().is_empty() || !path.is_dir() {
                        Tab::drives()
                    } else {
                        Tab::new(path.clone())
                    }
                })
                .collect();
            FilePane::from_tabs(tabs, saved_pane.active)
        })
        .collect();
    if panes.is_empty() {
        vec![FilePane::drives()]
    } else {
        panes
    }
}

/// Window geometry: outer window top-left coordinates + inner size (logical pixels) plus the maximized flag.
///
/// Position uses the outer frame (including the title bar) because `ViewportBuilder::with_position`
/// also sets the outer frame; size uses the inner area because it corresponds to `with_inner_size`.
/// Taking each from its own source keeps the window from gradually growing or shrinking across restarts because of title-bar height.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WindowState {
    pub(crate) pos: egui::Pos2,
    pub(crate) inner_size: egui::Vec2,
    pub(crate) maximized: bool,
}

/// Read the `[Window]` section. Return `None` if the section or fields are missing or values look unreasonable;
/// the caller then uses the default 1150x800 size at the screen's top-left corner. Old Chinese key names
/// (legacy localized names for section, position, size and maximized) are also accepted.
pub(crate) fn load_window_geometry() -> Option<WindowState> {
    let path = config_path()?;
    let text = fs::read_to_string(&path).ok()?;
    let mut in_section = false;
    let mut pos: Option<egui::Pos2> = None;
    let mut size: Option<egui::Vec2> = None;
    let mut maximized = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim();
            in_section = name == "Window" || name == "窗口";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            // Format: Position=x,y
            "Position" | "位置" => {
                let mut parts = value.split(',');
                let x = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                let y = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                if let (Some(x), Some(y)) = (x, y) {
                    pos = Some(egui::pos2(x, y));
                }
            }
            // Format: Size=w,h
            "Size" | "大小" => {
                let mut parts = value.split(',');
                let w = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                let h = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                if let (Some(w), Some(h)) = (w, h) {
                    size = Some(egui::vec2(w, h));
                }
            }
            "Maximized" | "最大化" => maximized = value.trim() == "1",
            _ => {}
        }
    }
    let size = size?;
    // Tolerate absurd hand-edited values: treat too-small values as unset so the window can still open.
    if !(200.0..=20000.0).contains(&size.x) || !(150.0..=20000.0).contains(&size.y) {
        return None;
    }
    Some(WindowState {
        pos: pos?,
        inner_size: size,
        maximized,
    })
}

/// Read the collapsed state from the `[Sidebar]` section. Return `None` if the section, field or value is missing/unknown
/// (the caller treats it as expanded). Legacy localized section/key names for the sidebar are also accepted.
pub(crate) fn load_sidebar_collapsed() -> Option<bool> {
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
            in_section = name == "Sidebar" || name == "侧栏";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if matches!(key.trim(), "Collapsed" | "收起") {
            return Some(matches!(value.trim(), "1" | "true" | "yes" | "on"));
        }
    }
    None
}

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

/// Write favorites, pane layout, sidebar state and window geometry back to the config file
/// (write a temporary file then rename, so a power loss mid-write cannot leave a truncated config).
pub(crate) fn write_config(
    favorites: &[(String, PathBuf)],
    layout: PaneLayout,
    panes: &[FilePane],
    active_pane: usize,
    sidebar_collapsed: bool,
    theme: Theme,
    window: Option<WindowState>,
    system: SystemConfig,
) -> io::Result<()> {
    let Some(path) = config_path() else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            crate::tr("Could not find a writable config directory"),
        ));
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut text = String::from(
        "# Rufdir configuration\n\
         # [Favorites] one directory per line: path=display name (name optional, defaults to folder name)\n\
         #   Left empty on first run; Rufdir fills it with your system folders and saves back.\n\
         # [Panes] saved tabs of each pane: PaneN=active index|path|path...\n\
         #   An empty path shows the drive list; lines starting with # or ; are comments.\n\
         # [Sidebar] whether the sidebar is collapsed into a narrow icon rail (1 = collapsed).\n\
         # [System] ShowHiddenSystem=0/1; Language=<lang code>; Font=<font name>; FontSize=8-32 (UI text px).\n\
         #   Language: file name of a lang/<code>.json beside the exe (en, zh, ...).\n\
         #   Font: any .ttf/.ttc/.otf/.otc in the Windows Fonts folder, by file name\n\
         #     without extension (the drop-down shows its full font name); a full\n\
         #     font name is accepted too. Empty = Microsoft YaHei on Chinese Windows,\n\
         #     Segoe UI otherwise.\n\
         # [Theme] last used color scheme: dark, light or rust.\n\
         # [Window] last window position (outer top-left) and inner size, in logical pixels.\n\
         #   Left empty on first run; Rufdir opens at the screen's top-left corner at 1150x800.\n\
         # Rewritten automatically on exit; manual edits take effect on next start.\n\n[Favorites]\n",
    );
    for (label, entry) in favorites {
        text.push_str(&entry.to_string_lossy());
        text.push('=');
        text.push_str(&favorite_label_for(label, system.language));
        text.push('\n');
    }
    text.push_str("\n[Panes]\n");
    text.push_str("Layout=");
    text.push_str(match layout {
        PaneLayout::Horizontal => "horizontal",
        PaneLayout::Vertical => "vertical",
    });
    text.push('\n');
    text.push_str(&format!("ActivePane={active_pane}\n"));
    for (index, pane) in panes.iter().enumerate() {
        text.push_str(&format!("Pane{index}={}", pane.active));
        for tab in &pane.tabs {
            text.push('|');
            // The drives list has no path; leave it empty (read back as "drives list").
            if tab.source == TabSource::Directory {
                text.push_str(&tab.path.to_string_lossy());
            }
        }
        text.push('\n');
    }
    text.push_str("\n[Sidebar]\n");
    text.push_str(&format!("Collapsed={}\n", u8::from(sidebar_collapsed)));
    text.push_str("\n[System]\n");
    text.push_str("# Show directories with Hidden or System attributes (0 = hide, 1 = show).\n");
    text.push_str(&format!(
        "ShowHiddenSystem={}\n",
        u8::from(system.show_hidden_system)
    ));
    text.push_str("# UI language: code = file name of a lang/<code>.json next to the exe\n#   (en = English, zh = Chinese); unknown codes fall back to en.\n");
    text.push_str(&format!("Language={}\n", system.language.config_value()));
    text.push_str("# Font: installed Windows font file name (drop-down shows its full name);\n#   a full font name is accepted too; empty uses the system default.\n");
    text.push_str(&format!("Font={}\n", system.font));
    text.push_str("# FontSize: UI text size in px (8-32).\n");
    text.push_str(&format!("FontSize={}\n", system.font_size));
    text.push_str("\n[Theme]\n");
    text.push_str(&format!("Mode={}\n", theme.config_value()));
    // Always keep the [Window] section header: leave it empty when there is no geometry, so startup uses the default size/position.
    text.push_str("\n[Window]\n");
    if let Some(window) = window {
        text.push_str(&format!(
            "Position={:.0},{:.0}\n",
            window.pos.x, window.pos.y
        ));
        text.push_str(&format!(
            "Size={:.0},{:.0}\n",
            window.inner_size.x, window.inner_size.y
        ));
        text.push_str(&format!("Maximized={}\n", u8::from(window.maximized)));
    }
    let temp = path.with_extension("ini.tmp");
    fs::write(&temp, text)?;
    if let Err(error) = fs::rename(&temp, &path) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

pub(crate) fn default_favorites() -> Vec<(String, PathBuf)> {
    use windows_api::KnownFolder;

    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\"));

    // All six user folders go through the Windows Known Folders API first, so a folder
    // redirected to OneDrive or another drive resolves to its real location just like Desktop.
    // If the API has no entry, fall back to the traditional USERPROFILE\Name directory.
    let resolve = |folder: &str, kind: KnownFolder| {
        #[cfg(windows)]
        let known = windows_api::known_folder(kind);
        #[cfg(not(windows))]
        let known = {
            let _ = kind;
            None
        };
        known.filter(|path| path.is_dir()).or_else(|| {
            let fallback = home.join(folder);
            fallback.is_dir().then_some(fallback)
        })
    };

    let mut favorites = vec![(crate::tr("Home").to_string(), home.clone())];
    if let Some(path) = resolve("Desktop", KnownFolder::Desktop) {
        favorites.push((crate::tr("Desktop").to_string(), path));
    }
    let folders = [
        (crate::tr("Documents"), "Documents", KnownFolder::Documents),
        (crate::tr("Downloads"), "Downloads", KnownFolder::Downloads),
        (crate::tr("Pictures"), "Pictures", KnownFolder::Pictures),
        (crate::tr("Music"), "Music", KnownFolder::Music),
        (crate::tr("Videos"), "Videos", KnownFolder::Videos),
    ];
    for (label, folder, kind) in folders {
        if let Some(path) = resolve(folder, kind) {
            favorites.push((label.to_string(), path));
        }
    }
    favorites
}

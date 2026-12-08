use crate::prelude::*;
use crate::*;

/// Read favorites config. Return `None` if the file is missing or unreadable (the caller decides whether to use defaults).
/// Format: in the `[Favorites]` section each line is `path=display name`; the name may be omitted (then the directory name is used);
/// lines starting with `#` / `;` are comments. Display names may contain `=`, so split at the last `=`.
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
            in_section = name == "Favorites";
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
            in_section = name == "Panes";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Layout" => {
                let value = value.trim();
                layout = if value == "vertical" {
                    PaneLayout::Vertical
                } else {
                    PaneLayout::Horizontal
                };
            }
            "ActivePane" => active_pane = value.trim().parse().unwrap_or(0),
            other => {
                let rest = other.strip_prefix("Pane");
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
/// the caller then uses the default 1150x800 size at the screen's top-left corner.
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
            in_section = name == "Window";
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
            "Position" => {
                let mut parts = value.split(',');
                let x = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                let y = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                if let (Some(x), Some(y)) = (x, y) {
                    pos = Some(egui::pos2(x, y));
                }
            }
            // Format: Size=w,h
            "Size" => {
                let mut parts = value.split(',');
                let w = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                let h = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                if let (Some(w), Some(h)) = (w, h) {
                    size = Some(egui::vec2(w, h));
                }
            }
            "Maximized" => maximized = value.trim() == "1",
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
/// (the caller treats it as expanded).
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
            in_section = name == "Sidebar";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if matches!(key.trim(), "Collapsed") {
            return Some(matches!(value.trim(), "1" | "true" | "yes" | "on"));
        }
    }
    None
}

/// Read the expanded sidebar width from `[Sidebar] Width`. Out-of-range or non-numeric values are
/// ignored so a hand-edited config cannot make the sidebar unusable.
pub(crate) fn load_sidebar_width() -> Option<f32> {
    let path = config_path()?;
    let text = fs::read_to_string(&path).ok()?;
    parse_sidebar_width(&text)
}

/// Pure parser used by both the loader and the tests.
pub(crate) fn parse_sidebar_width(text: &str) -> Option<f32> {
    let mut in_section = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line[1..line.len() - 1].trim() == "Sidebar";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "Width" {
            let width = value.trim().parse::<f32>().ok()?;
            return (width.is_finite() && (140.0..=2000.0).contains(&width)).then_some(width);
        }
    }
    None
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

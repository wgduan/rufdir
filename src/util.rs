//! Miscellaneous utilities: drive refresh, path parsing, default icons, hidden-attribute filtering and formatting.

use crate::prelude::*;
use crate::*;

pub(crate) fn refresh_drives() -> Vec<DriveInfo> {
    #[cfg(windows)]
    {
        windows_api::logical_drives()
            .into_iter()
            .map(|path| {
                let (free, total) = windows_api::disk_usage(&path).unwrap_or((0, 0));
                let kind = match windows_api::drive_type(&path) {
                    2 => crate::tr("Removable disk"),
                    3 => crate::tr("Local disk"),
                    4 => crate::tr("Network drive"),
                    5 => crate::tr("CD/DVD drive"),
                    6 => crate::tr("Virtual disk"),
                    _ => crate::tr("Drive"),
                };
                DriveInfo {
                    name: path,
                    total,
                    free,
                    kind,
                }
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        vec![DriveInfo {
            name: "/".to_string(),
            total: 0,
            free: 0,
            kind: crate::tr("Root directory"),
        }]
    }
}

/// Normalize a UNC address typed by the user. Both `\\host\share` and `//host/share`
/// are accepted; the returned path always uses backslashes and exactly two leading ones.
pub(crate) fn normalize_unc_input(input: &str) -> Option<String> {
    let text = input.trim();
    if !text.starts_with("\\\\") && !text.starts_with("//") {
        return None;
    }
    let converted: String = text
        .chars()
        .map(|character| if character == '/' { '\\' } else { character })
        .collect();
    let body = converted.trim_start_matches('\\');
    if body.is_empty() {
        return None;
    }
    Some(format!(r"\\{}", body))
}

/// A UNC server root (`\\host`) is a virtual directory, not a filesystem path.
pub(crate) fn is_network_server_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if !text.starts_with("\\\\") || text.starts_with(r"\\?\") {
        return false;
    }
    let body = text
        .trim_start_matches('\\')
        .trim_end_matches(&['\\', '/'][..]);
    !body.is_empty() && !body.contains('\\') && !body.contains('/')
}

/// Return `\\host` when `path` is the root of a UNC share, with or without a trailing separator.
pub(crate) fn unc_share_parent(path: &Path) -> Option<PathBuf> {
    let text = path.to_string_lossy();
    if !text.starts_with("\\\\") || text.starts_with(r"\\?\") {
        return None;
    }
    let trimmed = text.trim_end_matches(&['\\', '/'][..]);
    let body = trimmed.trim_start_matches('\\');
    let mut parts = body.split('\\');
    let host = parts.next()?;
    let share = parts.next()?;
    if host.is_empty() || share.is_empty() || parts.next().is_some() {
        return None;
    }
    Some(PathBuf::from(format!(r"\\{}", host)))
}

pub(crate) fn resolve_path(input: &str, base: &Path) -> PathBuf {
    let text = input.trim();
    if let Some(unc) = normalize_unc_input(text) {
        return PathBuf::from(unc);
    }
    let mut path = PathBuf::from(text);
    if !path.is_absolute() {
        if let Some(rest) = text.strip_prefix('~') {
            if let Some(home) = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(PathBuf::from)
            {
                let rest = rest.trim_start_matches(&['\\', '/'][..]);
                path = home.join(rest);
            } else {
                path = base.join(path);
            }
        } else {
            path = base.join(path);
        }
    }
    path
}

pub(crate) fn default_folder_icon() -> egui::ColorImage {
    let mut image = egui::ColorImage::new([16, 16], egui::Color32::TRANSPARENT);
    let dark = egui::Color32::from_rgb(150, 105, 20);
    let body = egui::Color32::from_rgb(240, 190, 60);
    let light = egui::Color32::from_rgb(255, 220, 110);
    for y in 4..=13 {
        for x in 1..=14 {
            image.pixels[y * 16 + x] = if y == 4 || y == 13 || x == 1 || x == 14 {
                dark
            } else {
                body
            };
        }
    }
    for x in 2..=6 {
        image.pixels[2 * 16 + x] = dark;
        image.pixels[3 * 16 + x] = light;
    }
    image
}

pub(crate) fn default_file_icon() -> egui::ColorImage {
    let mut image = egui::ColorImage::new([16, 16], egui::Color32::TRANSPARENT);
    let border = egui::Color32::from_rgb(120, 130, 145);
    let page = egui::Color32::from_rgb(245, 246, 248);
    let fold = egui::Color32::from_rgb(175, 185, 198);
    for y in 1..=14 {
        for x in 3..=12 {
            image.pixels[y * 16 + x] = if y == 1 || y == 14 || x == 3 || x == 12 {
                border
            } else {
                page
            };
        }
    }
    for offset in 0..4 {
        image.pixels[(1 + offset) * 16 + (12 - offset)] = fold;
    }
    image
}

/// Currently effective value of "show hidden / system entries" from system settings.
/// Read by `Tab::reload` when listing directories; initialized from `[System]` at startup,
/// updated by Apply / Save in the settings window and rolled back by Cancel.
pub(crate) static SHOW_HIDDEN_SYSTEM: AtomicBool = AtomicBool::new(false);

pub(crate) fn show_hidden_system() -> bool {
    SHOW_HIDDEN_SYSTEM.load(Ordering::Relaxed)
}

pub(crate) fn set_show_hidden_system(value: bool) {
    SHOW_HIDDEN_SYSTEM.store(value, Ordering::Relaxed);
}

/// Whether this entry (file or directory) should be hidden from the file list.
#[cfg(windows)]
pub(crate) fn should_hide_entry(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x02;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x04;
    let attributes = metadata.file_attributes();
    attributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
}

#[cfg(not(windows))]
pub(crate) fn should_hide_entry(metadata: &fs::Metadata) -> bool {
    // On non-Windows platforms there is no hidden/system attribute, so no extra filtering is done.
    let _ = metadata;
    false
}

pub(crate) fn icon_key(entry: &FileEntry) -> String {
    if entry.is_dir {
        // Windows drive roots (C:\) and the Unix root (/) have parent None;
        // ordinary subdirectories always have a parent, so drives are not misidentified.
        if entry.path.has_root() && entry.path.parent().is_none() {
            return "__drive__".to_string();
        }
        return "__folder__".to_string();
    }
    Path::new(&entry.name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| format!(".{}", extension.to_lowercase()))
        .unwrap_or_else(|| "__file__".to_string())
}

pub(crate) fn title_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

pub(crate) fn system_time_secs(time: Option<SystemTime>) -> u64 {
    time.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Split a path into breadcrumbs: (text for this segment, full path up to this segment).
pub(crate) fn breadcrumb_segments(path: &Path) -> Vec<(String, PathBuf)> {
    use std::path::Component;
    let mut segments: Vec<(String, PathBuf)> = Vec::new();
    let mut current = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                current.push(prefix.as_os_str());
            }
            Component::RootDir => {
                // Merge the drive letter and root into one segment displayed as "C:\".
                current.push(std::path::MAIN_SEPARATOR.to_string());
                segments.push((current.display().to_string(), current.clone()));
            }
            Component::CurDir => {}
            Component::ParentDir => {
                current.push("..");
                segments.push(("..".to_string(), current.clone()));
            }
            Component::Normal(name) => {
                current.push(name);
                segments.push((name.to_string_lossy().into_owned(), current.clone()));
            }
        }
    }
    if segments.is_empty() {
        segments.push((path.display().to_string(), path.to_path_buf()));
    }
    segments
}

/// Compact capacity display: 124GB (integer, no spaces, no decimals), used in the drives list.
pub(crate) fn format_capacity(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{}B", bytes)
    } else {
        format!("{:.0}{}", value, UNITS[unit])
    }
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

pub(crate) fn format_time(seconds: u64) -> String {
    if seconds == 0 {
        return "-".to_string();
    }
    let days = (seconds / 86_400) as i64;
    let remainder = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        year,
        month,
        day,
        remainder / 3600,
        (remainder % 3600) / 60
    )
}

pub(crate) fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let days = days_since_epoch + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

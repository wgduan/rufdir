use crate::prelude::*;
use crate::*;

/// Set when a damaged config was rebuilt, so the app can surface one warning at startup.
static CONFIG_REBUILT: AtomicBool = AtomicBool::new(false);

pub(crate) fn config_was_rebuilt() -> bool {
    CONFIG_REBUILT.load(Ordering::Relaxed)
}

/// Canonical name of a config section.
fn canonical_section(name: &str) -> Option<&'static str> {
    match name {
        "Favorites" => Some("Favorites"),
        "Panes" => Some("Panes"),
        "Sidebar" => Some("Sidebar"),
        "System" => Some("System"),
        "Theme" => Some("Theme"),
        "Window" => Some("Window"),
        _ => None,
    }
}

/// Canonical key inside a section; unknown keys are ignored (and written back as comments on the
/// next save anyway). `Favorites` uses the directory path as its key, so any key is accepted there.
fn canonical_key(section: &str, key: &str) -> Option<String> {
    match section {
        "Favorites" => Some(key.to_string()),
        "Panes" => match key {
            "Layout" => Some("Layout".to_string()),
            "ActivePane" => Some("ActivePane".to_string()),
            other => {
                let pane = other
                    .strip_prefix("Pane")
                    .filter(|index| !index.is_empty() && index.chars().all(|ch| ch.is_ascii_digit()))?;
                Some(format!("Pane{pane}"))
            }
        },
        "Sidebar" => match key {
            "Collapsed" => Some("Collapsed".to_string()),
            "Width" => Some("Width".to_string()),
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
            "Position" => Some("Position".to_string()),
            "Size" => Some("Size".to_string()),
            "Maximized" => Some("Maximized".to_string()),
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

/// Pull recognizable `key=value` lines out of a damaged config, so the rebuild can keep
/// whatever the user had customized.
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
    let Some(path) = config_path() else {
        crate::error_log!("config path unavailable; running with defaults");
        return;
    };
    if let Ok(bytes) = fs::read(&path) {
        if std::str::from_utf8(&bytes)
            .map(config_text_is_usable)
            .unwrap_or(false)
        {
            crate::debug_log!("config healthy: {}", path.display());
            return;
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or_default();
        let backup = path.with_file_name(format!("config.corrupt.{stamp}.ini"));
        crate::error_log!(
            "damaged config {}; backing up to {}",
            path.display(),
            backup.display()
        );
        if let Err(error) = fs::write(&backup, &bytes) {
            crate::error_log!("could not back up damaged config: {}", error);
        }
        let salvaged = salvage_config(&String::from_utf8_lossy(&bytes));
        let mut rebuilt = config_template_path()
            .and_then(|template| fs::read(&template).ok())
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_else(|| MINIMAL_CONFIG.to_string());
        for (section, key, value) in salvaged {
            set_config_value(&mut rebuilt, section, &key, &value);
        }
        if let Err(error) = fs::write(&path, rebuilt) {
            crate::error_log!("could not rebuild damaged config: {}", error);
        } else {
            crate::info_log!("config rebuilt from template with salvaged values");
        }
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
                if let Err(error) = fs::write(&path, bytes) {
                    crate::error_log!("could not migrate legacy config: {}", error);
                } else {
                    crate::info_log!("config migrated from {}", legacy.display());
                }
                return;
            }
        }
    }
    if let Some(template) = config_template_path() {
        if let Ok(bytes) = fs::read(&template) {
            if let Err(error) = fs::write(&path, bytes) {
                crate::error_log!("could not seed config from template: {}", error);
            } else {
                crate::info_log!("config seeded from {}", template.display());
            }
        } else {
            crate::error_log!("config template unreadable: {}", template.display());
        }
    } else {
        crate::error_log!("config template not found next to executable");
    }
}

//! UI language and text. Translations live in `lang/*.json` next to the executable,
//! loaded at startup; a new language only needs a new JSON file there.
//!
//! Each file is a flat `{ "key": "text" }` map. `en.json` is the fallback for missing keys
//! and the default when no / an unknown language is configured. Keys are the English text
//! itself (`tr` / `tf!` call sites pass it), plus `favorite:<name>` for default folder names
//! and the optional `_language_name` for the drop-down label.

use crate::prelude::*;
use serde_json::Value;
use std::sync::{OnceLock, RwLock};

/// A loaded language: stable code (file stem, e.g. `en`, `zh`) and its display name.
#[derive(Clone, Debug)]
struct LanguageInfo {
    code: String,
    label: String,
}

/// All languages discovered in `lang/` at startup. Index 0 is English (or the first file
/// when English is absent) and is used as the fallback. Empty until `init_languages` runs.
static LANGUAGES: OnceLock<Vec<LanguageInfo>> = OnceLock::new();

/// Translation table for the active language: key -> translated text.
static UI_TEXTS: OnceLock<RwLock<HashMap<String, &'static str>>> = OnceLock::new();
/// Fallback table (English resource), consulted for keys missing in the active language.
static FALLBACK_TEXTS: OnceLock<HashMap<String, String>> = OnceLock::new();
/// Index into `LANGUAGES` for the active language.
static UI_LANGUAGE: AtomicUsize = AtomicUsize::new(0);
/// Current language code (file stem), kept as a String for config round-trips.
static UI_LANGUAGE_CODE: OnceLock<Mutex<String>> = OnceLock::new();
/// Ordered list of (code, label) for the settings drop-down, derived from `LANGUAGES`.
static LANGUAGE_CHOICES: OnceLock<Vec<(String, String)>> = OnceLock::new();

/// Directory holding the language resource files: `lang/` next to the running executable.
fn lang_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join("lang"))
}

fn read_lang_file(path: &Path) -> Option<HashMap<String, String>> {
    let bytes = fs::read(path).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let object = value.as_object()?;
    let mut map = HashMap::with_capacity(object.len());
    for (key, val) in object {
        if let Some(text) = val.as_str() {
            map.insert(key.clone(), text.to_owned());
        }
    }
    Some(map)
}

/// Discover all language files and load the English fallback. Call once, before any `tr()`.
/// Files are `lang/<code>.json`; `<code>` is the config value (e.g. `en`, `zh`). English is
/// always first so an unknown / missing code falls back to it.
pub(crate) fn init_languages() {
    let dir = match lang_dir() {
        Some(dir) => dir,
        None => {
            let _ = LANGUAGES.set(Vec::new());
            let _ = FALLBACK_TEXTS.set(HashMap::new());
            let _ = UI_TEXTS.set(RwLock::new(HashMap::new()));
            let _ = UI_LANGUAGE_CODE.set(Mutex::new("en".to_owned()));
            return;
        }
    };
    let mut discovered: Vec<(String, HashMap<String, String>, String)> = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(code) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else {
                continue;
            };
            let Some(map) = read_lang_file(&path) else {
                continue;
            };
            let label = map
                .get("_language_name")
                .cloned()
                .unwrap_or_else(|| code.to_uppercase());
            discovered.push((code, map, label));
        }
    }
    discovered.sort_by(|a, b| a.0.cmp(&b.0));
    // Put English first so index 0 is the default / fallback language.
    if let Some(pos) = discovered.iter().position(|item| item.0 == "en") {
        let en = discovered.remove(pos);
        discovered.insert(0, en);
    }

    let fallback = discovered
        .iter()
        .find(|item| item.0 == "en")
        .or_else(|| discovered.first())
        .map(|item| item.1.clone())
        .unwrap_or_default();
    let infos: Vec<LanguageInfo> = discovered
        .iter()
        .map(|(code, _, label)| LanguageInfo {
            code: code.clone(),
            label: label.clone(),
        })
        .collect();
    let choices: Vec<(String, String)> = discovered
        .iter()
        .map(|(code, _, label)| (code.clone(), label.clone()))
        .collect();

    let _ = FALLBACK_TEXTS.set(fallback.clone());
    let leaked: HashMap<String, &'static str> = fallback.iter().map(|(k, v)| (k.clone(), Box::leak(v.clone().into_boxed_str()) as &'static str)).collect();
    let _ = UI_TEXTS.set(RwLock::new(leaked));
    let _ = LANGUAGES.set(infos);
    let _ = LANGUAGE_CHOICES.set(choices);
    let _ = UI_LANGUAGE_CODE.set(Mutex::new("en".to_owned()));
}

/// Select the active language by config code. Unknown codes fall back to English (index 0).
/// Must be called after `init_languages` and before the UI is built.
pub(crate) fn set_language_code(code: &str) {
    let languages = LANGUAGES.get_or_init(Vec::new);
    let normalized = code.trim().to_ascii_lowercase();
    let index = languages
        .iter()
        .position(|info| info.code == normalized)
        .unwrap_or(0);
    UI_LANGUAGE.store(index, Ordering::Relaxed);
    if let Some(active) = LANGUAGES.get().and_then(|l| l.get(index)) {
        let map = lang_dir()
            .and_then(|dir| read_lang_file(&dir.join(format!("{}.json", active.code))))
            .unwrap_or_default();
        if let Some(slot) = UI_TEXTS.get() {
            if let Ok(mut guard) = slot.write() {
                *guard = map
                    .into_iter()
                    .map(|(k, v)| (k, Box::leak(v.into_boxed_str()) as &'static str))
                    .collect();
            }
        }
    }
    if let Some(slot) = UI_LANGUAGE_CODE.get() {
        if let Ok(mut guard) = slot.lock() {
            let chosen = languages
                .get(index)
                .map(|info| info.code.clone())
                .unwrap_or_else(|| "en".to_owned());
            *guard = chosen;
        }
    }
}

/// Drop-down options: `(code, label)` for each discovered language file.
pub(crate) fn language_choices() -> &'static [(String, String)] {
    LANGUAGE_CHOICES.get_or_init(Vec::new).as_slice()
}

/// A language value stored in the config. Copy so `SystemConfig` stays cheap to compare.
/// The `code` is an index into the discovered language list; `0` is English / fallback.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Language {
    code: u8,
}

impl Language {
    /// Config value: the discovered language code for this index.
    pub(crate) fn config_value(self) -> String {
        LANGUAGES
            .get()
            .and_then(|l| l.get(self.code as usize))
            .map(|info| info.code.clone())
            .unwrap_or_else(|| "en".to_owned())
    }

    /// Parse a config code into a Language. Unknown codes resolve to the fallback.
    pub(crate) fn from_config(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        // Common English aliases keep old config files working.
        let normalized = match normalized.as_str() {
            "english" => "en".to_owned(),
            "cn" | "chinese" => "zh".to_owned(),
            other => other.to_owned(),
        };
        let languages = LANGUAGES.get_or_init(Vec::new);
        if let Some(index) = languages
            .iter()
            .position(|info| info.code == normalized)
        {
            return Some(Self { code: index as u8 });
        }
        // Before discovery (unit tests / very early config load) accept en/zh optimistically.
        match normalized.as_str() {
            "en" => Some(Self { code: 0 }),
            "zh" => Some(Self { code: 1 }),
            _ => None,
        }
    }

    /// Name shown in the settings drop-down, from the resource file's `_language_name`.
    pub(crate) fn label(self) -> String {
        LANGUAGES
            .get()
            .and_then(|l| l.get(self.code as usize))
            .map(|info| info.label.clone())
            .unwrap_or_else(|| self.config_value().to_uppercase())
    }

    /// Index into the discovered language list (tests use this to verify code parsing).
    #[cfg(test)]
    pub(crate) fn code(self) -> u8 {
        self.code
    }

    /// The default language (English / fallback).
    pub(crate) fn default() -> Self {
        Self { code: 0 }
    }
}

/// Look up one UI text by key. Falls back to the English resource, then to the key itself.
pub(crate) fn tr(key: &str) -> &str {
    if let Some(slot) = UI_TEXTS.get() {
        if let Ok(guard) = slot.read() {
            if let Some(text) = guard.get(key) {
                return text;
            }
        }
    }
    if let Some(map) = FALLBACK_TEXTS.get() {
        if let Some(text) = map.get(key) {
            return text.as_str();
        }
    }
    key
}

/// Default favorite names follow the UI language; names given by the user stay unchanged.
pub(crate) fn favorite_label_for(label: &str, _language: Language) -> String {
    for name in [
        "Home",
        "Desktop",
        "Documents",
        "Downloads",
        "Pictures",
        "Music",
        "Videos",
    ] {
        let key = format!("favorite:{name}");
        let translated = tr(&key);
        if label == name || label == translated {
            return translated.to_owned();
        }
    }
    label.to_owned()
}

/// UI text with parameters: templates use `{}` placeholders and the values are substituted
/// in order. Resources are loaded at runtime, so `format!` (compile-time literal only) cannot
/// be used here.
pub(crate) fn format_template(template: &str, args: &[String]) -> String {
    let mut result = template.to_owned();
    for arg in args {
        if let Some(pos) = result.find("{}") {
            result.replace_range(pos..pos + 2, arg);
        }
    }
    result
}

/// Format a translated template with positional arguments.
#[macro_export]
macro_rules! tf {
    ($key:literal $(, $arg:expr)* $(,)?) => {
        $crate::format_template(
            $crate::tr($key),
            &[$($crate::to_template_arg(&$arg)),*],
        )
    };
}

/// Convert a value used in `tf!` into its display string.
pub(crate) fn to_template_arg<T: std::fmt::Display>(value: &T) -> String {
    value.to_string()
}

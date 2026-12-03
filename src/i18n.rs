//! UI language and text: `Language` enum, `tr()` / `tf!` and the runtime language switch.

use crate::prelude::*;

/// UI language. `[System] Language=en|zh`, English by default.
///
/// Adding a language later needs no change to the settings drop-down; just:
/// 1. add a variant to the enum and include it in `ALL`;
/// 2. complete the dispatch in `config_value` / `from_config` / `label` / `code`;
/// 3. the text layer `tr()` / `tf!` currently dispatches binary "Chinese / other-English"; change it to
///    look up a multilingual table by `current_language()`; same for `favorite_label_for()`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Language {
    English,
    Chinese,
}

impl Language {
    /// Single source of truth for drop-down options; adding a language only changes here and the UI gains an item automatically.
    pub(crate) const ALL: [Self; 2] = [Self::English, Self::Chinese];

    pub(crate) fn config_value(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Chinese => "zh",
        }
    }

    pub(crate) fn from_config(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "en" | "english" => Some(Self::English),
            "zh" | "cn" | "chinese" | "中文" => Some(Self::Chinese),
            _ => None,
        }
    }

    /// Show each language in its own name, as language pickers conventionally do.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Chinese => "中文",
        }
    }

    /// Global state stores a code rather than a bool, so adding languages later needs no storage change.
    pub(crate) fn code(self) -> u8 {
        match self {
            Self::English => 0,
            Self::Chinese => 1,
        }
    }

    pub(crate) fn from_code(code: u8) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|language| language.code() == code)
            .unwrap_or(Self::English)
    }
}

/// Current UI language, initialized from `[System]` at startup. 0 = English; see `Language::code`.
pub(crate) static UI_LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub(crate) fn current_language() -> Language {
    Language::from_code(UI_LANGUAGE.load(Ordering::Relaxed))
}

/// `tr()` / `tf!` still dispatch binary text: Chinese uses Chinese, everything else uses English for now.
pub(crate) fn is_chinese() -> bool {
    current_language() == Language::Chinese
}

pub(crate) fn set_language(language: Language) {
    UI_LANGUAGE.store(language.code(), Ordering::Relaxed);
}

/// Get one UI text. All UI strings go through here to select by the current language.
pub(crate) fn tr(en: &'static str, zh: &'static str) -> &'static str {
    if is_chinese() {
        zh
    } else {
        en
    }
}

/// Default favorite names follow the UI language; names given by the user stay unchanged.
pub(crate) fn favorite_label_for(label: &str, language: Language) -> String {
    const PAIRS: [(&str, &str); 7] = [
        ("Home", "主目录"),
        ("Desktop", "桌面"),
        ("Documents", "文档"),
        ("Downloads", "下载"),
        ("Pictures", "图片"),
        ("Music", "音乐"),
        ("Videos", "视频"),
    ];
    for (en, zh) in PAIRS {
        if label == en || label == zh {
            return (if language == Language::Chinese { zh } else { en }).to_string();
        }
    }
    label.to_string()
}

/// UI text with parameters: the two format strings must have matching placeholders.
#[macro_export]
macro_rules! tf {
    ($en:literal, $zh:literal $(, $arg:expr)* $(,)?) => {
        if $crate::is_chinese() {
            format!($zh $(, $arg)*)
        } else {
            format!($en $(, $arg)*)
        }
    };
}

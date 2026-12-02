//! 界面语言与文案：`Language` 枚举、`tr()` / `tf!` 以及运行期语言开关。

use crate::prelude::*;

/// 界面语言。`[System] Language=en|zh`，默认英文。
///
/// 以后要增加语言，配置界面的下拉框无需改动，只需：
/// 1. 在枚举里加变体并加进 `ALL`；
/// 2. 补齐 `config_value` / `from_config` / `label` / `code` 的分派；
/// 3. 文案层 `tr()` / `tf!` 目前是「中文 / 其他英文」二元分派，改为按
///    `current_language()` 查多语言表；`favorite_label_for()` 同理。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Language {
    English,
    Chinese,
}

impl Language {
    /// 下拉框选项的唯一数据源；加语言时只改这里，界面自动多出一项。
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

    /// 用各语言自己的名字显示，是语言选择器的惯例。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Chinese => "中文",
        }
    }

    /// 全局状态存编码而不是 bool：以后加语言不用再改存储层。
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

/// 当前界面语言，启动时由 `[System]` 初始化。0 = English，见 `Language::code`。
pub(crate) static UI_LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub(crate) fn current_language() -> Language {
    Language::from_code(UI_LANGUAGE.load(Ordering::Relaxed))
}

/// `tr()` / `tf!` 仍按二元文案分派：中文用中文，其余暂用英文。
pub(crate) fn is_chinese() -> bool {
    current_language() == Language::Chinese
}

pub(crate) fn set_language(language: Language) {
    UI_LANGUAGE.store(language.code(), Ordering::Relaxed);
}

/// 取一条界面文案。所有界面文字都通过这里按当前语言选择。
pub(crate) fn tr(en: &'static str, zh: &'static str) -> &'static str {
    if is_chinese() {
        zh
    } else {
        en
    }
}

/// 默认收藏项的名字随界面语言切换；用户自己起的名字保持原样。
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

/// 带参数的界面文案：两个格式串必须有一致的占位符。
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

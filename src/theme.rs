//! 配色方案：浅色 / 深色 / 铁锈三套 `Visuals` 与配置读取。

use crate::prelude::*;
use crate::*;

/// 界面配色：浅色 / 深色 / 铁锈三套，可在标题栏下方的工具栏里随时切换，
/// 默认值也可用 `--theme=light|dark|rust` / `RUFDIR_THEME` 指定。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Theme {
    Dark,
    Light,
    Rust,
}

impl Theme {
    pub(crate) fn visuals(self) -> egui::Visuals {
        match self {
            Self::Dark => egui::Visuals::dark(),
            Self::Light => egui::Visuals::light(),
            Self::Rust => {
                // 暖黑底 + 铁锈橙强调色；在默认深色上统一调色，保留完整的交互状态样式。
                let mut visuals = egui::Visuals::dark();
                visuals.panel_fill = egui::Color32::from_rgb(0x24, 0x1D, 0x19);
                visuals.window_fill = egui::Color32::from_rgb(0x1C, 0x16, 0x13);
                visuals.extreme_bg_color = egui::Color32::from_rgb(0x16, 0x11, 0x0F);
                visuals.faint_bg_color = egui::Color32::from_rgb(0x30, 0x25, 0x20);
                visuals.override_text_color = Some(egui::Color32::from_rgb(0xF3, 0xE7, 0xDC));
                // 高亮底色压暗一档：暖白文字在选中行 / 当前标签上对比更清晰。
                visuals.selection.bg_fill = egui::Color32::from_rgb(0x7A, 0x3B, 0x25);
                visuals.selection.stroke = egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgb(0xBE, 0x6B, 0x48),
                );
                visuals.hyperlink_color = egui::Color32::from_rgb(0xBE, 0x6B, 0x48);
                let hovered = egui::Color32::from_rgba_premultiplied(0x7A, 0x3B, 0x25, 52);
                let active = egui::Color32::from_rgb(0x5E, 0x2C, 0x1C);
                let border = egui::Color32::from_rgb(0x5A, 0x43, 0x37);
                for style in [
                    &mut visuals.widgets.noninteractive,
                    &mut visuals.widgets.inactive,
                ] {
                    style.bg_fill = style.bg_fill.lerp_to_gamma(visuals.panel_fill, 0.45);
                    style.weak_bg_fill = style.weak_bg_fill.lerp_to_gamma(visuals.faint_bg_color, 0.35);
                    style.bg_stroke.color = border;
                }
                visuals.widgets.hovered.bg_fill = hovered;
                visuals.widgets.hovered.weak_bg_fill = hovered;
                visuals.widgets.hovered.bg_stroke.color = visuals.selection.stroke.color;
                visuals.widgets.active.bg_fill = active;
                visuals.widgets.active.weak_bg_fill = active;
                visuals.widgets.active.bg_stroke.color = visuals.selection.stroke.color;
                visuals.widgets.open.bg_fill = hovered;
                visuals.widgets.open.weak_bg_fill = hovered;
                visuals.widgets.open.bg_stroke.color = visuals.selection.stroke.color;
                visuals
            }
        }
    }

    /// 这一套配色的名字（配色菜单与提示文字用）。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Dark => crate::tr("Dark", "深色"),
            Self::Light => crate::tr("Light", "浅色"),
            Self::Rust => crate::tr("Rust", "铁锈"),
        }
    }

    /// 配色的清单，顺序即菜单里的顺序。
    pub(crate) const ALL: [Theme; 3] = [Theme::Light, Theme::Dark, Theme::Rust];
}

/// 命令行 / 环境变量里显式指定的配色（`--theme=light|dark|rust` / `RUFDIR_THEME`）。
/// 没指定或值不认识时返回 `None`，交给配置文件里的记忆值决定。
pub(crate) fn resolve_theme_arg() -> Option<Theme> {
    let requested = std::env::args()
        .find_map(|a| a.strip_prefix("--theme=").map(|s| s.to_string()))
        .or_else(|| std::env::var("RUFDIR_THEME").ok())?;
    let value = requested.trim().to_ascii_lowercase();
    if value.starts_with("light") || value.starts_with("white") || value.starts_with("浅色") {
        Some(Theme::Light)
    } else if value.starts_with("dark") || value.starts_with("black") || value.starts_with("深色") {
        Some(Theme::Dark)
    } else if value.starts_with("rust") || value.starts_with("铁锈") {
        Some(Theme::Rust)
    } else {
        None
    }
}

/// 读取 `[Theme]` 段里记住的配色。缺段/缺字段/值不认识时返回 `None`。
/// 键名兼容中文写法（`[主题]` / `配色` / `模式`）。
pub(crate) fn load_theme() -> Option<Theme> {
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
            in_section = name == "Theme" || name == "主题";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !matches!(key.trim(), "Mode" | "配色" | "模式") {
            continue;
        }
        return match value.trim().to_ascii_lowercase().as_str() {
            "light" | "浅色" => Some(Theme::Light),
            "dark" | "深色" => Some(Theme::Dark),
            "rust" | "铁锈" => Some(Theme::Rust),
            _ => None,
        };
    }
    None
}

/// 启动时的配色：命令行/环境变量 > 配置文件里上次用的 > 默认铁锈色。
/// 运行中在配色菜单里选另一种时会立即写回配置文件。
pub(crate) fn resolve_theme() -> Theme {
    resolve_theme_arg().or_else(load_theme).unwrap_or(Theme::Rust)
}

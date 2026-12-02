#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Rufdir —— Windows 双栏文件管理器。
//!
//! 代码按功能分模块，`main.rs` 只负责声明模块、重导出内部项与启动程序：
//!
//! - `platform`：Windows API / 外壳 / 文件操作 / 右键菜单 / 图标
//! - `app`：`FileExplorerApp` 主体、侧栏、分栏、弹窗、快捷键
//! - `tab` / `pane` / `model`：标签页、分栏与数据模型
//! - `fonts` / `theme` / `i18n` / `filter`：字体、配色、语言与快速过滤
//! - `config` / `fileops` / `icons` / `ui` / `util` / `svg_icon`：配置、
//!   文件操作与通用工具

mod prelude;

mod i18n;
mod filter;
mod fonts;
mod theme;
mod model;
mod tab;
mod pane;
mod config;
mod fileops;
mod ui;
mod icons;
pub(crate) mod svg_icon;
mod util;
mod platform;
mod app;

#[cfg(test)]
mod tests;

pub(crate) use app::*;
pub(crate) use config::*;
pub(crate) use fileops::*;
pub(crate) use filter::*;
pub(crate) use fonts::*;
pub(crate) use i18n::*;
pub(crate) use icons::*;
pub(crate) use model::*;
pub(crate) use pane::*;
pub(crate) use platform::*;
pub(crate) use tab::*;
pub(crate) use theme::*;
pub(crate) use ui::*;
pub(crate) use util::*;

use crate::prelude::*;

fn main() -> eframe::Result<()> {
    // 系统配置要在建 Tab（构造时就会列目录）之前读出并设到全局开关上，
    // 否则启动时恢复的分栏会按默认值过滤隐藏 / 系统目录；字体与字号也要
    // 在首帧安装字体前确定，所以四项都在 load_system_config 里一次读完。
    let system = load_system_config();
    let font_candidates = font_candidates_for(&system.font);
    let font_size = f32::from(system.font_size);
    set_show_hidden_system(system.show_hidden_system);
    // 界面语言同样要在建 UI 之前设好。
    set_language(system.language);
    // 上次退出时记下的窗口几何：有就按原位置/大小开窗，没有就用默认尺寸。
    let saved_window = load_window_geometry();
    let inner_size = saved_window
        .map(|state| [state.inner_size.x, state.inner_size.y])
        .unwrap_or([1280.0, 800.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(inner_size)
        .with_min_inner_size([900.0, 600.0])
        .with_app_id("Rufdir");
    // 窗口标题栏 / 任务栏图标；exe 文件图标另由 Windows 资源（build.rs）提供。
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    if let Some(state) = saved_window {
        viewport = viewport.with_position([state.pos.x, state.pos.y]);
        if state.maximized {
            viewport = viewport.with_maximized(true);
        }
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    // 标题栏统一显示「软件名 + 版本号」，字体名与字号不再挤占标题栏。
    let title = format!("Rufdir {}", env!("CARGO_PKG_VERSION"));
    // 配色只解析一次：命令行 > 配置里上次用的 > 默认铁锈色。
    let theme = resolve_theme();
    eframe::run_native(
        &title,
        options,
        Box::new(move |context| {
            install_chinese_font(&context.egui_ctx, &font_candidates);
            install_font_size(&context.egui_ctx, font_size);
            // 先按初始配色设置一次，避免首帧闪一下浅色再切深色。
            context.egui_ctx.set_visuals(theme.visuals());
            Ok(Box::new(FileExplorerApp::new(saved_window, theme, system)))
        }),
    )
}

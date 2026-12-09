#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Rufdir -- Windows dual-pane file manager.
//!
//! Code is split into modules by feature; `main.rs` only declares modules, re-exports internal items and starts the program:
//!
//! - `platform`: Windows API / Shell / file operations / context menus / icons
//! - `app`: `FileExplorerApp` core, sidebar, panes, dialogs, shortcuts
//! - `tab` / `pane` / `model`: tabs, panes and data models
//! - `fonts` / `theme` / `i18n` / `filter`: fonts, themes, language and quick filter
//! - `config` / `fileops` / `icons` / `ui` / `util` / `svg_icon`: config,
//!   file operations and common utilities

mod prelude;

mod logging;

mod i18n;
mod filter;
mod fonts;
mod theme;
mod model;
mod tab;
mod tab_history;
mod tab_row_cache;
mod pane;
mod config;
mod fileops;
mod ui;
mod icons;
pub(crate) mod svg_icon;
mod util;
mod compound_file;
mod preview;
mod preview_document;
mod document_model;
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
pub(crate) use preview::*;
pub(crate) use preview_document::*;
pub(crate) use document_model::*;
pub(crate) use platform::*;
pub(crate) use tab::*;
pub(crate) use tab_history::*;
pub(crate) use theme::*;
pub(crate) use ui::*;
pub(crate) use util::*;

use crate::prelude::*;

fn main() -> eframe::Result<()> {
    // Logging must be alive before any repair, COM or config step can fail.
    crate::logging::init();
    crate::logging::install_panic_hook();
    // Media Foundation video playback needs a COM apartment on the UI thread.
    crate::platform::windows_video::init_com();
    // Seed config.ini from the shipped config.default.ini (or migrate an older APPDATA config).
    // Must run before every loader below: a healthy user config is left untouched, so upgrading
    // the executable never resets their settings.
    ensure_config_file();
    // System settings must be read and applied to the global switch before creating tabs (construction lists directories),
    // otherwise restored panes would filter hidden / system entries with defaults; font and size must also
    // be determined before fonts are installed on the first frame, so all four are read at once in load_system_config.
    // Discover language resource files first: load_system_config resolves Language codes
    // against the discovered list, and tr() must have a loaded table before any UI text is built.
    init_languages();
    // Discover theme resource files before resolve_theme() maps the config code to a theme.
    init_themes();
    let system = load_system_config();
    let font_candidates = font_candidates_for(&system.font);
    let font_size = f32::from(system.font_size);
    set_show_hidden_system(system.show_hidden_system);
    // UI language must likewise be set before building the UI.
    set_language_code(&system.language.config_value());
    // Window geometry saved at last exit: open at the old position/size if available, otherwise
    // align the default window to the screen's top-left corner at 1150x800 inner size.
    let saved_window = load_window_geometry();
    let inner_size = saved_window
        .map(|state| [state.inner_size.x, state.inner_size.y])
        .unwrap_or([1150.0, 800.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_min_inner_size([900.0, 600.0])
        .with_app_id("Rufdir");
    // Window title bar / taskbar icon; the exe file icon is provided separately by a Windows resource (build.rs).
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    if let Some(state) = saved_window {
        if state.maximized {
            // Create the window already maximized. Critically, do NOT pass inner_size or
            // position here: egui-winit re-applies them right after winit creates the window,
            // and any size change clears the maximized flag, which shows up as a visible
            // shrink-then-expand flash at startup. With nothing re-applied, winit's own
            // set_maximized(true) at creation stays in effect.
            viewport = viewport.with_maximized(true);
        } else {
            viewport = viewport
                .with_inner_size(inner_size)
                .with_position([state.pos.x, state.pos.y]);
        }
    } else {
        viewport = viewport
            .with_inner_size(inner_size)
            .with_position([0.0, 0.0]);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    // The title bar always shows "app name + version"; font name and size no longer crowd it.
    let title = format!("Rufdir {}", env!("RUFDIR_VERSION"));
    // Theme is resolved once: command line > last used from config > default Rust.
    let theme = resolve_theme();
    crate::debug_log!(
        "startup: language={} theme={} font={} font_size={} hidden_system={} maximized={}",
        system.language.config_value(),
        theme.config_value(),
        system.font,
        system.font_size,
        system.show_hidden_system,
        saved_window.map_or(false, |state| state.maximized)
    );
    eframe::run_native(
        &title,
        options,
        Box::new(move |context| {
            install_chinese_font(&context.egui_ctx, &font_candidates);
            install_font_size(&context.egui_ctx, font_size);
            // Apply the initial theme once to avoid a light flash before switching to dark on the first frame.
            context.egui_ctx.set_visuals(theme.visuals());
            Ok(Box::new(FileExplorerApp::new(saved_window, theme, system)))
        }),
    )
}

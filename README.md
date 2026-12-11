# Rufdir

A multi-pane file manager for Windows, built with Rust and [eframe/egui](https://github.com/emilk/egui). It emphasizes multi-tab browsing, drag-and-drop transfers between panes, and fully persisted UI state.

The name **Rufdir** is a blend of "Rufous" and "Directory".

**Website:** https://wgduan.github.io/rufdir/

中文版：[README.zh-CN.md](README.zh-CN.md)　｜　Help: [English](HELP.md) / [中文](HELP.zh-CN.md).

> Rufdir is currently Windows-only: it calls Win32 APIs for drive enumeration, hidden/system attributes, clipboard file operations, and the Recycle Bin.

## Features

- **Multi-pane layout** — horizontal or vertical split; add/remove panes from the toolbar. Each pane has its own independent tabs.
- **Tabs** — middle-click a tab to close it, double-click the empty tab-bar area to create a new one, right-click a tab to add its folder to favorites. Drag a tab horizontally to reorder it, or drop it into another pane's tab bar (or anywhere in that pane) to move it there. Tab width is clamped so labels stay readable; preview tabs are transient and cannot be dragged.
- **File list** — selection and hover fills cover only the Name / Size / Modified columns; the rest of each row stays blank. Right-click blank space (including the area past the columns) for the current folder's background menu — New, Paste, View, Refresh, Properties. Its **New** submenu contains the system entries directly (folder, shortcut, registered file templates); a folder item's own menu does not.
- **Quick Look preview** — select a file and press `Space` or click the toolbar's preview button to open a preview tab in the other pane while the file list keeps the focus; the button stays pressed until the preview closes. Press `Space` again (even when no file is selected), click the pressed toolbar button, or press `Esc` to close the preview; middle-clicking the preview tab also closes it. Preview tabs are transient and are not saved in the config.
- **Collapsible sidebar** — drive list and favorites; collapse it into a narrow icon rail and open each as a popup menu. The collapsed state is remembered. Drag the divider on its right edge to resize the expanded sidebar; the file panes split the remaining width equally by pane count, and the width is saved. Drag a favorite up or down in the expanded sidebar to reorder it; the new order is saved. Right-click a favorite and choose **Rename** to edit its label in place; `Enter` writes it to `config.ini` immediately; `Esc` or clicking another item (focus loss) cancels.
- **Drag and drop** — drag files/folders onto another pane, onto a folder row, or onto a breadcrumb segment to drop into that subdirectory. A confirmation dialog offers **Copy / Move / Cancel** (Copy is the default, so Enter copies); when the destination already contains a name, it lists the conflicts and offers **Overwrite / Rename** instead, with Rename as the default. Press **Esc** mid-drag to cancel.
- **Rename** — right-click a single file/folder and choose **Rename**, or press `F2`. An inline edit box appears on the selected item with the name preselected (extension kept); press `Enter` to apply; click **×**, press `Esc`, or click elsewhere (focus loss) to cancel. Open tabs, favorites and the current view follow the new name automatically.
- **Two-way drag and drop with Explorer** — drag files in from Explorer or the desktop and choose Copy / Move (or Overwrite / Rename when names collide); drag files out of a file list to Explorer, the desktop, or another app; the source entries are always kept (drag-out only offers Copy). Files copied or cut in Explorer can also be pasted here, with cut/paste correctly treated as a move. Pasting onto an existing name opens the same conflict dialog with Rename / Overwrite / Cancel.
- **Background transfers** — paste and drop copies/moves run on a background worker, so even large files never freeze the window. The bottom status bar shows the active transfer and its final result; affected panes refresh automatically when it completes.
- **Automatic list refresh** — visible folders are watched in the background, so changes made by Explorer or other applications (add, delete, rename, size or timestamp updates) appear without pressing F5. Still-selected items stay selected by path; refreshes pause while an inline rename or address-bar edit is active.
- **Network paths** — type a UNC address such as `\\localhost` or `//server/share` in the address bar and press `Enter`. A server root shows its shared folders; entering a share behaves like a normal directory, and Up returns from a share to the server.
- **Themes** — Dark, Light, Rust, and Ocean out of the box. Color schemes are loaded from `themes/*.json` next to the executable and discovered at startup, so adding a new theme only requires dropping in another JSON file — no rebuild. The selected theme is saved and restored on startup.
- **System configuration** — the gear button in the toolbar opens a dialog to control whether hidden/system files and directories are shown, pick the UI language (currently English / 中文), choose a font from a drop-down listing every font in the Windows Fonts folder by its full name, and set the UI text size (8–32 px, default 12). Changes take effect immediately with **Apply** (session only), **Save** (persist), and **Cancel** (revert). The window is ordered Language → Appearance (font / size) → File list (hidden / system files), and the System Settings and About title bars follow the configured UI font size. The language list is data-driven; the font catalog is read from the system at startup.
- **Quick filter** — start typing letters or digits in the active pane to open a filter box in that pane's status bar. The list instantly shows only items containing the typed text; Chinese names are also matched by their pinyin initials (e.g. `wd` matches 文档, `zml` matches 主目录). Name sorting likewise orders Chinese entries by pinyin, with folders first. While the filter box is focused, `↑` / `↓`, `PageUp` / `PageDown`, `Home` / `End` and `Enter` still navigate the file list; switching to another directory clears and closes the filter automatically. A close button (×) or **Esc** closes the filter and restores the full list.
- **About dialog** — the info button to the right of the gear shows version, build date, tech stack and license; fully localized.
- **Persistence** — favorites, pane layout and tabs, sidebar state, theme, window position/size, and system settings are written to `config.ini` next to the executable. The release ships only a `config.default.ini` template, so upgrading never overwrites your settings; a damaged config is backed up as `config.corrupt.*.ini` and rebuilt from the template, keeping recognizable custom values.
- **Fonts** — no font is bundled. Every `.ttf` / `.ttc` / `.otf` / `.otc` file in `%SystemRoot%\Fonts` is listed in the drop-down by its **full font name** read from the file's `name` table (`Microsoft YaHei`, `Segoe UI`, `Arial Bold`, …), not by short file names such as `msyh`; entries are sorted alphabetically and the config keeps the file-name ID for stability. The default is Microsoft YaHei on Chinese Windows and Segoe UI otherwise. Missing or unparsable fonts fall back to the default and other installed fonts, and several usable fonts form a glyph fallback chain so Chinese text still renders on English systems. A build-time patch to `epaint` smooths subpixel glyph positioning, and font/size can also be overridden with `--font` / `--font-size` or `RUFDIR_FONT` / `RUFDIR_FONT_SIZE`.
- **Status bar** — the bottom status bar shows only warnings and errors (in orange), so ordinary operation results stay silent. Per-pane statistics are unaffected.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste selected files (clipboard interoperates with Explorer; name collisions ask Rename / Overwrite) |
| `Ctrl+A` | Select all items in the active pane (only visible items while filtering) |
| `Delete` | Move selection to the Recycle Bin |
| `Shift+Delete` | Permanently delete selection (with confirmation) |
| `Enter` | Open the selected folder/file, same as double-clicking it |
| `F2` | Rename the selected file/folder |
| `Up` / `Down` | Move the selection one visible row in the active pane; hold to keep moving |
| `Shift+Up` / `Shift+Down` | Extend or shrink the range selection from the current anchor |
| `PageUp` / `PageDown` | Move the selection up/down by one visible page of rows |
| `Shift+PageUp` / `Shift+PageDown` | Extend or shrink the range selection by one visible page |
| `Home` / `End` | Move the selection to the first / last visible row |
| `Shift+Home` / `Shift+End` | Extend or shrink the range selection to the first / last row |
| `Backspace` | Go to the parent directory of the active pane (while the address bar is editing text, it only deletes that character) |
| `Tab` | Switch to the next pane, wrapping from the last one back to the first |
| `Space` | Toggle a Quick Look preview of the selected file in the other pane |
| `Left` / `Right` | Seek back/forward 5 seconds in a video or audio preview; hold to keep seeking |
| Letters / digits | Open the quick filter in the active pane; the key becomes the first filter character |
| `Esc` | Close the quick filter; otherwise close a preview, cancel a drag, clear cut markers, or close/confirm dialogs |

File shortcuts are ignored while the address bar is being edited or a dialog is open. While typing in the quick-filter box, `Up` / `Down`, `PageUp` / `PageDown`, `Home` / `End` and `Enter` still act on the file list. Row hover highlighting is hidden after keyboard navigation until the mouse moves again.

## Building

You need a stable Rust toolchain. The Windows SDK `rc.exe` is **not** required to build — the compiled icon resource (`resources/rufdir.res`) is checked in and linked by `build.rs`.

```bash
cargo build --release
```

The executable is written to `target/release/rufdir.exe`. On first run it creates a `config.ini` beside itself; edit that file or use the gear dialog to change settings.

`python tools/package.py` also stages a self-contained debug build at `publish/rufdir-debug/rufdir.exe` with the same resources. Run that copy when you want `rufdir.log` to record every navigation, preview and transfer in detail; the downloadable zip remains release-only and logs errors only. Close the debug copy before repackaging so its folder can be refreshed.

The `[patch.crates-io]` entry in `Cargo.toml` points to `vendor/epaint`, a local copy of epaint carrying Rufdir's glyph-positioning patch. Keep that directory when cloning or building.

## Source layout

`src/main.rs` only declares the modules, re-exports the crate's internals and starts the app; the code itself is split by responsibility:

| Path | Responsibility |
| --- | --- |
| `src/platform/` | Win32 bindings — `windows_api` (drives, key state, pinyin initials), `windows_shell` (open with the default app), `windows_fileops` (Recycle Bin, `CF_HDROP` clipboard), `windows_menu` (Explorer context menu), `windows_icons` (shell icons). Each file keeps its non-Windows stub in a `#[cfg]`-gated sibling. |
| `src/app/` | `FileExplorerApp` — `mod.rs` (state, frame loop, toolbar/status bar), `sidebar.rs` (expanded and rail sidebar), `panes/` (see below), `dialogs.rs` (delete / drag / transfer / about / system settings), `settings.rs` (applying and rolling back configuration), `shortcuts.rs` (key polling and icon requests), `seek.rs` (media preview seeking). |
| `src/app/panes/` | `mod.rs` orchestrates one frame; `tabs.rs` (tab strip), `address.rs` (address bar, breadcrumbs and their menu), `list.rs` (sort headers, icon requests, status bar, file rows and their interactions), `layout.rs` (horizontal / vertical split layout). `draw_pane` delegates to these methods and passes per-frame results through `AddressOutcome` / `FileListOutcome`. |
| `src/tab.rs`, `src/pane.rs`, `src/model.rs` | Tab state with history and row cache, pane = tabs + active tab, shared data types (entries, rows, file/tab drag targets, breadcrumb menu). |
| `src/app/tab_drag.rs` | Tab reordering and cross-pane moves, with active-index fix-up. |
| `src/fonts.rs`, `src/theme.rs`, `src/i18n.rs`, `src/filter.rs` | System font catalog and size, color schemes loaded from `themes/*.json`, language selection from `lang/*.json` with `tr()` / `tf!`, quick-filter matching (substring + pinyin initials). |
| `src/config.rs`, `src/fileops.rs`, `src/icons.rs`, `src/ui.rs`, `src/util.rs`, `src/svg_icon.rs` | `config.ini` read/write, copy/move helpers, icon textures, shared widgets, formatters and small helpers, and the minimal SVG rasterizer. |
| `src/prelude.rs` | The common `use` list every module starts with. |

Modules exchange items through `pub(crate)` and crate-root re-exports, so call sites keep using bare names such as `tr(...)` or `FileEntry`.

## Configuration

`config.ini` lives next to `rufdir.exe` and is rewritten automatically on exit. An empty pane path shows the drive list.

```ini
[Favorites]        # path=display name, one per line
[Panes]            # Layout, ActivePane, Pane0=active index|path|path...
[Sidebar]          # Collapsed=0/1, Width=<expanded sidebar width in px>
[System]           # ShowHiddenSystem=0/1, Language=en|zh (UI language)
[Theme]            # Mode=<theme code>, e.g. rust|dark|light|ocean; any themes/<code>.json is accepted
[Window]           # Position=x,y / Size=w,h / Maximized=0/1
```

The clean template is shipped as `config.default.ini` (not `config.ini`) so extracting an upgrade over an existing install never wipes your settings: on first launch Rufdir copies it to `config.ini`, and a damaged `config.ini` is backed up as `config.corrupt.*.ini` then rebuilt from the template with recognizable custom values restored. The template has no machine-specific paths: `[Favorites]` and `[Window]` are empty, pane paths are blank, the sidebar is expanded (showing drives and favorites), and the theme is Rust. On first launch Rufdir fills in system folders (home plus Desktop, Documents, Downloads, Pictures, Music and Videos; the six user folders follow Windows known-folder paths, including redirected/OneDrive locations), opens the drive list in every pane, opens the default 1150x800 window at the screen's top-left corner, then saves the result back to `config.ini`. The default theme is Rust, with a subdued rust highlight so light text stays readable; Light and Dark are available from the theme menu. Theme colors come from `themes/rust.json`, `themes/light.json`, `themes/dark.json` and `themes/ocean.json`; copy one of them to a new file and edit its colors to add a scheme, which then appears automatically in the menu (set `Mode` to the file name without `.json`). The theme name shown in the menu comes from `_theme_name` in the file, translated through the language resources when available. The interface supports English and Chinese from `lang/en.json` / `lang/zh.json`; `[System] Language` defaults to `en`, and adding another language only needs a new `lang/<code>.json`. Open the System Settings window from the gear button in the toolbar to switch languages: Apply changes it live without writing the file, Save changes it and writes `config.ini`, Cancel restores the saved value.

Diagnostics: `rufdir.log` is written next to `rufdir.exe` (or `%APPDATA%\Rufdir` when the install folder is read-only) and rotates to `rufdir.1.log` after 2 MiB. Release builds record errors only; locally compiled debug builds keep a detailed operation trail.

## License

MIT — see [LICENSE](LICENSE).

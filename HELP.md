# Rufdir Help

中文版：[HELP.zh-CN.md](HELP.zh-CN.md)　｜　Applies to: **Rufdir 0.1.0 · Windows (x64)**

---

## 1. Introduction

Rufdir is a dual-pane file manager for Windows, built with Rust and eframe / egui. It focuses on multi-tab browsing, drag-and-drop transfers between panes, and fully persisted UI state.

Highlights:

- Dual-pane layout (side by side or stacked), each pane with its own independent tabs; panes can be added or removed.
- Clipboard operations interoperable with Windows Explorer, native Windows context menus, and Recycle Bin deletion.
- Quick filter with Chinese pinyin-initial matching.
- English / Chinese interface and three color themes: Light, Dark and Rust (Rust by default).
- Font (every font in the Windows Fonts folder, listed by its full name) and text size can be changed in System Settings and take effect immediately.
- Favorites, sidebar, tabs, theme, window geometry and system settings are all saved automatically.
- Portable: just unzip and run; no installation required.

The title bar always shows the app name and version, for example `Rufdir 0.1.0`.

> Rufdir is Windows-only: drive enumeration, hidden/system attributes, clipboard file operations and the Recycle Bin rely on Win32 APIs.

## 2. Installation and First Launch

1. Unzip the release archive (e.g. `Rufdir-20261202.zip`) to get the `rufdir/` folder.
2. Run `rufdir.exe` directly. No installer is needed; the folder can live anywhere, including removable storage.
3. `config.ini` sits next to the executable. The shipped template is clean and contains no machine-specific paths.
4. On first launch Rufdir populates favorites automatically: Home, Desktop, Documents, Downloads, Pictures, Music and Videos (Desktop follows Home). The Desktop path comes from the Windows known-folder API, so redirected and OneDrive desktops are handled correctly.
5. Both panes start on the drive list, the sidebar is expanded, and Windows places the window at its default size.
6. On exit, favorites, panes and tabs, sidebar state, theme, window geometry and system settings are written back to `config.ini`.

The release contains `rufdir.exe`, `config.ini` and 13 SVG icons in `resources/icons/` — 15 files in total. Keep the `resources/` folder next to the executable. UI fonts come from the Windows Fonts folder and are not shipped with the app.

## 3. Interface Overview

| Area | Description |
| --- | --- |
| Title bar | Shows `Rufdir 0.1.0` |
| Toolbar (left → right) | Toggle sidebar, add pane, remove current pane (at least one remains), arrange side by side, arrange top and bottom, theme menu; at the far right are System Settings (gear) and About |
| Sidebar | Drive list (with a refresh button) and favorites; can collapse into a narrow icon rail with popup menus |
| Pane | Tab bar, address bar / breadcrumbs, column headers (Name / Size / Modified), file list, and a per-pane status strip with statistics and the quick-filter box |
| Bottom status bar | **Warnings and errors only** (orange text). Routine results such as "copied" or "N items selected" are silent |
| Per-pane strip | Item count and total size; shows the filter box and "matches / total" while filtering |

Hovering the Favorites heading reveals the full path of the active `config.ini`.

## 4. Operations Guide

### 4.1 Browsing

- **Double-click a folder** to enter it; **double-click a file** to open it with the default Windows application.
- **Address bar / breadcrumbs**: click a segment to navigate. Long paths are collapsed; click `…` to expand the hidden levels.
- **Right-click a breadcrumb** to switch to an editable path field: type a full path and press `Enter` to navigate, or `Esc` to cancel.
- Click a drive or favorite in the sidebar to jump there; when collapsed, pick one from the rail's popup menu.
- Use the sidebar's refresh button to re-enumerate drives.

### 4.2 Selecting Files

| Action | Result |
| --- | --- |
| Single click | Select one item |
| `Ctrl` + click | Toggle one item's selection |
| `Shift` + click | Range-select from the last anchor to the clicked item |
| `Ctrl+A` | Select all in the active pane (only visible items while filtering) |

File shortcuts always apply to the active pane.

### 4.3 Tabs and Panes

- Double-click the empty tab-bar area to open a new tab; middle-click a tab to close it; right-click a tab to add its folder to favorites.
- Use "Add pane" / "Remove current pane" and "Arrange side by side" / "Arrange top and bottom" on the toolbar. Each pane keeps its own tabs and paths.

### 4.4 Sorting

Click the Name / Size / Modified header to sort by that column; click again to reverse the order. The active column shows a direction marker.

### 4.5 Copy, Cut, Paste and Delete

- `Ctrl+C` copy, `Ctrl+X` cut, `Ctrl+V` paste. The clipboard interoperates with Windows Explorer: files copied or cut there can be pasted here, and a cut/paste is treated as a move.
- `Delete` moves the selection to the Recycle Bin; `Shift+Delete` deletes permanently after a confirmation dialog (`Y` to confirm, `N` or `Esc` to cancel).
- Name collisions during paste or drag-and-drop are resolved automatically with a "… - copy" suffix.
- The drive list cannot be pasted into, and drives cannot be deleted; both actions produce a warning in the bottom status bar.

### 4.6 Drag and Drop

- Drag files onto another pane, onto a folder row, or onto a breadcrumb segment to choose the destination; the target pane is highlighted while dragging.
- On release, choose **Copy / Move / Cancel**. Copy is the default: `Enter` copies immediately, `Esc` cancels.
- Press `Esc` mid-drag to abort at any time; no floating label is left behind.
- If any item fails to transfer, a warning appears in the bottom status bar.

### 4.7 Context Menus

- Right-click a file or empty space for the native Windows Shell menu (it applies to the whole selection).
- Right-click a tab to add the current folder to favorites.
- Right-click a favorite to remove it.
- Right-click a breadcrumb to switch to path editing.

### 4.8 Favorites

Seven system folders are created on first launch. Add more from a tab's context menu and remove any entry from its own context menu. Warnings are shown when a favorite no longer exists, when a root directory cannot be added, or when a folder is already in favorites.

### 4.9 Quick Filter

1. Press any letter or digit while a pane is active: a filter box appears at the bottom of that pane and the key becomes the first filter character (`Ctrl` / `Alt` combinations do not trigger it).
2. The list instantly shows only items whose names contain the typed text, case-insensitively.
3. Chinese names also match **pinyin initials**: `wd` matches 文档, `zml` matches 主目录, `tp` matches 图片. Latin letters and digits match as plain substrings.
4. A "matches / total" counter sits next to the box. Click `×` or press `Esc` to close the filter and restore the full list.
5. Filtering affects only the active pane. While filtering, `Ctrl+A`, copy, cut, delete and open act on visible items only, preventing accidental operations.
6. While the box has focus, file shortcuts yield to text editing. The same applies while editing the address bar or while a dialog is open.

## 5. Personalization

### 5.1 Theme

Click the theme button and choose Light, Dark or Rust; the active one is marked "(current)". Rust is the factory default, and the choice is saved immediately. You can also start with `--theme=light|dark|rust` or the `RUFDIR_THEME` environment variable.

### 5.2 Language

Gear → System Settings → from top to bottom the dialog shows Language, Appearance (font and size), then File list (show hidden / system files); choose `English` or `中文` from the Language drop-down. The three buttons work as follows:

| Button | Effect |
| --- | --- |
| Apply | Takes effect immediately but does not write `config.ini` (session only) |
| Save | Takes effect immediately and writes `config.ini` |
| Cancel | Discards the draft and reverts to the last saved values (`Esc` does the same) |

Switching language refreshes tab titles, column headers, favorite default names, drive type labels and all other cached text — no restart needed. The System Settings and About title bars always use the default **12 px** text size and do not scale with the UI font size; the content inside still follows it.

### 5.3 Font and Size

Gear → System Settings → the **Appearance** section:

- **Font** drop-down: on startup Rufdir scans `%SystemRoot%\Fonts` and lists **every** `.ttf` / `.ttc` / `.otf` / `.otc` file it finds. Entries show the **full font name** read from each file's `name` table (`Microsoft YaHei`, `Segoe UI`, `Arial Bold`, …) instead of short file names such as `msyh` or `segoeui`; names are not localized, are sorted alphabetically, and the long list scrolls. Fonts with a weight or slant append the style (`Arial Bold`); the few fonts without a readable name fall back to their file name. Bitmap fonts (`.fon`) and other formats egui cannot parse are skipped. The default is **Microsoft YaHei on Chinese Windows and Segoe UI otherwise**, placed first in the list. Font files are not shipped with the release.
- **Font size** slider: integer 8–32 px, default **12 px**. All UI text scales proportionally (small text 0.72×, headings 1.44×). **Moving the slider never resizes the settings window**; it only adapts to the applied size after Apply / Save. The button row stays pinned at the bottom and the content area scrolls if it ever overflows.

Both take effect immediately on Apply / Save — no restart needed. Cancel / `Esc` reverts to the last saved values, including changes that were only applied temporarily. Startup flags `--font=simhei` / `RUFDIR_FONT` and `--font-size=20` / `RUFDIR_FONT_SIZE` override the config file (highest priority, and are treated as this session's settings for saving). In `config.ini`, `Font` is the font file name without its extension (the drop-down shows the full name), but a full font name such as `Font=Microsoft YaHei` is accepted too; see chapter 6.

> If a font file is missing or unparsable, Rufdir falls back to the default font and then to other common system fonts, and never crashes. Several usable fonts also form a glyph fallback chain — for example, when Segoe UI is used on an English system with the Chinese interface, Chinese characters are supplied by a Chinese font installed on that system. A legacy `Font=noto-sans-sc-w325` is migrated to the system default automatically.

### 5.4 Hidden / System Files

Tick "Show hidden / system files" in the File list section at the bottom of the same dialog to include directories with Hidden or System attributes; it is off by default. Apply / Save / Cancel behave exactly as for the language setting.

## 6. The `config.ini` File

It lives next to `rufdir.exe`. Lines starting with `#` or `;` are comments. Manual edits take effect on the next launch, and the program rewrites the file on exit.

| Section | Key | Factory value | Meaning |
| --- | --- | --- | --- |
| `[Favorites]` | `path=display name` | empty | One favorite per line; system folders are filled in on first launch |
| `[Panes]` | `Layout` / `ActivePane` / `Pane0` / `Pane1` | `horizontal` / `0` / `0\|` / `0\|` | Layout, active pane and saved tabs; an empty path means the drive list |
| `[Sidebar]` | `Collapsed` | `0` | Whether the sidebar is collapsed into a rail (expanded by default) |
| `[System]` | `ShowHiddenSystem` | `0` | Show hidden / system directories |
| `[System]` | `Language` | `en` | UI language: `en` English / `zh` Chinese |
| `[System]` | `Font` | empty | Font file name without its extension (the drop-down shows its full name, e.g. `Microsoft YaHei`); a full font name is accepted too; empty = Microsoft YaHei on Chinese Windows, Segoe UI otherwise |
| `[System]` | `FontSize` | `12` | UI text size in px (integer 8–32) |
| `[Theme]` | `Mode` | `rust` | Theme: `light` / `dark` / `rust` |
| `[Window]` | position and size | empty | Empty on first launch (Windows places the window); later stores position, size and maximized state |

When distributing the app, use the clean template from the release archive — a config written on exit contains local paths and window geometry.

## 7. Keyboard Shortcuts

| Key | Action |
| --- | --- |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste (interoperable with Explorer) |
| `Ctrl+A` | Select all in the active pane (visible items only while filtering) |
| `Delete` | Move selection to the Recycle Bin |
| `Shift+Delete` | Permanently delete (with confirmation) |
| `Y` / `N` | Confirm / cancel in the permanent-delete dialog |
| Letters / digits | Open the quick filter in the active pane; the key becomes the first filter character |
| `Esc` | Close the quick filter first; otherwise cancel a drag, clear cut markers, or close/cancel dialogs |
| `Enter` | Navigate from the address bar; equals "Copy" in the drag-and-drop dialog |
| Double-click / middle-click / right-click | Enter or open / close a tab / context menu |

File shortcuts are suspended while editing the address bar or filter box, and while a dialog is open.

## 8. About Dialog

The rightmost toolbar button shows: version `0.1.0`, build date `2026-12-02`, platform `Windows (x64)`, built with `Rust · eframe / egui 0.29.1`, the current UI font and text size (default `Microsoft YaHei · 12 px` on Chinese Windows, `Segoe UI · 12 px` otherwise, shown by full name and following System Settings), license `MIT`, and `© 2026 David Duan`. Close it with `Esc`, the Close button, or the title-bar `×`; its title bar text stays at the default 12 px.

## 9. Tips and Troubleshooting

- **No message after a successful copy?** By design, the bottom status bar shows only warnings and errors. Confirm routine results through the list or the per-pane statistics.
- **Is deleting while filtering safe?** Yes. Hidden items are excluded from select-all, copy, cut, delete and open.
- **Desktop missing from favorites?** The Desktop path comes from the Windows known-folder API, including redirected and OneDrive desktops. If the folder truly no longer exists, clicking it shows a warning.
- **Settings got messed up?** Close the program, replace `config.ini` with the clean template from the release archive, or delete it and let Rufdir regenerate it.
- **Can I switch languages without restarting?** Yes — Apply or Save refreshes the whole interface immediately.
- **Why can't I find `msyh` in the drop-down?** The list shows each font's full name from its `name` table (for example `Microsoft YaHei`) rather than the short file name; it is sorted alphabetically and scrolls. `config.ini` still stores the stable file-name ID, so old configs keep working; a full font name is also accepted in the config file or with `--font`.
- **Picked a font but nothing changed?** That font file may be missing or unparsable, so Rufdir falls back to the default font and then to other system fonts without crashing; try another font and Apply / Save. For font collections (`.ttc`) only the first face is used. After applying a large size (e.g. 32px) the settings window grows to fit; merely moving the slider never resizes it.
- **Any macOS / Linux build?** Not yet; core file operations depend on Win32 APIs.

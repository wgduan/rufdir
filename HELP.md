# Rufdir Help

中文版：[HELP.zh-CN.md](HELP.zh-CN.md)　｜　Applies to: **Rufdir 0.1.0 · Windows (x64)**

---

## 1. Introduction

Rufdir is a multi-pane file manager for Windows with multi-tab browsing, drag-and-drop transfers between panes, and automatically saved UI state.

The name **Rufdir** is a blend of "Rufous" and "Directory".

Highlights:

- Multi-pane layout (side by side or stacked), each pane with its own independent tabs; panes can be added or removed.
- Clipboard operations interoperable with Windows Explorer, native Windows context menus, and Recycle Bin deletion.
- Quick filter with Chinese pinyin-initial matching.
- English / Chinese interface and four color themes: Light, Dark, Rust and Ocean (Rust by default).
- Font and text size can be changed in System Settings and take effect immediately.
- Favorites, sidebar, tabs, theme, window geometry and system settings are all saved automatically.
- Portable: just unzip and run; no installation required.

> Rufdir is Windows-only.

## 2. Installation and First Launch

1. Unzip the release archive to get the `rufdir/` folder.
2. Run `rufdir.exe` directly. No installer is needed; the folder can live anywhere, including removable storage.
3. The `config.ini` settings file sits next to the executable.
4. On first launch Rufdir populates favorites automatically: Home, Desktop, Documents, Downloads, Pictures, Music and Videos. The six user folders follow the Windows known-folder paths, including redirected / OneDrive locations.
5. All panes start on the drive list, the sidebar is expanded, and the default window opens at the top-left corner of the screen at 1150x800.
6. UI state and settings are saved automatically on exit.

## 3. Interface Overview

| Area | Description |
| --- | --- |
| Title bar | Shows `Rufdir 0.1.0` |
| Toolbar (left → right) | Toggle sidebar, add pane, remove current pane (at least one remains), arrange side by side, arrange top and bottom, toggle preview, theme menu; at the far right are System Settings (gear) and About |
| Sidebar | Drive list (with a refresh button) and favorites; can collapse into a narrow icon rail with popup menus. Drag its right divider to resize; the file panes split the remaining width equally by pane count |
| Pane | Tab bar, address bar / breadcrumbs, column headers (Name / Size / Modified), file list, and a per-pane status strip with statistics and the quick-filter box |
| Bottom status bar | **Warnings and errors only** (orange text). Routine results such as "copied" or "N items selected" are silent |
| Per-pane strip | Item count and total size; shows the filter box and "matches / total" while filtering |

## 4. Operations Guide

### 4.1 Browsing

- **Double-click a folder** to enter it; **double-click a file** to open it with the default Windows application. Pressing `Enter` on the selected item does the same.
- **Address bar / breadcrumbs**: click a segment to navigate. Long paths are collapsed; click `…` to expand the hidden levels.
- **Right-click a breadcrumb, or left-click the empty space of the address bar** to switch to an editable path field: type a folder path and press `Enter` to navigate, or `Esc` to cancel. Typing a **file path** jumps to the file's parent folder and selects/scrolls to that file. A UNC address such as `\\localhost` or `//server/share` is accepted too: `\\server` lists that host's shared folders, and Up from a share returns to the server.
- **Back / Forward / Up** (`←` / `→` / `↑` in the address bar, or `Backspace` for Up) restore the selection that was active in that folder before you left it. Items that were renamed or deleted are skipped.
- Click a drive or favorite in the sidebar to jump there; when collapsed, pick one from the rail's popup menu.
- Use the sidebar's refresh button to re-enumerate drives.
- Visible folders are watched in the background: files added, removed or renamed by Explorer or another program appear automatically, along with size / timestamp changes. The selection stays on the same item when it still exists; refreshes are deferred while an inline rename or address-bar edit is active.

### 4.2 Selecting Files

| Action | Result |
| --- | --- |
| Single click | Select one item |
| `Ctrl` + click | Toggle one item's selection |
| `Shift` + click | Range-select from the last anchor to the clicked item |
| `Ctrl+A` | Select all in the active pane (only visible items while filtering) |

File shortcuts always apply to the active pane.

### 4.3 Tabs and Panes

- Double-click the empty tab-bar area to open a new tab; middle-click a tab to close it; right-click a tab to add its folder to favorites. Drag a tab left/right to reorder it; an insertion line previews the drop slot. Dropping a tab on another pane's tab bar (or anywhere in that pane) moves it across panes and makes it active there. Preview tabs are transient and cannot be dragged.
- Use "Add pane" / "Remove current pane" and "Arrange side by side" / "Arrange top and bottom" on the toolbar. Each pane keeps its own tabs and paths.

### 4.4 Sorting

Click the Name / Size / Modified header to sort by that column; Name starts ascending, while Size and Modified start descending (largest / newest first). Click again to reverse the order. The active column shows a direction marker. Chinese names are ordered by pinyin (same as Windows Explorer), and folders are always listed before files.

### 4.5 Copy, Cut, Paste and Delete

- `Ctrl+C` copy, `Ctrl+X` cut, `Ctrl+V` paste. The clipboard interoperates with Windows Explorer: files copied or cut there can be pasted here, and a cut/paste is treated as a move.
- `Delete` moves the selection to the Recycle Bin; `Shift+Delete` deletes permanently after a confirmation dialog (`Y` to confirm, `N` or `Esc` to cancel). After deletion the next visible row becomes current; if the deleted row was last, the previous row is selected instead.
- Pasting (`Ctrl+V`) into a folder that already contains the same name opens a confirmation dialog listing the conflicts, with **Rename** (default, creates "… - copy"), **Overwrite** and **Cancel**. Pastes without collisions run immediately. Drag-and-drop copies use the same dialog; a cut paste (move) only offers **Rename** / **Cancel**, since a move cannot overwrite.
- Copying and moving run on a background worker: even large files do not freeze the window. The bottom status bar shows the active transfer (e.g. "Copying … to …") and keeps the final result visible for a few seconds; affected panes refresh when the transfer finishes.
- The drive list cannot be pasted into, and drives cannot be deleted; both actions produce a warning in the bottom status bar.

### 4.6 Drag and Drop

- Drag files onto another pane, onto a folder row, or onto a breadcrumb segment to choose the destination; the target pane is highlighted while dragging.
- On release, choose **Copy / Move / Cancel**. Copy is the default: `Enter` copies immediately, `Esc` cancels. If the destination already has an item with the same name, the dialog shows the conflicting names and offers **Rename / Overwrite / Move / Cancel**, with Rename as the default.
- Press `Esc` mid-drag to abort at any time; no floating label is left behind.
- Drag files from Windows Explorer or the desktop into a file list, a folder row, or a breadcrumb segment; the same Copy / Move dialog opens.
- Drag files out of a file list to Windows Explorer, the desktop, or another app. Drag-out only offers Copy, so the original entries stay in the file list.
- If any item fails to transfer, a warning appears in the bottom status bar.

### 4.7 Context Menus

- Right-click a file or folder for the native Windows Shell menu (it applies to the whole selection). Right-click blank space — the area below the rows or to the right of the three data columns — for the current folder's background menu (New / Paste / View / Sort by / Refresh / Properties). Its **New** submenu lists the system entries directly (Folder, Shortcut, and registered file templates); the folder item's own menu does not include **New**. Selection and hover fills cover only the Name / Size / Modified columns. With a single file or folder selected, use **Rename** at the bottom of the menu, or press `F2`, to edit the name in place on the selected item. Type the new name and press `Enter` to apply; click **×**, press `Esc`, or click any other item (focus loss) to cancel. The name cannot be empty, cannot contain invalid Windows characters, and must not clash with an existing item in the same folder. Open tabs, favorites and the current view follow the new name automatically.
- Right-click a tab to add the current folder to favorites.
- Right-click a favorite to remove it.
- Right-click a breadcrumb or left-click the address bar's empty space to switch to path editing.

### 4.8 Favorites

Seven system folders are created on first launch; the six user folders follow Windows known-folder paths, including redirected / OneDrive locations. Add more from a tab's context menu and remove any entry from its own context menu. In the expanded sidebar, right-click a favorite and choose **Rename** to edit its display label in place; `Enter` saves the new label to `config.ini` immediately; `Esc` or clicking another item (focus loss) cancels. Drag a favorite up or down to change its order; the new order is saved automatically. Warnings are shown when a favorite no longer exists, when a root directory cannot be added, or when a folder is already in favorites.

### 4.9 Quick Filter

1. Press any letter or digit while a pane is active: a filter box appears at the bottom of that pane and the key becomes the first filter character (`Ctrl` / `Alt` combinations do not trigger it).
2. The list instantly shows only items whose names contain the typed text, case-insensitively.
3. Chinese names also match **pinyin initials**: `wd` matches 文档, `zml` matches 主目录, `tp` matches 图片. Latin letters and digits match as plain substrings.
4. A "matches / total" counter sits next to the box. Click `×` or press `Esc` to close the filter and restore the full list.
5. Filtering affects only the active pane. While filtering, `Ctrl+A`, copy, cut, delete and open act on visible items only, preventing accidental operations.
6. While the box has focus, `Up` / `Down`, `PageUp` / `PageDown`, `Home` / `End` and `Enter` still move the selection, page through the list, jump to the first/last row or open the selected item; other file shortcuts yield to text editing. Navigating to another folder clears and closes the filter automatically.
7. The same yielding applies while editing the address bar or while a dialog is open.

### 4.10 Quick Look Preview

1. Select a **file or folder** in a pane and press `Space` or click the toolbar's preview button. A preview tab opens in the other pane while the file list keeps the focus; the button stays pressed until the preview closes.
2. Supports common text / source files, videos, audio, PDF and Office documents.
3. With the preview open, `Up`/`Down` still change the selection in the file pane. Clicking another file in that pane also updates the preview. Holding those keys pauses preview loading to save resources; the preview of the final selected item appears on release. `Enter` opens that item and `Space` toggles its preview.
4. Press `Space` again (even when no file is selected), click the pressed preview button, or press `Esc` to close the preview. Middle-clicking the preview tab closes it too.
5. Only one preview tab is kept per pane; opening another file replaces it. Preview tabs are never saved to `config.ini`.

## 5. Personalization

### 5.1 Theme

Click the theme button and choose Light, Dark, Rust or Ocean; the active one is marked "(current)". Rust is the factory default, and the choice takes effect immediately. Themes are read from files next to the program, so additional color schemes can be made available simply by adding their files; the menu lists every theme found there.

### 5.2 Language

Gear → System Settings → from top to bottom the dialog shows Language, Appearance (font and size), then File list (show hidden / system files); choose `English` or `中文` from the Language drop-down. The three buttons work as follows:

| Button | Effect |
| --- | --- |
| Apply | Takes effect immediately, for this session only |
| Save | Takes effect immediately and saves the settings |
| Cancel | Discards the changes and restores the last saved values (`Esc` does the same) |

Language changes take effect immediately — no restart needed.

### 5.3 Font and Size

Gear → System Settings → the **Appearance** section:

- **Font**: choose the desired font from the Font drop-down.
- **Font size**: drag the Font size slider to adjust the interface text size.

### 5.4 Hidden / System Files

Tick "Show hidden / system files" in the File list section at the bottom of the same dialog to show hidden and system files and directories (for example `desktop.ini`); it is off by default. The three buttons work as they do for the language setting.

## 6. Keyboard Shortcuts

| Key | Action |
| --- | --- |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste (interoperable with Explorer) |
| `Ctrl+A` | Select all in the active pane (visible items only while filtering) |
| `F2` | Rename the single selected file/folder |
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
| `Delete` | Move selection to the Recycle Bin |
| `Shift+Delete` | Permanently delete (with confirmation) |
| `Y` / `N` | Confirm / cancel in the permanent-delete dialog |
| Letters / digits | Open the quick filter in the active pane; the key becomes the first filter character |
| `Esc` | Close the quick filter first; otherwise close a preview, cancel a drag, clear cut markers, or close/cancel dialogs |
| `Enter` | Open the selected folder/file (same as double-click); navigate from the address bar (a file path opens its parent folder and selects the file); equals "Copy" in the drag-and-drop dialog, or "Rename" when names collide |
| Double-click / middle-click / right-click | Enter or open / close a tab / context menu |

File shortcuts are suspended while editing the address bar and while a dialog is open. While typing in the filter box, `Up` / `Down`, `PageUp` / `PageDown`, `Home` / `End` and `Enter` still act on the file list. After keyboard navigation, row hover highlighting stays hidden until the mouse moves again.

## 7. About Dialog

Click the rightmost About button on the toolbar to see the app version, platform, and license information. Press `Esc` or click Close to exit.

## 8. Tips and Troubleshooting

- **No message after a successful copy?** By design, the bottom status bar shows only warnings and errors. Confirm routine results through the list or the per-pane statistics.
- **Is deleting while filtering safe?** Yes. Hidden items are excluded from select-all, copy, cut, delete and open.
- **A user folder missing from favorites?** Its path follows your system settings, including redirected and OneDrive locations. If the folder truly no longer exists, clicking it shows a warning.
- **Settings got messed up?** Close the program, then replace `config.ini` with the `config.default.ini` template from the release archive, or delete `config.ini` and let Rufdir regenerate it. Upgrading never overwrites your `config.ini`; if it becomes unreadable, Rufdir keeps a `config.corrupt.*.ini` backup, rebuilds from the template and restores recognizable custom values.
- **Can I switch languages without restarting?** Yes — Apply or Save refreshes the whole interface immediately.
- **Why can't I find `msyh` in the drop-down?** Fonts are listed by full name (for example `Microsoft YaHei`); look for the name instead.
- **Any macOS / Linux build?** Not yet.
- **Where are the logs?** `rufdir.log` is written next to `rufdir.exe` (falling back to `%APPDATA%\Rufdir` if that folder is read-only) and rotates to `rufdir.1.log` after 2 MiB. Released builds record errors only; the debug build records navigation, previews, transfers, settings and other operations in detail.
- **How do I get a detailed log?** Packaging stages a ready-to-run debug copy at `publish/rufdir-debug/rufdir.exe`. Run that instead of the release exe; close it before the next packaging run so the folder can be refreshed.

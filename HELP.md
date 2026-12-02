# Rufdir 帮助文档 / Rufdir Help

本文件包含两个完整语言版本：**中文**（前半部分）与 **English**（后半部分）。
This file contains two complete editions: **中文** (first half) and **English** (second half).

适用版本 / Applies to: **Rufdir 0.1.0 · Windows (x64)**

---

# 中文

## 1. 软件简介

Rufdir 是一款面向 Windows 的双栏文件管理器，使用 Rust 与 eframe / egui 开发。它强调多标签浏览、双栏之间的拖拽传输，以及界面状态的完整持久化。

主要能力：

- 双栏布局（左右 / 上下），每栏拥有独立的多标签页，可随时增删分栏。
- 与 Windows 资源管理器互通的剪贴板操作、Windows 原生右键菜单、回收站删除。
- 栏内快速过滤，支持中文拼音首字母检索。
- 英文 / 中文双语界面，浅色 / 深色 / 铁锈三套配色（默认铁锈）。
- 界面字体（Windows 系统 Fonts 目录里的全部字体，按完整名称显示）与字号可在系统配置里切换，立即生效。
- 收藏栏、侧栏、标签、主题、窗口位置与系统设置全部自动保存。
- 绿色便携：解压即用，不需要安装。

窗口标题固定显示为「软件名 + 版本号」，例如 `Rufdir 0.1.0`。

> Rufdir 仅支持 Windows：驱动器枚举、隐藏 / 系统属性、剪贴板文件操作与回收站都依赖 Win32 API。

## 2. 安装与首次启动

1. 解压发布包（如 `Rufdir-20261202.zip`），得到 `rufdir/` 目录。
2. 直接运行其中的 `rufdir.exe`，无需安装，整个目录可以放在任意位置或移动存储上。
3. `config.ini` 与 exe 位于同一目录，出厂模板是干净配置，不含任何本机路径。
4. 首次启动会自动填充收藏栏：主目录、桌面、文档、下载、图片、音乐、视频（桌面紧跟主目录）。桌面路径通过 Windows「已知文件夹」接口获取，因此桌面被重定向或托管到 OneDrive 时也能正确识别。
5. 首次启动时两栏都显示驱动器列表，侧栏默认展开；窗口由系统按默认尺寸定位。
6. 退出时，程序会把收藏、分栏与标签、侧栏状态、主题、窗口几何和系统设置写回 `config.ini`。

发布包内容：`rufdir.exe`、`config.ini` 以及 `resources/icons/` 下的 13 个 SVG 图标，共 15 个文件；运行时请保持 `resources/` 与 exe 的相对位置。界面字体直接取自 Windows 系统 Fonts 目录，不随发布包分发。

## 3. 界面一览

| 区域 | 说明 |
| --- | --- |
| 标题栏 | 显示 `Rufdir 0.1.0` |
| 工具栏（左→右） | 侧栏折叠 / 展开、增加一栏、删除当前栏（至少保留一栏）、左右排列、上下排列、界面配色菜单；最右侧是「系统配置」齿轮与「关于」按钮 |
| 侧栏 | 驱动器列表（带刷新按钮）与收藏栏；可折叠成窄图标条，折叠后以弹出菜单访问 |
| 分栏区 | 标签栏、地址栏 / 面包屑、列标题（名称 / 大小 / 修改时间）、文件列表、每栏底部的统计信息与快速过滤框 |
| 底部状态栏 | **只显示警告和错误**（橙色文字）；复制成功、全选数量、配置已保存等普通操作结果不再显示 |
| 每栏底部 | 显示项目数量、大小等统计；过滤时显示输入框与「匹配数 / 总数」 |

「收藏栏」标题悬停时会显示当前 `config.ini` 的完整路径。

## 4. 操作指南

### 4.1 打开与导航

- **双击文件夹**进入该目录；**双击文件**用 Windows 默认程序打开。
- **地址栏 / 面包屑**：点击路径段跳转；路径过长时会折叠，点击 `…` 展开被折叠的层级。
- **右键面包屑**切换为可编辑输入框，输入完整路径后按 `Enter` 跳转，`Esc` 放弃编辑。
- 点击侧栏里的盘符或收藏目录直接跳转；侧栏折叠后从窄条弹出菜单选择。
- 侧栏的「刷新驱动器」按钮可重新枚举盘符。

### 4.2 选择文件

| 操作 | 效果 |
| --- | --- |
| 单击 | 选中单项 |
| `Ctrl` + 单击 | 切换该项的选中状态 |
| `Shift` + 单击 | 从上次锚点到当前项做范围选择 |
| `Ctrl+A` | 全选当前激活栏（过滤时只选可见项） |

文件快捷键只作用于当前激活的那一栏。

### 4.3 标签与分栏

- 双击标签栏右侧空白处新建标签；中键点击标签关闭；右键标签可把当前目录「添加到收藏栏」。
- 工具栏的「增加一栏 / 删除当前栏」调整分栏数量，「左右排列 / 上下排列」切换布局。每栏的标签与路径彼此独立。

### 4.4 排序

点击「名称 / 大小 / 修改时间」列标题按该列排序，再次点击切换升 / 降序；当前排序列的标题上会显示方向标记。

### 4.5 复制、剪切、粘贴与删除

- `Ctrl+C` 复制、`Ctrl+X` 剪切、`Ctrl+V` 粘贴。剪贴板与 Windows 资源管理器互通：在资源管理器中复制 / 剪切的文件可以在这里粘贴，剪切粘贴按「移动」处理。
- `Delete` 将选中项移入回收站；`Shift+Delete` 为彻底删除，会弹出确认框（`Y` 确认，`N` 或 `Esc` 取消）。
- 粘贴或拖拽遇到同名文件时会自动改名为「… - 副本」。
- 驱动器列表不能粘贴，也不能删除盘符；这两类操作会在底部状态栏给出警告。

### 4.6 拖拽传输

- 从一栏把文件拖到另一栏、拖到某个文件夹行，或拖到面包屑的某一级路径上，即可指定目标目录；拖拽时目标栏会高亮显示。
- 松手后弹出「复制 / 移动 / 取消」确认框，默认是「复制」：`Enter` 直接复制，`Esc` 取消。
- 拖拽过程中按 `Esc` 可随时中断，不会留下悬浮提示。
- 若传输中有失败项，会在底部状态栏显示警告。

### 4.7 右键菜单

- 文件或空白处右键：调用 Windows 原生 Shell 菜单（可作用于整个选中集合）。
- 标签右键：把当前目录加入收藏栏。
- 收藏条目右键：移除该收藏。
- 面包屑右键：切换成地址输入框。

### 4.8 收藏栏

首次启动自动生成 7 个系统文件夹。可随时通过标签右键添加、条目右键移除。以下情况会在状态栏给出警告：收藏的目录已不存在、根目录无法加入收藏、目录已在收藏栏中。

### 4.9 快速过滤

1. 在**当前激活栏**按下任意字母或数字键，栏底部会弹出输入框，该字符成为第一个过滤字符（带 `Ctrl` / `Alt` 的组合键不触发）。
2. 列表即时只显示名称包含输入字符的项目，不区分大小写。
3. 中文名称支持**拼音首字母**：`wd` 可匹配「文档」，`zml` 匹配「主目录」，`tp` 匹配「图片」；英文与数字按普通子串匹配。
4. 输入框右侧显示「匹配数 / 总数」，点击 `×` 或按 `Esc` 关闭过滤并恢复完整列表。
5. 过滤只影响当前激活栏。过滤期间 `Ctrl+A`、复制 / 剪切 / 删除 / 打开都只作用于可见项，避免误操作。
6. 输入框聚焦时，文件快捷键让位给文本编辑；地址栏编辑或弹窗打开时同样不会触发过滤。

## 5. 个性化设置

### 5.1 界面配色

点击工具栏的配色按钮，在「浅色 / 深色 / 铁锈」中选择，当前项标注「（当前）」。出厂默认是铁锈主题，选择后立即写入配置。也可在启动时用 `--theme=light|dark|rust` 或环境变量 `RUFDIR_THEME` 指定。

### 5.2 界面语言

齿轮 →「系统配置」→ 窗口从上到下依次是「语言」、「外观」（字体与字号）、「文件列表」（显示隐藏 / 系统文件）；在「语言」下拉框中选择 `English` 或 `中文`。窗口右下角三个按钮语义如下：

| 按钮 | 效果 |
| --- | --- |
| 应用 | 立即生效，但不写入 `config.ini`（仅本次运行有效） |
| 保存 | 立即生效并写入 `config.ini` |
| 取消 | 丢弃草稿，回滚到上次保存的值（`Esc` 等同取消） |

切换语言会同步刷新标签标题、列标题、收藏默认名、驱动器类型名等所有缓存文案，无需重启。「系统配置」和「关于」窗口的标题栏文字固定使用默认字号 **12 px**，不随界面字号放大；窗口内容仍按当前字号显示。

### 5.3 字体与字号

齿轮 →「系统配置」→「外观」区：

- **字体**下拉框：程序启动时扫描 `%SystemRoot%\Fonts`（Windows 系统字体目录），把其中所有 `.ttf` / `.ttc` / `.otf` / `.otc` 字体**全部**列出，并显示从字体文件 `name` 表里读出的**完整字体名**（如 `Microsoft YaHei`、`Segoe UI`、`Arial Bold`），而不是 `msyh`、`segoeui` 这样的文件名简称；名称不汉化，按字母排序，列表较长时可滚动。有字重 / 倾斜的字体会在名称后附带样式（如 `Arial Bold`），少数读不到名称的字体回退显示文件名。位图字体（`.fon`）等 egui 无法解析的格式不列入。默认字体由系统决定：**中文 Windows 用微软雅黑 Microsoft YaHei，其它系统用 Segoe UI**，并在列表中置顶。字体文件不随发布包分发。
- **字体大小**滑块：8–32 px 整数，默认 **12 px**；界面所有文字按比例缩放（小字 0.72×、标题 1.44×）。拖动滑块时配置窗口大小**保持不变**，只有「应用 / 保存」真正改变界面字号后，窗口才按生效字号调整；底部按钮栏固定，内容超出时上半部分可滚动。

字体与字号在「应用 / 保存」后立即生效，无需重启；「取消 / Esc」回滚到上次保存的值（包括已通过「应用」临时生效的改动）。也可用启动参数 `--font=simhei` / 环境变量 `RUFDIR_FONT`、`--font-size=20` / `RUFDIR_FONT_SIZE` 覆盖配置（优先级最高，并作为本次会话的设置参与保存）。配置文件里 `Font` 的值是字体文件名去掉扩展名（界面显示的是完整名称），也接受直接写完整字体名，如 `Font=Microsoft YaHei`；见第 6 章。

> 字体文件缺失或无法解析时，程序会顺次使用默认字体与其它常见系统字体；多个可用字体组成字形回退链，例如英文系统用 Segoe UI 显示中文界面时，中文字符会由系统中的中文字体补齐。旧配置里的 `Font=noto-sans-sc-w325` 会自动迁移到系统默认字体。

### 5.4 隐藏 / 系统文件

同一窗口最下方的「文件列表」区勾选「显示隐藏 / 系统文件」后，带 Hidden 或 System 属性的目录会出现在文件列表中；默认关闭。三个按钮的三态语义与语言设置相同。

## 6. 配置文件 `config.ini`

文件位于 `rufdir.exe` 同目录，以 `#` 或 `;` 开头的行为注释；手动修改在下次启动生效，程序退出时会自动重写。

| 段 | 键 | 出厂值 | 说明 |
| --- | --- | --- | --- |
| `[Favorites]` | `路径=显示名` | 空 | 每行一个收藏目录；首次启动自动填充系统文件夹 |
| `[Panes]` | `Layout` / `ActivePane` / `Pane0` / `Pane1` | `horizontal` / `0` / `0\|` / `0\|` | 分栏布局、激活栏与各栏标签；空路径表示驱动器列表 |
| `[Sidebar]` | `Collapsed` | `0` | 侧栏是否折叠成窄条（默认展开） |
| `[System]` | `ShowHiddenSystem` | `0` | 是否显示隐藏 / 系统目录 |
| `[System]` | `Language` | `en` | 界面语言：`en` 英文 / `zh` 中文 |
| `[System]` | `Font` | 空 | 字体文件名去掉扩展名（下拉框显示其完整字体名，如 `Microsoft YaHei`）；也接受直接写完整字体名；留空 = 中文系统微软雅黑、其它系统 Segoe UI |
| `[System]` | `FontSize` | `12` | 界面字号（px，整数 8–32） |
| `[Theme]` | `Mode` | `rust` | 配色：`light` / `dark` / `rust` |
| `[Window]` | 位置与尺寸 | 空 | 首次启动留空，由系统定位；之后记录位置、大小与最大化状态 |

分发软件时请使用发布包内的干净模板；程序退出写回的配置会包含本机路径与窗口几何。

## 7. 快捷键速查

| 按键 | 功能 |
| --- | --- |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | 复制 / 剪切 / 粘贴（与资源管理器互通） |
| `Ctrl+A` | 全选当前激活栏（过滤时只选可见项） |
| `Delete` | 移入回收站 |
| `Shift+Delete` | 彻底删除（需确认） |
| `Y` / `N` | 彻底删除确认框内确认 / 取消 |
| 字母 / 数字 | 打开当前激活栏的快速过滤，并作为首个过滤字符 |
| `Esc` | 优先关闭过滤；否则取消拖拽、清除剪切标记、取消配置 / 关于窗口或确认框 |
| `Enter` | 地址栏跳转；拖拽确认框中等于「复制」 |
| 双击 / 中键 / 右键 | 进入或打开 / 关闭标签 / 上下文菜单 |

编辑地址栏或过滤输入框、以及弹窗打开期间，文件快捷键暂停响应。

## 8. 关于窗口

点击工具栏最右侧的「关于」按钮，可查看：版本 `0.1.0`、构建日期 `2026-12-02`、运行平台 `Windows (x64)`、技术栈 `Rust · eframe / egui 0.29.1`、当前界面字体与字号（中文系统默认 `Microsoft YaHei · 12 px`，英文系统默认 `Segoe UI · 12 px`，按完整字体名显示，随系统配置变化）、许可协议 `MIT`、版权所有 `© 2026 David Duan`。按 `Esc`、点「关闭」或标题栏 `×` 均可关闭；标题栏文字固定为默认字号 12 px。

## 9. 常见问题与注意事项

- **为什么复制成功后底部没有提示？** 底部状态栏按设计只显示警告和错误；成功、取消类操作保持静默，可通过列表变化或每栏统计确认结果。
- **过滤时删除安全吗？** 安全。被过滤隐藏的项目不会参与全选、复制、剪切、删除和打开。
- **桌面没出现在收藏里？** 桌面通过 Windows 已知文件夹接口解析，支持重定向与 OneDrive；若目录确实不存在，点击时会在状态栏提示。
- **配置被改乱了怎么办？** 关闭程序后，用发布包里的干净 `config.ini` 覆盖同目录文件，或直接删除该文件让程序重新生成。
- **可以换语言而不用重启吗？** 可以，系统配置的「应用 / 保存」会立即刷新整个界面。
- **下拉框里为什么找不到 `msyh`？** 列表显示字体文件 `name` 表里的完整名称（如 `Microsoft YaHei`），而不是文件名简称；按名称字母排序，可用滚动条查找。配置文件里存的仍是稳定的文件名 ID，旧配置照常兼容；手写配置或 `--font` 也可以直接填完整字体名。
- **选了字体但界面没变化？** 该字体文件可能已损坏或无法被解析，程序会自动顺次回退到默认字体与其它系统字体，不会崩溃；可换一个字体再「应用 / 保存」。另外，字体集合（`.ttc`）只使用其中的第一个字面。字号设为较大值（如 32px）并「应用 / 保存」后，配置窗口会按生效字号放大以避免文字重叠；只拖动滑块不会改变窗口大小。
- **软件支持 macOS / Linux 吗？** 暂不支持，核心文件操作依赖 Win32 API。

---

# English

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

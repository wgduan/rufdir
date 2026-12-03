# Rufdir

基于 Rust 和 [eframe/egui](https://github.com/emilk/egui) 开发的 Windows 多栏文件管理器，侧重多标签页浏览、跨栏拖放传输，以及界面状态的完整持久化。

名称 **Rufdir** 由「Rufous」与「Directory」两个单词拼接而成。

**软件主页：** https://wgduan.github.io/rufdir/

English version: [README.md](README.md)　｜　帮助文档：[中文](HELP.zh-CN.md) / [English](HELP.md)

> Rufdir 目前仅支持 Windows：驱动器枚举、隐藏 / 系统属性判断、剪贴板文件操作与回收站都依赖 Win32 API。

## 功能特性

- **多栏布局** —— 支持左右或上下分割，可通过工具栏添加 / 移除分栏；每栏拥有独立的多标签页。
- **标签页** —— 中键单击标签关闭，双击标签栏空白处新建，右键标签把所在文件夹加入收藏；标签宽度有限制，保证文字可读。
- **可折叠侧栏** —— 显示驱动器列表与收藏目录；收起后变成窄图标条，可弹出菜单打开各项，收起状态会被记住。展开时按住收藏项上下拖动即可调整顺序，结果自动保存。
- **拖放操作** —— 可把文件 / 文件夹拖到另一栏、拖到某个文件夹行，或拖到面包屑的某一级直接进入对应子目录。放下时弹出确认对话框，提供 **复制 / 移动 / 取消**（默认复制，回车即复制）；目标已有同名项时改为列出冲突项并提供 **覆盖 / 重命名**（默认重命名）；拖动过程中按 **Esc** 取消。
- **重命名** —— 右键单个文件 / 文件夹选择「重命名」，或按 `F2`。选中项上会出现就地输入框并预选名称（保留扩展名）；按 `Enter` 生效，点 `×` 或按 `Esc` 取消。成功后自动更新已打开的标签、收藏与当前视图。
- **与资源管理器双向拖放** —— 可从资源管理器或桌面把文件拖入本程序并选择复制 / 移动（同名时可选覆盖 / 重命名）；也可从文件列表把文件拖到资源管理器或桌面。在资源管理器中复制或剪切的文件也都可以粘贴到此处，剪切 / 粘贴会被正确识别为移动。粘贴遇到同名文件时同样弹出确认框，可选重命名 / 覆盖 / 取消；无同名项则直接粘贴。
- **主题** —— 内置深色、浅色、铁锈与海洋四种。配色从可执行文件同目录的 `themes/*.json` 读取并在启动时自动发现，新增配色只需放入一个新的 JSON 文件，无需重新编译；所选主题会保存并在启动时恢复。
- **系统配置** —— 工具栏最右侧齿轮打开配置窗口：设置是否显示隐藏 / 系统目录、选择界面语言（目前为 English / 中文）、从下拉框选择字体（按 Windows Fonts 目录中每个字体的完整名称列出）以及设置界面字号（8–32 px，默认 12）。**应用** 立即生效但只限本次会话，**保存** 生效并写入配置，**取消** 回滚。语言列表由数据驱动，字体目录在启动时从系统读取。窗口从上到下依次为语言、外观（字体 / 字号）、文件列表（显示隐藏 / 系统文件）；系统配置与关于窗口的标题栏跟随当前设置的界面字号。
- **快速过滤** —— 在当前激活栏直接键入字母或数字，该栏底部状态栏会弹出过滤框，列表即时只显示包含输入文字的项目；中文名称还支持拼音首字母匹配（例如 `wd` 匹配「文档」、`zml` 匹配「主目录」）。点 × 或按 **Esc** 关闭过滤并恢复完整列表。
- **关于窗口** —— 齿轮右侧的信息按钮显示版本、构建日期、技术栈与许可协议，内容全部本地化。
- **状态持久化** —— 收藏、分栏布局与标签页、侧栏状态、主题、窗口位置与大小，以及系统设置都写入可执行文件同目录的 `config.ini`。发布包只提供 `config.default.ini` 模板，升级覆盖不会冲掉你的设置；配置损坏时会备份为 `config.corrupt.*.ini`，用模板重建并尽量保留可识别的自定义项。
- **字体** —— 不随程序打包任何字体。下拉框列出 `%SystemRoot%\Fonts` 下全部 `.ttf` / `.ttc` / `.otf` / `.otc` 文件，显示从字体文件 `name` 表读取的**完整字体名**（`Microsoft YaHei`、`Segoe UI`、`Arial Bold` 等），而不是 `msyh` 这类简短文件名；列表按字母排序，配置中仍保存稳定的文件名 ID。中文 Windows 默认微软雅黑，其它系统默认 Segoe UI。字体缺失或无法解析时会回退到默认字体及其它已安装字体，多个可用字体组成字形回退链，因此英文系统上中文也能正常显示。`epaint` 在构建时打了补丁以改善亚像素字形定位；字体与字号还可通过 `--font` / `--font-size` 或 `RUFDIR_FONT` / `RUFDIR_FONT_SIZE` 覆盖。
- **状态栏** —— 底部主状态栏只显示警告 / 错误（橙色），常规操作结果保持静默，每栏统计信息不受影响。

## 键盘快捷键

| 按键 | 功能 |
| --- | --- |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | 复制 / 剪切 / 粘贴选中的文件（与资源管理器互通；同名时询问重命名 / 覆盖） |
| `Ctrl+A` | 选中当前栏的全部项目（过滤时只选可见项） |
| `Delete` | 把选中项移入回收站 |
| `Shift+Delete` | 永久删除选中项（带确认） |
| `F2` | 重命名选中的文件 / 文件夹 |
| 字母 / 数字 | 在当前栏打开快速过滤，该键成为首个过滤字符 |
| `Esc` | 关闭快速过滤；否则取消拖动、清除剪切标记或关闭 / 确认对话框 |

正在编辑地址栏或快速过滤框、以及打开对话框时，快捷键不生效。

## 构建

需要稳定的 Rust 工具链。构建时**不**需要 Windows SDK 的 `rc.exe` —— 编译好的图标资源（`resources/rufdir.res`）已入库，由 `build.rs` 直接链接。

```bash
cargo build --release
```

可执行文件输出到 `target/release/rufdir.exe`。首次运行会在同目录创建 `config.ini`；可直接编辑该文件，或通过齿轮窗口修改设置。

`Cargo.toml` 中的 `[patch.crates-io]` 指向 `vendor/epaint`，这是带有 Rufdir 字形定位补丁的本地副本；克隆或构建时请保留该目录。

## 源码结构

`src/main.rs` 只包含模块声明、crate 内部重导出和启动入口；业务代码按职责拆分如下：

| 路径 | 职责 |
| --- | --- |
| `src/platform/` | Win32 封装 —— `windows_api`（驱动器、按键状态、拼音首字母）、`windows_shell`（用默认程序打开）、`windows_fileops`（回收站、`CF_HDROP` 剪贴板）、`windows_menu`（资源管理器右键菜单）、`windows_icons`（Shell 图标）。每个文件都在 `#[cfg]` 隔离的兄弟模块里保留非 Windows 桩实现。 |
| `src/app/` | `FileExplorerApp` —— `mod.rs`（状态、帧循环、工具栏 / 状态栏）、`sidebar.rs`（展开与收起两种侧栏）、`panes/`（见下）、`dialogs.rs`（删除 / 拖动 / 传输 / 关于 / 系统配置）、`settings.rs`（配置应用与回滚）、`shortcuts.rs`（按键轮询与图标请求）。 |
| `src/app/panes/` | `mod.rs` 编排一帧；`tabs.rs`（标签栏）、`address.rs`（地址栏、面包屑及其菜单）、`list.rs`（排序表头、图标请求、状态栏、文件行及其交互）、`layout.rs`（左右 / 上下分栏）。`draw_pane` 调用这些方法，并通过 `AddressOutcome` / `FileListOutcome` 在阶段之间传递结果。 |
| `src/tab.rs`、`src/pane.rs`、`src/model.rs` | 标签状态（含历史与行缓存）、分栏（标签集合 + 当前标签）、共享数据类型（条目、行、拖放目标、面包屑菜单）。 |
| `src/fonts.rs`、`src/theme.rs`、`src/i18n.rs`、`src/filter.rs` | 系统字体目录与字号、从 `themes/*.json` 加载的配色方案、从 `lang/*.json` 加载的语言选择与 `tr()` / `tf!`、快速过滤匹配（子串 + 拼音首字母）。 |
| `src/config.rs`、`src/fileops.rs`、`src/icons.rs`、`src/ui.rs`、`src/util.rs`、`src/svg_icon.rs` | `config.ini` 读写、复制 / 移动辅助函数、图标纹理、通用控件、格式化与辅助函数，以及极简 SVG 光栅化器。 |
| `src/prelude.rs` | 各模块开头共用的 `use` 列表。 |

模块之间通过 `pub(crate)` 与 crate 根重导出交换项目，因此调用处仍可直接使用 `tr(...)`、`FileEntry` 这类裸名。

## 配置文件

`config.ini` 位于 `rufdir.exe` 同目录，退出时自动重写。分栏路径留空时显示驱动器列表。

```ini
[Favorites]        # 路径=显示名称，每行一项
[Panes]            # Layout、ActivePane、Pane0=激活索引|路径|路径...
[Sidebar]          # Collapsed=0/1
[System]           # ShowHiddenSystem=0/1、Language=en|zh（界面语言）
[Theme]            # Mode=<主题代码>，如 rust|dark|light|ocean；任意 themes/<code>.json 均可
[Window]           # Position=x,y / Size=w,h / Maximized=0/1
```

干净模板随包提供为 `config.default.ini`（不是 `config.ini`），因此升级解压覆盖旧目录不会清空设置：首次启动才复制到 `config.ini`；若 `config.ini` 损坏，会先备份为 `config.corrupt.*.ini`，再用模板重建并还原可识别的自定义值。模板不含本机路径：`[Favorites]` 与 `[Window]` 为空，分栏路径留空，侧栏展开（显示驱动器与收藏），主题为铁锈。首次启动时 Rufdir 会填充系统文件夹（主目录、桌面、文档、下载、图片、音乐、视频；桌面使用 Windows 已知文件夹路径，支持重定向 / OneDrive 桌面），各栏都打开驱动器列表，使用默认窗口大小并让 Windows 决定位置，然后把结果写回 `config.ini`。默认主题为铁锈，高亮色已压暗，浅色文字依然清晰；主题菜单中还可选择浅色与深色。配色来自 `themes/rust.json`、`themes/light.json`、`themes/dark.json` 与 `themes/ocean.json`：复制其中一份改名并修改颜色即可新增配色，新主题会自动出现在菜单中（`Mode` 填文件名去掉 `.json`）；菜单中显示的主题名取自文件里的 `_theme_name`，有对应语言资源时会自动翻译。界面文字来自 `lang/en.json` 与 `lang/zh.json`，支持英文与中文，`[System] Language` 默认为 `en`，新增语言只需放入一个新的 `lang/<code>.json`。点击工具栏齿轮打开系统配置窗口即可切换语言：**应用** 立即生效但不写盘，**保存** 生效并写入 `config.ini`，**取消** 恢复已保存的值。

## 许可协议

MIT —— 详见 [LICENSE](LICENSE)。

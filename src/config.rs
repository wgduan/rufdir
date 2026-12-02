//! 配置文件 `config.ini`：路径、收藏、分栏布局、窗口几何与系统配置读写。

use crate::prelude::*;
use crate::*;

/// 配置文件路径：优先 `%APPDATA%\Rufdir\config.ini`，取不到 APPDATA 时退回
/// 可执行文件所在目录（便携用法）。用纯文本而不是 JSON，路径里的反斜杠不必转义，
/// 用户手工编辑也不会踩转义坑。
/// 配置文件的固定位置：可执行文件同目录下的 `config.ini`。
/// 这样整个目录（exe + resources + config.ini）可以整体拷走，换机器即用。
pub(crate) fn config_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("config.ini")))
}

/// 旧版本把配置放在 `%APPDATA%\Rufdir\config.ini`。只在 exe 同目录还没有配置时
/// 用它兜底读一次并迁移过去，避免升级后丢掉已经攒下的收藏。
pub(crate) fn legacy_config_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    if appdata.is_empty() {
        return None;
    }
    Some(PathBuf::from(appdata).join("Rufdir").join("config.ini"))
}

/// 读取收藏栏配置。文件不存在或读不出来返回 `None`（调用方据此决定是否用默认值）。
/// 格式：`[Favorites]` 段内每行 `路径=显示名`，显示名可省略（省略时取目录名）；
/// `#` / `;` 开头为注释。显示名里可能有 `=`，所以按最后一个 `=` 切分。
/// 段名同时兼容旧版中文写法 `[收藏栏]`（下次写回时自动换成英文）。
pub(crate) fn load_favorites() -> Option<Vec<(String, PathBuf)>> {
    let path = config_path()?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => {
            // exe 同目录里还没有配置：看看旧位置有没有，有就搬过来（写失败也无妨，
            // 下次启动会再试一遍，内存里的列表照常可用）。
            let legacy = fs::read_to_string(legacy_config_path()?).ok()?;
            let _ = fs::write(&path, &legacy);
            legacy
        }
    };
    let mut favorites: Vec<(String, PathBuf)> = Vec::new();
    let mut in_section = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim();
            in_section = name == "Favorites" || name == crate::tr("Favorites", "收藏栏");
            continue;
        }
        if !in_section {
            continue;
        }
        let (raw_path, label) = match line.rfind('=') {
            Some(index) => (line[..index].trim(), line[index + 1..].trim()),
            None => (line, ""),
        };
        if raw_path.is_empty() {
            continue;
        }
        let entry_path = PathBuf::from(raw_path);
        let entry_label = if label.is_empty() {
            title_of(&entry_path)
        } else {
            label.to_string()
        };
        if entry_label.is_empty() {
            continue;
        }
        // 同一目录重复出现时只保留第一条。
        if favorites.iter().any(|(_, exist)| exist == &entry_path) {
            continue;
        }
        favorites.push((entry_label, entry_path));
    }
    Some(favorites)
}

/// 配置里一个分栏的形态：标签页路径列表（空路径表示「驱动器列表」）+ 当前标签下标。
pub(crate) struct SavedPane {
    pub(crate) tabs: Vec<PathBuf>,
    pub(crate) active: usize,
}

/// `[Panes]` 段解析结果。
pub(crate) struct SavedLayout {
    pub(crate) panes: Vec<SavedPane>,
    pub(crate) layout: PaneLayout,
    pub(crate) active_pane: usize,
}

/// 读取 `[Panes]` 段：布局方向、活动分栏、每栏的标签路径。
/// 文件不存在或没有该段时返回 `None`，调用方退回默认布局。
/// 格式：
/// ```ini
/// [Panes]
/// Layout=horizontal                   # 或 vertical
/// ActivePane=0
/// Pane0=0|C:\Users\me|D:\work         # 当前标签下标|路径|路径……；空路径=驱动器列表
/// ```
/// 段名与键名同时兼容旧版中文写法（`[分栏]` / `布局` / `活动分栏` / `栏N`，
/// 布局值 `左右` / `上下`），下次写回时自动换成英文。
pub(crate) fn load_saved_layout() -> Option<SavedLayout> {
    let path = config_path()?;
    let text = fs::read_to_string(&path).ok()?;
    let mut in_section = false;
    let mut layout = PaneLayout::Horizontal;
    let mut active_pane = 0usize;
    let mut panes: Vec<SavedPane> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim();
            in_section = name == "Panes" || name == "分栏";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Layout" | "布局" => {
                let value = value.trim();
                layout = if value == "vertical" || value == "上下" {
                    PaneLayout::Vertical
                } else {
                    PaneLayout::Horizontal
                };
            }
            "ActivePane" | "活动分栏" => active_pane = value.trim().parse().unwrap_or(0),
            other => {
                let rest = other
                    .strip_prefix("Pane")
                    .or_else(|| other.strip_prefix('栏'));
                let Some(index) = rest.and_then(|rest| rest.trim().parse::<usize>().ok()) else {
                    continue;
                };
                let mut fields = value.split('|');
                let active = fields
                    .next()
                    .and_then(|item| item.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                // 没有任何路径（例如只写了 `栏0=0`）也算这一栏存在，
                // 恢复时该栏会显示「驱动器列表」，而不是被跳过、落回默认目录。
                let tabs: Vec<PathBuf> = fields.map(PathBuf::from).collect();
                if panes.len() <= index {
                    panes.resize_with(index + 1, || SavedPane {
                        tabs: Vec::new(),
                        active: 0,
                    });
                }
                panes[index] = SavedPane { tabs, active };
            }
        }
    }
    if panes.is_empty() {
        return None;
    }
    Some(SavedLayout {
        panes,
        layout,
        active_pane,
    })
}

/// 按配置恢复分栏。保存的路径已经不存在（或本来就是驱动器列表）时，
/// 该标签退回「驱动器列表」视图，而不是显示一个打不开的空目录。
pub(crate) fn restore_panes(saved: &SavedLayout) -> Vec<FilePane> {
    let panes: Vec<FilePane> = saved
        .panes
        .iter()
        .map(|saved_pane| {
            let tabs = saved_pane
                .tabs
                .iter()
                .map(|path| {
                    if path.as_os_str().is_empty() || !path.is_dir() {
                        Tab::drives()
                    } else {
                        Tab::new(path.clone())
                    }
                })
                .collect();
            FilePane::from_tabs(tabs, saved_pane.active)
        })
        .collect();
    if panes.is_empty() {
        vec![FilePane::drives()]
    } else {
        panes
    }
}

/// 窗口几何：外层窗口左上角坐标 + 内容区大小（逻辑像素 points），外加是否最大化。
///
/// 位置取外框（含标题栏）而不是内容区，是因为 `ViewportBuilder::with_position`
/// 设置的也是外框位置；大小取内容区，是因为它对应 `with_inner_size`。
/// 两者各取各的，重启后窗口不会因为标题栏高度而逐次变大或变小。
#[derive(Clone, Copy, Debug)]
pub(crate) struct WindowState {
    pub(crate) pos: egui::Pos2,
    pub(crate) inner_size: egui::Vec2,
    pub(crate) maximized: bool,
}

/// 读取 `[Window]` 段。缺段、缺字段或数值明显不合理时返回 `None`，
/// 调用方据此使用默认尺寸、交给系统决定位置。键名兼容旧版中文写法
/// （`[窗口]` / `位置` / `大小` / `最大化`）。
pub(crate) fn load_window_geometry() -> Option<WindowState> {
    let path = config_path()?;
    let text = fs::read_to_string(&path).ok()?;
    let mut in_section = false;
    let mut pos: Option<egui::Pos2> = None;
    let mut size: Option<egui::Vec2> = None;
    let mut maximized = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim();
            in_section = name == "Window" || name == "窗口";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            // 格式：Position=x,y
            "Position" | "位置" => {
                let mut parts = value.split(',');
                let x = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                let y = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                if let (Some(x), Some(y)) = (x, y) {
                    pos = Some(egui::pos2(x, y));
                }
            }
            // 格式：Size=w,h
            "Size" | "大小" => {
                let mut parts = value.split(',');
                let w = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                let h = parts.next().and_then(|item| item.trim().parse::<f32>().ok());
                if let (Some(w), Some(h)) = (w, h) {
                    size = Some(egui::vec2(w, h));
                }
            }
            "Maximized" | "最大化" => maximized = value.trim() == "1",
            _ => {}
        }
    }
    let size = size?;
    // 容忍手工编辑写的离谱数值：太小的当成没配置，避免窗口打不开。
    if !(200.0..=20000.0).contains(&size.x) || !(150.0..=20000.0).contains(&size.y) {
        return None;
    }
    Some(WindowState {
        pos: pos?,
        inner_size: size,
        maximized,
    })
}

/// 读取 `[Sidebar]` 段里的收起状态。缺段、缺字段或值不认识时返回 `None`
/// （调用方按展开处理）。键名兼容旧版中文写法（`[侧栏]` / `收起`）。
pub(crate) fn load_sidebar_collapsed() -> Option<bool> {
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
            in_section = name == "Sidebar" || name == "侧栏";
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if matches!(key.trim(), "Collapsed" | "收起") {
            return Some(matches!(value.trim(), "1" | "true" | "yes" | "on"));
        }
    }
    None
}

/// 系统配置：由工具栏最右侧的配置按钮打开界面修改。
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct SystemConfig {
    /// 文件列表是否显示带隐藏 / 系统属性的目录。
    pub(crate) show_hidden_system: bool,
    /// 界面语言，默认英文。
    pub(crate) language: Language,
    /// 界面字体 ID（系统 Fonts 目录里的字体文件名）；界面显示其完整字体名。
    /// 默认按系统语言决定。
    pub(crate) font: String,
    /// 界面字号（整数 px，8~32）。
    pub(crate) font_size: u8,
}

/// 读取 `[System]` 段。缺段、缺字段或值不认识时按默认处理
/// （隐藏系统目录 + 英文界面 + 系统默认字体 12px）。
/// 命令行 / 环境变量优先级最高，覆盖后作为本次会话的设置参与三态管理。
pub(crate) fn load_system_config() -> SystemConfig {
    let mut config = SystemConfig {
        show_hidden_system: false,
        language: Language::English,
        font: default_font_id(),
        font_size: FONT_SIZE_DEFAULT,
    };
    if let Some(path) = config_path() {
        if let Ok(text) = fs::read_to_string(&path) {
            let mut in_section = false;
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                    continue;
                }
                if line.starts_with('[') && line.ends_with(']') {
                    in_section = line[1..line.len() - 1].trim() == "System";
                    continue;
                }
                if !in_section {
                    continue;
                }
                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };
                match key.trim() {
                    "ShowHiddenSystem" => {
                        config.show_hidden_system =
                            matches!(value.trim(), "1" | "true" | "yes" | "on");
                    }
                    "Language" => {
                        if let Some(language) = Language::from_config(value.trim()) {
                            config.language = language;
                        }
                    }
                    "Font" => {
                        if let Some(font) = resolve_font_id(value.trim()) {
                            config.font = font;
                        }
                    }
                    "FontSize" => {
                        if let Ok(size) = value.trim().parse::<f32>() {
                            config.font_size = normalize_font_size(size);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    if let Some(font) = resolve_font_arg() {
        config.font = font;
    }
    if let Some(size) = resolve_font_size_arg() {
        config.font_size = size;
    }
    config
}

/// 把收藏栏、分栏布局、侧栏状态与窗口几何写回配置文件
/// （先写临时文件再改名，避免写一半断电留下半截配置）。
pub(crate) fn write_config(
    favorites: &[(String, PathBuf)],
    layout: PaneLayout,
    panes: &[FilePane],
    active_pane: usize,
    sidebar_collapsed: bool,
    theme: Theme,
    window: Option<WindowState>,
    system: SystemConfig,
) -> io::Result<()> {
    let Some(path) = config_path() else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            crate::tr("Could not find a writable config directory", "找不到可写配置目录"),
        ));
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut text = String::from(
        "# Rufdir configuration\n\
         # [Favorites] one directory per line: path=display name (name optional, defaults to folder name)\n\
         #   Left empty on first run; Rufdir fills it with your system folders and saves back.\n\
         # [Panes] saved tabs of each pane: PaneN=active index|path|path...\n\
         #   An empty path shows the drive list; lines starting with # or ; are comments.\n\
         # [Sidebar] whether the sidebar is collapsed into a narrow icon rail (1 = collapsed).\n\
         # [System] ShowHiddenSystem=0/1; Language=en|zh; Font=<font name>; FontSize=8-32 (UI text px).\n\
         #   Font: any .ttf/.ttc/.otf/.otc in the Windows Fonts folder, by file name\n\
         #     without extension (the drop-down shows its full font name); a full\n\
         #     font name is accepted too. Empty = Microsoft YaHei on Chinese Windows,\n\
         #     Segoe UI otherwise.\n\
         # [Theme] last used color scheme: dark, light or rust.\n\
         # [Window] last window position (outer top-left) and inner size, in logical pixels.\n\
         #   Left empty on first run; Rufdir uses the default size and lets Windows place the window.\n\
         # Rewritten automatically on exit; manual edits take effect on next start.\n\n[Favorites]\n",
    );
    for (label, entry) in favorites {
        text.push_str(&entry.to_string_lossy());
        text.push('=');
        text.push_str(&favorite_label_for(label, system.language));
        text.push('\n');
    }
    text.push_str("\n[Panes]\n");
    text.push_str("Layout=");
    text.push_str(match layout {
        PaneLayout::Horizontal => "horizontal",
        PaneLayout::Vertical => "vertical",
    });
    text.push('\n');
    text.push_str(&format!("ActivePane={active_pane}\n"));
    for (index, pane) in panes.iter().enumerate() {
        text.push_str(&format!("Pane{index}={}", pane.active));
        for tab in &pane.tabs {
            text.push('|');
            // 驱动器列表没有路径，留空即可（读回时按「驱动器列表」处理）。
            if tab.source == TabSource::Directory {
                text.push_str(&tab.path.to_string_lossy());
            }
        }
        text.push('\n');
    }
    text.push_str("\n[Sidebar]\n");
    text.push_str(&format!("Collapsed={}\n", u8::from(sidebar_collapsed)));
    text.push_str("\n[System]\n");
    text.push_str("# Show directories with Hidden or System attributes (0 = hide, 1 = show).\n");
    text.push_str(&format!(
        "ShowHiddenSystem={}\n",
        u8::from(system.show_hidden_system)
    ));
    text.push_str("# UI language: en = English, zh = Chinese.\n");
    text.push_str(&format!("Language={}\n", system.language.config_value()));
    text.push_str("# Font: installed Windows font file name (drop-down shows its full name);\n#   a full font name is accepted too; empty uses the system default.\n");
    text.push_str(&format!("Font={}\n", system.font));
    text.push_str("# FontSize: UI text size in px (8-32).\n");
    text.push_str(&format!("FontSize={}\n", system.font_size));
    text.push_str("\n[Theme]\n");
    text.push_str(&format!(
        "Mode={}\n",
        match theme {
            Theme::Dark => "dark",
            Theme::Light => "light",
            Theme::Rust => "rust",
        }
    ));
    // [Window] 段头始终保留：没有几何数据时留空，启动时按默认尺寸/位置开窗。
    text.push_str("\n[Window]\n");
    if let Some(window) = window {
        text.push_str(&format!(
            "Position={:.0},{:.0}\n",
            window.pos.x, window.pos.y
        ));
        text.push_str(&format!(
            "Size={:.0},{:.0}\n",
            window.inner_size.x, window.inner_size.y
        ));
        text.push_str(&format!("Maximized={}\n", u8::from(window.maximized)));
    }
    let temp = path.with_extension("ini.tmp");
    fs::write(&temp, text)?;
    if let Err(error) = fs::rename(&temp, &path) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

pub(crate) fn default_favorites() -> Vec<(String, PathBuf)> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\"));

    let mut favorites = vec![(crate::tr("Home", "主目录").to_string(), home.clone())];
    // 桌面紧跟主目录：优先取系统登记的桌面路径（支持重定向 / OneDrive），
    // 取不到时退回 USERPROFILE\Desktop。
    #[cfg(windows)]
    let desktop = windows_api::desktop_folder().or_else(|| {
        let fallback = home.join("Desktop");
        fallback.is_dir().then_some(fallback)
    });
    #[cfg(not(windows))]
    let desktop = {
        let fallback = home.join("Desktop");
        fallback.is_dir().then_some(fallback)
    };
    if let Some(path) = desktop.filter(|path| path.is_dir()) {
        favorites.push((crate::tr("Desktop", "桌面").to_string(), path));
    }
    let folders = [
        (crate::tr("Documents", "文档"), "Documents"),
        (crate::tr("Downloads", "下载"), "Downloads"),
        (crate::tr("Pictures", "图片"), "Pictures"),
        (crate::tr("Music", "音乐"), "Music"),
        (crate::tr("Videos", "视频"), "Videos"),
    ];
    for (label, folder) in folders {
        let path = home.join(folder);
        if path.is_dir() {
            favorites.push((label.to_string(), path));
        }
    }
    favorites
}

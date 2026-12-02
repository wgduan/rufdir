#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use egui::{FontData, FontDefinitions, FontFamily, Layout, ProgressBar, ScrollArea, TextEdit, Vec2};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// 界面语言。`[System] Language=en|zh`，默认英文。
///
/// 以后要增加语言，配置界面的下拉框无需改动，只需：
/// 1. 在枚举里加变体并加进 `ALL`；
/// 2. 补齐 `config_value` / `from_config` / `label` / `code` 的分派；
/// 3. 文案层 `tr()` / `tf!` 目前是「中文 / 其他英文」二元分派，改为按
///    `current_language()` 查多语言表；`favorite_label_for()` 同理。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Language {
    English,
    Chinese,
}

impl Language {
    /// 下拉框选项的唯一数据源；加语言时只改这里，界面自动多出一项。
    const ALL: [Self; 2] = [Self::English, Self::Chinese];

    fn config_value(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Chinese => "zh",
        }
    }

    fn from_config(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "en" | "english" => Some(Self::English),
            "zh" | "cn" | "chinese" | "中文" => Some(Self::Chinese),
            _ => None,
        }
    }

    /// 用各语言自己的名字显示，是语言选择器的惯例。
    fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Chinese => "中文",
        }
    }

    /// 全局状态存编码而不是 bool：以后加语言不用再改存储层。
    fn code(self) -> u8 {
        match self {
            Self::English => 0,
            Self::Chinese => 1,
        }
    }

    fn from_code(code: u8) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|language| language.code() == code)
            .unwrap_or(Self::English)
    }
}

/// 界面字体：下拉框列出 Windows 系统字体目录（`%SystemRoot%\Fonts`）里
/// 所有 TrueType / OpenType 字体，显示从字体文件 name 表读出的完整名称
/// （`Microsoft YaHei`、`Segoe UI`…），而不是 `msyh` 这样的文件名简称。
/// 配置里 `[System] Font=<字体文件名去掉扩展名>`：文件名稳定且唯一，作为 ID；
/// 手写配置与命令行也接受完整字体名。默认字体按系统 UI 语言决定：
/// 中文系统用微软雅黑 `msyh`，其它系统用 Segoe UI `segoeui`。
/// 字体文件不随发布包分发；缺失或无法解析时顺次回退到后面的候选字体。
#[derive(Clone, Debug)]
struct SystemFont {
    /// 字体文件名去掉扩展名：配置文件里的稳定 ID。
    id: String,
    /// 下拉框显示的完整字体名（英文 Family，必要时附带 Subfamily）。
    label: String,
    path: PathBuf,
}

/// 系统字体目录只扫描一次；下拉框、配置读写与字体安装共用这份快照。
static SYSTEM_FONTS: OnceLock<Vec<SystemFont>> = OnceLock::new();

fn system_fonts() -> &'static [SystemFont] {
    SYSTEM_FONTS.get_or_init(enumerate_system_fonts).as_slice()
}

/// 把 name 表里的原始字节解成文字。Windows / Unicode 平台是 UTF-16BE，
/// 老式 Mac 名称是 MacRoman，这里按 Latin-1 近似处理（英文名称不受影响）。
fn decode_font_name(platform: u16, raw: &[u8]) -> Option<String> {
    let text = match platform {
        0 | 3 => {
            let units: Vec<u16> = raw
                .chunks_exact(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).ok()?
        }
        1 => raw.iter().map(|&byte| char::from(byte)).collect(),
        _ => return None,
    };
    let text = text
        .trim_matches(|ch: char| ch.is_control() || ch == '\0')
        .trim()
        .to_string();
    if text.is_empty() || text.len() > 128 || !text.chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(text)
}

/// 解析 sfnt 的 `name` 表，返回 (Family, Subfamily)。
/// 同一名称常有多语言记录：优先 en-US，再依次是 Unicode 平台、其它英文、
/// 其它 Windows 语言、Mac 平台；Family 取 16（Typographic）→ 1 → 4（Full），
/// Subfamily 取 17（Typographic）→ 2。这样中文系统也显示 `Microsoft YaHei`
/// 这类英文完整名，不会变成 `msyh` 或本地化译名。
fn parse_font_name_table(table: &[u8]) -> Option<(String, String)> {
    if table.len() < 6 {
        return None;
    }
    let count = u16::from_be_bytes([table[2], table[3]]) as usize;
    let string_offset = u16::from_be_bytes([table[4], table[5]]) as usize;
    if count == 0 || count > 1024 || 6 + count * 12 > table.len() {
        return None;
    }
    let mut family: Option<((u8, u8), String)> = None;
    let mut subfamily: Option<((u8, u8), String)> = None;
    let better = |slot: &Option<((u8, u8), String)>, key: (u8, u8)| match slot {
        Some((best, _)) => key < *best,
        None => true,
    };
    for index in 0..count {
        let record = &table[6 + index * 12..6 + (index + 1) * 12];
        let be16 = |at: usize| u16::from_be_bytes([record[at], record[at + 1]]);
        let platform = be16(0);
        let language = be16(4);
        let name_id = be16(6);
        let length = be16(8) as usize;
        let offset = be16(10) as usize;
        let Some(start) = string_offset.checked_add(offset) else {
            continue;
        };
        let Some(end) = start.checked_add(length) else {
            continue;
        };
        if end > table.len() {
            continue;
        }
        let Some(text) = decode_font_name(platform, &table[start..end]) else {
            continue;
        };
        let language_rank: u8 = match (platform, language) {
            (3, 0x0409) => 0,
            (0, _) => 1,
            (3, 0x0809 | 0x0c09 | 0x1009 | 0x1409) => 2,
            (3, _) => 3,
            _ => 4,
        };
        let family_priority = match name_id {
            16 => Some(0),
            1 => Some(1),
            4 => Some(2),
            _ => None,
        };
        if let Some(priority) = family_priority {
            let key = (priority, language_rank);
            if better(&family, key) {
                family = Some((key, text.clone()));
            }
        }
        let subfamily_priority = match name_id {
            17 => Some(0),
            2 => Some(1),
            _ => None,
        };
        if let Some(priority) = subfamily_priority {
            let key = (priority, language_rank);
            if better(&subfamily, key) {
                subfamily = Some((key, text));
            }
        }
    }
    Some((
        family?.1,
        subfamily.map(|(_, text)| text).unwrap_or_default(),
    ))
}

/// 只读 sfnt 目录与 name 表，不把整个字体文件读进内存（系统字体动辄几十 MB）。
/// TTC / OTC 取第一个字面；解析不了就返回 None，由调用方回退到文件名。
fn read_font_names(path: &Path) -> Option<(String, String)> {
    let mut file = fs::File::open(path).ok()?;
    let mut header = [0u8; 12];
    file.read_exact(&mut header).ok()?;
    // `ttcf` 头：tag(4) + version(4) + numFonts(4) + offsetTable[numFonts]，
    // 所以紧跟在读过的 12 字节之后的 u32 就是首个字体的 sfnt 目录偏移。
    let directory = if &header[0..4] == b"ttcf" {
        let mut offset = [0u8; 4];
        file.read_exact(&mut offset).ok()?;
        u64::from(u32::from_be_bytes(offset))
    } else {
        0
    };
    file.seek(SeekFrom::Start(directory)).ok()?;
    let mut sfnt = [0u8; 12];
    file.read_exact(&mut sfnt).ok()?;
    let count = u16::from_be_bytes([sfnt[4], sfnt[5]]) as usize;
    if count == 0 || count > 512 {
        return None;
    }
    let mut records = vec![0u8; count * 16];
    file.read_exact(&mut records).ok()?;
    let mut name_table: Option<(u32, u32)> = None;
    for record in records.chunks_exact(16) {
        if &record[0..4] == b"name" {
            let offset = u32::from_be_bytes([record[8], record[9], record[10], record[11]]);
            let length = u32::from_be_bytes([record[12], record[13], record[14], record[15]]);
            name_table = Some((offset, length));
            break;
        }
    }
    let (offset, length) = name_table?;
    if length < 6 || length > 1 << 20 {
        return None;
    }
    file.seek(SeekFrom::Start(u64::from(offset))).ok()?;
    let mut table = vec![0u8; length as usize];
    file.read_exact(&mut table).ok()?;
    parse_font_name_table(&table)
}

/// Family + Subfamily → 显示名。`Regular` 之类不重复附加，有字重 / 倾斜时
/// 附加，避免 `arial.ttf` 与 `arialbd.ttf` 都显示成 `Arial`。
fn font_label(family: &str, subfamily: &str) -> String {
    let style = subfamily.trim().to_ascii_lowercase();
    let plain = style.is_empty() || matches!(style.as_str(), "regular" | "book" | "normal" | "roman");
    if plain || family.to_ascii_lowercase().contains(&style) {
        family.to_string()
    } else {
        format!("{family} {subfamily}")
    }
}

/// 配置 / 命令行里的字体 ID → 下拉框显示的完整字体名。
/// 找不到时原样返回 ID（例如手工指定的字体已被卸载）。
fn font_display_name(id: &str) -> String {
    system_fonts()
        .iter()
        .find(|font| font.id.eq_ignore_ascii_case(id))
        .map(|font| font.label.clone())
        .unwrap_or_else(|| id.to_string())
}

/// 中文版 Windows：系统 UI 语言或用户 UI 语言的主语言是中文即算。
#[cfg(windows)]
fn is_chinese_windows() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDefaultUILanguage() -> u16;
        fn GetUserDefaultUILanguage() -> u16;
    }
    let languages = unsafe { [GetSystemDefaultUILanguage(), GetUserDefaultUILanguage()] };
    languages.iter().any(|lang| lang & 0x3ff == 0x04)
}

#[cfg(not(windows))]
fn is_chinese_windows() -> bool {
    false
}

/// 出厂默认字体 ID：中文系统微软雅黑，其余 Segoe UI；两者都不存在时依次
/// 试常见字体，最后退回扫描结果的第一项（列表为空时用 `segoeui` 占位）。
fn default_font_id() -> String {
    let preferred = if is_chinese_windows() { "msyh" } else { "segoeui" };
    for id in [
        preferred,
        "msyh",
        "segoeui",
        "simsun",
        "arial",
        "tahoma",
        "calibri",
    ] {
        if let Some(font) = system_fonts()
            .iter()
            .find(|font| font.id.eq_ignore_ascii_case(id))
        {
            return font.id.clone();
        }
    }
    system_fonts()
        .first()
        .map(|font| font.id.clone())
        .unwrap_or_else(|| preferred.to_string())
}

/// 扫描系统字体目录，把 .ttf / .ttc / .otf / .otc 全部列进下拉框。
/// .fon 等位图字体 egui 无法解析，不列入；显示名按字母排序，默认字体置顶。
fn enumerate_system_fonts() -> Vec<SystemFont> {
    #[cfg(windows)]
    {
        let dir = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:/Windows"))
            .join("Fonts");
        let preferred = if is_chinese_windows() { "msyh" } else { "segoeui" };
        let mut fonts: Vec<SystemFont> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_file() {
                    return None;
                }
                let extension = path.extension()?.to_str()?.to_ascii_lowercase();
                if !matches!(extension.as_str(), "ttf" | "ttc" | "otf" | "otc") {
                    return None;
                }
                let id = path.file_stem()?.to_str()?.to_string();
                if id.is_empty() {
                    return None;
                }
                // name 表不可读（少数损坏 / 非标准字体）时退回文件名。
                let label = read_font_names(&path)
                    .map(|(family, subfamily)| font_label(&family, &subfamily))
                    .filter(|label| !label.is_empty())
                    .unwrap_or_else(|| id.clone());
                Some(SystemFont { id, label, path })
            })
            .collect();
        fonts.sort_by(|a, b| {
            a.label
                .to_ascii_lowercase()
                .cmp(&b.label.to_ascii_lowercase())
                .then_with(|| a.id.to_ascii_lowercase().cmp(&b.id.to_ascii_lowercase()))
        });
        fonts.dedup_by(|a, b| a.id.eq_ignore_ascii_case(&b.id));
        // 极少数不同文件可能有同名 Family；附加文件名后缀保证每项可选、可辨认。
        let mut seen: HashSet<String> = HashSet::new();
        for font in &mut fonts {
            if !seen.insert(font.label.to_ascii_lowercase()) {
                font.label = format!("{} ({})", font.label, font.id);
            }
        }
        if let Some(index) = fonts
            .iter()
            .position(|font| font.id.eq_ignore_ascii_case(preferred))
        {
            let font = fonts.remove(index);
            fonts.insert(0, font);
        }
        fonts
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// 名称归一化：忽略大小写、空格与常见分隔符，让 `Font=Microsoft YaHei`
/// 与 `--font="segoe ui"` 也能匹配到下拉框里的完整字体名。
fn normalize_font_name(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_whitespace() && !matches!(ch, '-' | '_' | '(' | ')' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// 把配置值 / 命令行值解析成字体 ID。兼容旧版短 ID、内置字体 ID 与编号，
/// 也接受完整字体名或文件名片段；解析不了返回 None，由调用方使用默认字体。
fn resolve_font_id(value: &str) -> Option<String> {
    let requested = value.trim();
    if requested.is_empty() {
        return None;
    }
    let lower = requested.to_ascii_lowercase();
    // 旧版内置字体与旧编号：统一迁移到按系统决定的默认字体。
    if lower == "noto-sans-sc-w325"
        || lower == "w325"
        || lower == "noto"
        || requested.parse::<usize>().is_ok()
    {
        return Some(default_font_id());
    }
    let alias: &str = match lower.as_str() {
        "dengxian" => "deng",
        "kaiti" => "simkai",
        "fangsong" => "simfang",
        "microsoft yahei" | "微软雅黑" => "msyh",
        "segoe ui" => "segoeui",
        other => other,
    };
    if let Some(font) = system_fonts()
        .iter()
        .find(|font| font.id.eq_ignore_ascii_case(alias))
    {
        return Some(font.id.clone());
    }
    let normalized = normalize_font_name(alias);
    if !normalized.is_empty() {
        if let Some(font) = system_fonts()
            .iter()
            .find(|font| normalize_font_name(&font.label) == normalized)
        {
            return Some(font.id.clone());
        }
        if let Some(font) = system_fonts()
            .iter()
            .find(|font| normalize_font_name(&font.label).contains(&normalized))
        {
            return Some(font.id.clone());
        }
    }
    system_fonts()
        .iter()
        .find(|font| font.id.to_ascii_lowercase().contains(alias))
        .map(|font| font.id.clone())
}

fn push_font_path(paths: &mut Vec<PathBuf>, wanted: &str) {
    if let Some(font) = system_fonts()
        .iter()
        .find(|font| font.id.eq_ignore_ascii_case(wanted))
    {
        if !paths.iter().any(|path| path == &font.path) {
            paths.push(font.path.clone());
        }
    }
}

/// 按优先级排好的字体文件：选中的排最前，后面是默认字体与常见兜底字体。
/// `install_chinese_font` 会把前几个可用字体一起装进字体族，形成字形回退链
/// （例如英文系统用 Segoe UI 显示中文界面时，由系统中的中文字体补字形）。
fn font_candidates_for(id: &str) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = Vec::new();
    push_font_path(&mut paths, id);
    push_font_path(&mut paths, if is_chinese_windows() { "msyh" } else { "segoeui" });
    for fallback in ["msyh", "segoeui", "simsun", "arial", "tahoma"] {
        push_font_path(&mut paths, fallback);
    }
    for font in system_fonts().iter().take(4) {
        if !paths.iter().any(|path| path == &font.path) {
            paths.push(font.path.clone());
        }
    }
    paths
}

/// 当前界面语言，启动时由 `[System]` 初始化。0 = English，见 `Language::code`。
static UI_LANGUAGE: AtomicU8 = AtomicU8::new(0);

fn current_language() -> Language {
    Language::from_code(UI_LANGUAGE.load(Ordering::Relaxed))
}

/// `tr()` / `tf!` 仍按二元文案分派：中文用中文，其余暂用英文。
fn is_chinese() -> bool {
    current_language() == Language::Chinese
}

fn set_language(language: Language) {
    UI_LANGUAGE.store(language.code(), Ordering::Relaxed);
}

/// 取一条界面文案。所有界面文字都通过这里按当前语言选择。
fn tr(en: &'static str, zh: &'static str) -> &'static str {
    if is_chinese() {
        zh
    } else {
        en
    }
}

/// 快速过滤用的检索键：「小写文件名 + '\0' + 拼音首字母 / ASCII 字母数字串」。
/// 一次 `contains` 同时满足「只包含输入字符」与「按中文拼音首字母过滤」；
/// '\0' 不会出现在用户输入里，所以匹配不会跨越两段。标点、空格等分隔符在
/// 第二段跳过，让首字母保持连续（"新建 文件夹" → xjwjj）。
/// 该串随行缓存一起生成，Win32 字符转换只在目录刷新时发生，不落每帧热路径。
fn filter_search_key(name: &str) -> String {
    let mut key = name.to_lowercase();
    key.push('\0');
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            key.push(ch.to_ascii_lowercase());
        } else if let Some(initial) = windows_api::pinyin_initial(ch) {
            key.push(char::from(initial.to_ascii_lowercase()));
        }
    }
    key
}

/// `query` 由调用方统一转小写；空串表示不过滤（显示全部）。
fn filter_matches(search_key: &str, query: &str) -> bool {
    query.is_empty() || search_key.contains(query)
}

fn filter_edit_id() -> egui::Id {
    egui::Id::new("quick_filter_edit")
}

/// 默认收藏项的名字随界面语言切换；用户自己起的名字保持原样。
fn favorite_label_for(label: &str, language: Language) -> String {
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

#[cfg(windows)]
mod windows_api {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(root_path: *const u16) -> u32;
        fn GetDiskFreeSpaceExW(
            root_path: *const u16,
            free_bytes_available: *mut u64,
            total_number_of_bytes: *mut u64,
            total_number_of_free_bytes: *mut u64,
        ) -> i32;
        fn WideCharToMultiByte(
            code_page: u32,
            flags: u32,
            wide_char_str: *const u16,
            wide_char_str_len: i32,
            multi_byte_str: *mut u8,
            multi_byte_str_len: i32,
            default_char: *const u8,
            used_default_char: *mut i32,
        ) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(virtual_key: i32) -> i16;
        fn GetKeyState(virtual_key: i32) -> i16;
    }

    /// 直接读取物理按键是否按下。egui 的 Key 事件在 Windows 上不一定带对
    /// 修饰键状态（且 Ctrl+C/Ctrl+V 会被 egui 拦截转成内部事件），
    /// 因此 Shift/Ctrl 状态在这里直接查询。
    pub fn key_down(virtual_key: i32) -> bool {
        unsafe {
            let async_state = GetAsyncKeyState(virtual_key) as u16 & 0x8000 != 0;
            let sync_state = GetKeyState(virtual_key) as u16 & 0x8000 != 0;
            async_state || sync_state
        }
    }

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn logical_drives() -> Vec<String> {
        let mask = unsafe { GetLogicalDrives() };
        (0..26)
            .filter(|index| mask & (1u32 << index) != 0)
            .map(|index| format!("{}:\\", (b'A' + index as u8) as char))
            .collect()
    }

    pub fn drive_type(path: &str) -> u32 {
        unsafe { GetDriveTypeW(to_wide(path).as_ptr()) }
    }

    pub fn disk_usage(path: &str) -> Option<(u64, u64)> {
        let mut free_available = 0u64;
        let mut total = 0u64;
        let mut free_total = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                to_wide(path).as_ptr(),
                &mut free_available,
                &mut total,
                &mut free_total,
            )
        };
        if ok != 0 && total > 0 {
            Some((free_available, total))
        } else {
            None
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KnownFolderId {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    /// FOLDERID_Desktop：桌面可能被重定向到 OneDrive 或其它盘，
    /// 不能简单用 USERPROFILE\Desktop。
    const FOLDERID_DESKTOP: KnownFolderId = KnownFolderId {
        data1: 0xB4BF_CC3A,
        data2: 0xDB2C,
        data3: 0x424C,
        data4: [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41],
    };

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            folder_id: *const KnownFolderId,
            flags: u32,
            token: *mut c_void,
            path: *mut *mut u16,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(ptr: *mut c_void);
    }

    /// 取系统登记的桌面路径（含重定向 / OneDrive），失败时返回 None。
    pub fn desktop_folder() -> Option<PathBuf> {
        let mut wide: *mut u16 = std::ptr::null_mut();
        let hr = unsafe {
            SHGetKnownFolderPath(
                &FOLDERID_DESKTOP,
                0,
                std::ptr::null_mut(),
                &mut wide,
            )
        };
        if hr != 0 || wide.is_null() {
            return None;
        }
        let mut len = 0usize;
        while unsafe { *wide.add(len) } != 0 {
            len += 1;
        }
        let slice = unsafe { std::slice::from_raw_parts(wide, len) };
        let path = PathBuf::from(OsString::from_wide(slice));
        unsafe { CoTaskMemFree(wide as *mut c_void) };
        Some(path)
    }

    /// 汉字 → 拼音首字母（A-Z）。用 Win32 把字符转成 GBK(CP936)，再按
    /// GB2312 一级字库「按拼音排序」的区位码区间查表，避免引入拼音库或维护
    /// 几千字的映射表。非汉字、二级字库（按部首排序）、无法转换的字符返回 None。
    /// 边界为 A..Z 各组首字（无 I / U / V 开头的拼音），末位是「座」之后的哨兵。
    pub fn pinyin_initial(ch: char) -> Option<u8> {
        const BOUNDS: [i32; 24] = [
            1601, 1637, 1833, 2078, 2274, 2302, 2433, 2594, 2787, 3106, 3212, 3472,
            3635, 3722, 3730, 3858, 4027, 4086, 4390, 4558, 4684, 4925, 5249, 5600,
        ];
        const LETTERS: &[u8; 23] = b"ABCDEFGHJKLMNOPQRSTWXYZ";
        let codepoint = ch as u32;
        if codepoint < 0x80 || codepoint > 0xFFFF {
            return None;
        }
        let wide = [codepoint as u16];
        let mut bytes = [0u8; 2];
        let written = unsafe {
            WideCharToMultiByte(
                936,
                0,
                wide.as_ptr(),
                1,
                bytes.as_mut_ptr(),
                2,
                std::ptr::null(),
                std::ptr::null_mut(),
            )
        };
        if written != 2 || bytes[0] < 0xB0 || bytes[0] > 0xD7 || bytes[1] < 0xA1 {
            return None;
        }
        // 区位码 = (高位字节 - 0xA0) * 100 + (低位字节 - 0xA0)
        let area = (bytes[0] as i32 - 0xA0) * 100 + (bytes[1] as i32 - 0xA0);
        for i in 0..LETTERS.len() {
            if area >= BOUNDS[i] && area < BOUNDS[i + 1] {
                return Some(LETTERS[i]);
            }
        }
        None
    }
}

#[cfg(not(windows))]
mod windows_api {
    pub fn key_down(_virtual_key: i32) -> bool {
        false
    }

    pub fn pinyin_initial(_ch: char) -> Option<u8> {
        None
    }
}

#[cfg(windows)]
mod windows_shell {
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_cmd: i32,
        ) -> *mut c_void;
    }

    pub fn open_with_default(path: &Path) -> io::Result<()> {
        let operation: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        let file: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                operation.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        let code = result as isize;
        if code <= 32 {
            Err(io::Error::from_raw_os_error(code as i32))
        } else {
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod windows_shell {
    use std::io;
    use std::path::Path;

    pub fn open_with_default(_path: &Path) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, crate::tr("Windows only", "仅 Windows 支持")))
    }
}

/// Windows 文件操作：回收站删除 / 彻底删除 / 剪贴板复制粘贴（CF_HDROP）。
/// 剪贴板使用标准 HDROP 格式，可以与系统资源管理器互相复制粘贴。
#[cfg(windows)]
mod windows_fileops {
    use std::ffi::{c_void, OsString};
    use std::mem::size_of;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;

    const FO_DELETE: u32 = 3;
    const FOF_ALLOWUNDO: u16 = 0x0040;
    const FOF_NOCONFIRMATION: u16 = 0x0010;
    const CF_HDROP: u32 = 15;
    const GMEM_MOVEABLE: u32 = 0x0002;
    const DROPEFFECT_COPY: u32 = 1;
    const DROPEFFECT_MOVE: u32 = 2;

    #[repr(C)]
    struct ShFileOpStructW {
        hwnd: *mut c_void,
        w_func: u32,
        from: *const u16,
        to: *const u16,
        flags: u16,
        any_operations_aborted: i32,
        name_mappings: *mut c_void,
        progress_title: *const u16,
    }

    #[repr(C)]
    struct DropFiles {
        file_offset: u32,
        point: [i32; 2],
        non_client: i32,
        wide: i32,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHFileOperationW(operation: *mut ShFileOpStructW) -> i32;
        fn DragQueryFileW(handle: *mut c_void, index: u32, dest: *mut u16, chars: u32) -> u32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
    }

    fn paths_to_wide(paths: &[PathBuf]) -> Vec<u16> {
        let mut wide = Vec::new();
        for path in paths {
            wide.extend(path.as_os_str().encode_wide());
            wide.push(0);
        }
        wide.push(0);
        wide
    }

    /// 删除文件。to_recycle_bin = true 时移入回收站；false 时彻底删除。
    /// 两种情况都不弹系统对话框，确认交互由程序自己的确认框负责。
    pub fn delete(paths: &[PathBuf], to_recycle_bin: bool) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        let from = paths_to_wide(paths);
        let mut operation = ShFileOpStructW {
            hwnd: std::ptr::null_mut(),
            w_func: FO_DELETE,
            from: from.as_ptr(),
            to: std::ptr::null(),
            flags: if to_recycle_bin {
                FOF_ALLOWUNDO | FOF_NOCONFIRMATION
            } else {
                FOF_NOCONFIRMATION
            },
            any_operations_aborted: 0,
            name_mappings: std::ptr::null_mut(),
            progress_title: std::ptr::null(),
        };
        let code = unsafe { SHFileOperationW(&mut operation) };
        if code != 0 {
            return Err(crate::tf!("Error code {}", "错误码 {}", code));
        }
        if operation.any_operations_aborted != 0 {
            return Err(crate::tr("The operation was canceled", "操作已被取消").to_string());
        }
        Ok(())
    }

    /// 把一组文件写入剪贴板（CF_HDROP + Preferred DropEffect）。
    /// cut=true 标记为移动（Ctrl+X），false 为复制（Ctrl+C）；资源管理器
    /// 会读取该标记决定粘贴时执行移动还是复制。
    pub fn copy_to_clipboard(paths: &[PathBuf], cut: bool) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
            return Err(crate::tr("Could not open the clipboard", "无法打开剪贴板").to_string());
        }
        let result = unsafe {
            if EmptyClipboard() == 0 {
                Err(crate::tr("Could not clear the clipboard", "清空剪贴板失败").to_string())
            } else {
                let data = paths_to_wide(paths);
                let header_size = size_of::<DropFiles>();
                let data_bytes = data.len() * 2;
                let handle = GlobalAlloc(GMEM_MOVEABLE, header_size + data_bytes);
                if handle.is_null() {
                    Err(crate::tr("Memory allocation failed", "内存分配失败").to_string())
                } else {
                    let ptr = GlobalLock(handle) as *mut u8;
                    if ptr.is_null() {
                        Err(crate::tr("Memory lock failed", "内存锁定失败").to_string())
                    } else {
                        let header = DropFiles {
                            file_offset: header_size as u32,
                            point: [0, 0],
                            non_client: 0,
                            wide: 1,
                        };
                        std::ptr::copy_nonoverlapping(
                            &header as *const DropFiles as *const u8,
                            ptr,
                            header_size,
                        );
                        let data_ptr = data.as_ptr() as *const u8;
                        std::ptr::copy_nonoverlapping(
                            data_ptr,
                            ptr.add(header_size),
                            data_bytes,
                        );
                        GlobalUnlock(handle);
                        // 成功后剪贴板接管内存，无需也不能再释放。
                        if SetClipboardData(CF_HDROP, handle).is_null() {
                            Err(crate::tr("Could not write to the clipboard", "写入剪贴板失败").to_string())
                        } else {
                            // 标记操作类型，让资源管理器粘贴时决定复制还是移动。
                            let format_name: Vec<u16> =
                                "Preferred DropEffect\0".encode_utf16().collect();
                            let format = RegisterClipboardFormatW(format_name.as_ptr());
                            if format != 0 {
                                let effect = GlobalAlloc(GMEM_MOVEABLE, 4);
                                if !effect.is_null() {
                                    let effect_ptr = GlobalLock(effect) as *mut u32;
                                    if !effect_ptr.is_null() {
                                        *effect_ptr = if cut {
                                            DROPEFFECT_MOVE
                                        } else {
                                            DROPEFFECT_COPY
                                        };
                                        GlobalUnlock(effect);
                                        SetClipboardData(format, effect);
                                    }
                                }
                            }
                            Ok(())
                        }
                    }
                }
            }
        };
        unsafe {
            CloseClipboard();
        }
        result
    }

    /// 读取剪贴板中的文件列表（与资源管理器互通）。
    pub fn clipboard_files() -> Vec<PathBuf> {
        let mut files = Vec::new();
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return files;
            }
            let handle = GetClipboardData(CF_HDROP);
            if !handle.is_null() {
                let count = DragQueryFileW(handle, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
                for index in 0..count {
                    let chars = DragQueryFileW(handle, index, std::ptr::null_mut(), 0);
                    if chars == 0 {
                        continue;
                    }
                    let mut buffer = vec![0u16; chars as usize + 1];
                    DragQueryFileW(handle, index, buffer.as_mut_ptr(), buffer.len() as u32);
                    let name = OsString::from_wide(&buffer[..chars as usize]);
                    files.push(PathBuf::from(name));
                }
            }
            CloseClipboard();
        }
        files
    }

    /// 剪贴板是否声明为"剪切/移动"。其它程序写入的普通 CF_HDROP
    /// 若没有 Preferred DropEffect 格式，按复制处理。
    pub fn clipboard_is_move() -> bool {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return false;
            }
            let format_name: Vec<u16> =
                "Preferred DropEffect\0".encode_utf16().collect();
            let format = RegisterClipboardFormatW(format_name.as_ptr());
            let mut is_move = false;
            if format != 0 {
                let handle = GetClipboardData(format);
                if !handle.is_null() {
                    let ptr = GlobalLock(handle) as *const u32;
                    if !ptr.is_null() {
                        is_move = (*ptr & DROPEFFECT_MOVE) != 0;
                        GlobalUnlock(handle);
                    }
                }
            }
            CloseClipboard();
            is_move
        }
    }

    /// 清空剪贴板。移动粘贴完成后调用：与 Windows 一致，一次剪切只能粘贴一次。
    pub fn clear_clipboard() {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                EmptyClipboard();
                CloseClipboard();
            }
        }
    }
}

#[cfg(not(windows))]
mod windows_fileops {
    use std::path::PathBuf;

    pub fn delete(_paths: &[PathBuf], _to_recycle_bin: bool) -> Result<(), String> {
        Err(crate::tr("Windows only", "仅 Windows 支持").to_string())
    }

    pub fn copy_to_clipboard(_paths: &[PathBuf], _cut: bool) -> Result<(), String> {
        Err(crate::tr("Windows only", "仅 Windows 支持").to_string())
    }

    pub fn clipboard_files() -> Vec<PathBuf> {
        Vec::new()
    }

    pub fn clipboard_is_move() -> bool {
        false
    }

    pub fn clear_clipboard() {}
}

#[cfg(windows)]
mod windows_menu {
    use std::ffi::{c_char, c_void};
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};

    const BHID_SFUIOBJECT: Guid = Guid {
        data1: 0x3981_e225,
        data2: 0xf559,
        data3: 0x11d3,
        data4: [0x8e, 0x3a, 0x00, 0xc0, 0x4f, 0x68, 0x37, 0xd5],
    };
    const IID_ISHELLITEM: Guid = Guid {
        data1: 0x4382_6d1e,
        data2: 0xe718,
        data3: 0x42ee,
        data4: [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
    };
    const IID_ICONTEXTMENU: Guid = Guid {
        data1: 0x0002_14e4,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_ICONTEXTMENU2: Guid = Guid {
        data1: 0x0002_14f4,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_ICONTEXTMENU3: Guid = Guid {
        data1: 0xbcfc_e0a0,
        data2: 0xec17,
        data3: 0x11d0,
        data4: [0x8d, 0x10, 0x00, 0xa0, 0xc9, 0x0f, 0x27, 0x19],
    };

    const WM_INITMENUPOPUP: u32 = 0x0117;
    const WM_MENUCHAR: u32 = 0x0120;
    const WM_DRAWITEM: u32 = 0x002b;
    const WM_MEASUREITEM: u32 = 0x002c;
    const TPM_RETURNCMD: u32 = 0x0100;
    const TPM_RIGHTBUTTON: u32 = 0x0002;
    const GCS_VERBW: u32 = 0x0004;
    const CMIC_MASK_UNICODE: u32 = 0x00004000;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct CminvokeCommandInfo {
        cb_size: u32,
        f_mask: u32,
        hwnd: *mut c_void,
        lp_verb: *const c_char,
        lp_parameters: *const c_char,
        lp_directory: *const c_char,
        n_show: i32,
    }

    #[repr(C)]
    struct CminvokeCommandInfoEx {
        cb_size: u32,
        f_mask: u32,
        hwnd: *mut c_void,
        lp_verb: *const c_char,
        lp_parameters: *const c_char,
        lp_directory: *const c_char,
        n_show: i32,
        lp_verb_w: *const u16,
        lp_parameters_w: *const u16,
        lp_directory_w: *const u16,
        lp_title: *const c_char,
        lp_title_w: *const u16,
        pt_invoke_x: i32,
        pt_invoke_y: i32,
    }

    #[repr(C)]
    struct IShellItemVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        bind_to_handler: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            *const Guid,
            *mut *mut c_void,
        ) -> i32,
        unused: [unsafe extern "system" fn(); 4],
    }

    #[repr(C)]
    struct IShellItemArrayVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        bind_to_handler: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            *const Guid,
            *mut *mut c_void,
        ) -> i32,
        unused: [unsafe extern "system" fn(); 6],
    }

    #[repr(C)]
    struct IContextMenuVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        query_context_menu:
            unsafe extern "system" fn(*mut c_void, isize, u32, u32, u32, u32) -> i32,
        invoke_command: unsafe extern "system" fn(*mut c_void, *const CminvokeCommandInfo) -> i32,
        get_command_string:
            unsafe extern "system" fn(*mut c_void, u32, u32, *mut u32, *mut u8, u32) -> i32,
    }

    #[repr(C)]
    struct IContextMenu2Vtbl {
        base: IContextMenuVtbl,
        handle_menu_msg: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> i32,
    }

    #[repr(C)]
    struct IContextMenu3Vtbl {
        base: IContextMenuVtbl,
        handle_menu_msg: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> i32,
        handle_menu_msg2:
            unsafe extern "system" fn(*mut c_void, u32, usize, isize, *mut isize) -> i32,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHCreateItemFromParsingName(
            path: *const u16,
            bind_ctx: *mut c_void,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
        fn SHParseDisplayName(
            name: *const u16,
            bind_ctx: *mut c_void,
            pidl: *mut *mut c_void,
            attributes_in: u32,
            attributes_out: *mut u32,
        ) -> i32;
        fn SHCreateShellItemArrayFromIDLists(
            count: u32,
            pidls: *const *const c_void,
            array: *mut *mut c_void,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, co_init: u32) -> i32;
        fn CoUninitialize();
        fn CoTaskMemFree(ptr: *mut c_void);
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetActiveWindow() -> *mut c_void;
        fn GetForegroundWindow() -> *mut c_void;
        fn IsWindow(hwnd: *mut c_void) -> i32;
        fn CreatePopupMenu() -> isize;
        fn DestroyMenu(menu: isize) -> i32;
        fn TrackPopupMenuEx(
            menu: isize,
            flags: u32,
            x: i32,
            y: i32,
            hwnd: *mut c_void,
            params: *const c_void,
        ) -> i32;
        fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn ClientToScreen(hwnd: *mut c_void, point: *mut Point) -> i32;
    }

    type SubclassProc = unsafe extern "system" fn(
        *mut c_void,
        u32,
        usize,
        isize,
        usize,
        usize,
    ) -> isize;

    #[link(name = "comctl32")]
    extern "system" {
        fn SetWindowSubclass(
            hwnd: *mut c_void,
            proc: SubclassProc,
            id: usize,
            data: usize,
        ) -> i32;
        fn RemoveWindowSubclass(hwnd: *mut c_void, proc: SubclassProc, id: usize) -> i32;
        fn DefSubclassProc(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    struct MenuContext {
        cm2: *mut c_void,
        cm3: *mut c_void,
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: *mut c_void,
        msg: u32,
        wparam: usize,
        lparam: isize,
        _id: usize,
        data: usize,
    ) -> isize {
        let ctx = &*(data as *const MenuContext);
        if matches!(
            msg,
            WM_INITMENUPOPUP | WM_MENUCHAR | WM_DRAWITEM | WM_MEASUREITEM
        ) {
            if !ctx.cm3.is_null() {
                let vtbl = &**(ctx.cm3 as *const *const IContextMenu3Vtbl);
                let mut result: isize = 0;
                let hr = (vtbl.handle_menu_msg2)(ctx.cm3, msg, wparam, lparam, &mut result);
                if hr >= 0 {
                    return result;
                }
            } else if !ctx.cm2.is_null() {
                let vtbl = &**(ctx.cm2 as *const *const IContextMenu2Vtbl);
                let hr = (vtbl.handle_menu_msg)(ctx.cm2, msg, wparam, lparam);
                if hr >= 0 {
                    return 0;
                }
            }
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    fn hresult_message(hr: i32) -> String {
        format!("HRESULT 0x{:08X}", hr as u32)
    }

    /// 显示一组文件/文件夹的 Windows 原生右键菜单。
    /// 单个路径时等价于单项菜单；多个路径时用 IShellItemArray 组装，
    /// 让剪切 / 复制 / 删除等命令一次性作用于整个选中集合（与资源管理器一致）。
    pub fn show_multi(
        ctx: &egui::Context,
        paths: &[PathBuf],
        pos: egui::Pos2,
    ) -> Result<bool, String> {
        if paths.is_empty() {
            return Ok(false);
        }
        let active = unsafe { GetActiveWindow() };
        let foreground = unsafe { GetForegroundWindow() };
        let hwnd = if !foreground.is_null() && unsafe { IsWindow(foreground) } != 0 {
            foreground
        } else {
            active
        };
        if hwnd.is_null() {
            return Err(crate::tr("Could not get the window handle", "无法获取窗口句柄").to_string());
        }

        let com_hr = unsafe { CoInitializeEx(null_mut(), 0x02 | 0x04) };
        if com_hr < 0 {
            return Err(hresult_message(com_hr));
        }

        let result = if paths.len() == 1 {
            show_one(ctx, &paths[0], pos, hwnd)
        } else {
            show_array(ctx, paths, pos, hwnd)
        };
        unsafe { CoUninitialize() };
        result
    }

    /// 多项菜单：把每个路径转成绝对 PIDL，组成 IShellItemArray 后再取 IContextMenu。
    fn show_array(
        ctx: &egui::Context,
        paths: &[PathBuf],
        pos: egui::Pos2,
        hwnd: *mut c_void,
    ) -> Result<bool, String> {
        let mut pidls: Vec<*mut c_void> = Vec::with_capacity(paths.len());
        for path in paths {
            let wide: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let mut pidl: *mut c_void = null_mut();
            let mut attributes: u32 = 0;
            let hr = unsafe {
                SHParseDisplayName(wide.as_ptr(), null_mut(), &mut pidl, 0, &mut attributes)
            };
            if hr < 0 || pidl.is_null() {
                free_pidls(&pidls);
                return Err(hresult_message(hr));
            }
            pidls.push(pidl);
        }

        let mut array: *mut c_void = null_mut();
        let hr = unsafe {
            SHCreateShellItemArrayFromIDLists(
                pidls.len() as u32,
                pidls.as_ptr() as *const *const c_void,
                &mut array,
            )
        };
        // 数组已复制 PIDL，可以立即释放。
        free_pidls(&pidls);
        if hr < 0 || array.is_null() {
            return Err(hresult_message(hr));
        }

        let array_vtbl = unsafe { &**(array as *const *const IShellItemArrayVtbl) };
        let mut cm: *mut c_void = null_mut();
        let hr = unsafe {
            (array_vtbl.bind_to_handler)(
                array,
                null_mut(),
                &BHID_SFUIOBJECT,
                &IID_ICONTEXTMENU,
                &mut cm,
            )
        };
        if hr < 0 || cm.is_null() {
            unsafe { (array_vtbl.release)(array) };
            return Err(hresult_message(hr));
        }
        let result = run_popup_menu(ctx, cm, pos, hwnd);
        unsafe { (array_vtbl.release)(array) };
        result
    }

    fn free_pidls(pidls: &[*mut c_void]) {
        for pidl in pidls {
            unsafe { CoTaskMemFree(*pidl) };
        }
    }

    unsafe fn release_com(ptr: *mut c_void) {
        if !ptr.is_null() {
            let vtbl = &**(ptr as *const *const IContextMenuVtbl);
            (vtbl.release)(ptr);
        }
    }

    fn show_one(
        ctx: &egui::Context,
        path: &Path,
        pos: egui::Pos2,
        hwnd: *mut c_void,
    ) -> Result<bool, String> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut shell_item: *mut c_void = null_mut();
        let hr = unsafe {
            SHCreateItemFromParsingName(
                wide.as_ptr(),
                null_mut(),
                &IID_ISHELLITEM,
                &mut shell_item,
            )
        };
        if hr < 0 || shell_item.is_null() {
            return Err(hresult_message(hr));
        }

        let shell_vtbl = unsafe { &**(shell_item as *const *const IShellItemVtbl) };
        // 用 IShellItem::BindToHandler(BHID_SFUIObject) 获取 IContextMenu。
        // 这是单项目右键菜单的标准方式，得到的 IContextMenu 能正确执行 InvokeCommand。
        let mut cm: *mut c_void = null_mut();
        let hr = unsafe {
            (shell_vtbl.bind_to_handler)(
                shell_item,
                null_mut(),
                &BHID_SFUIOBJECT,
                &IID_ICONTEXTMENU,
                &mut cm,
            )
        };
        if hr < 0 || cm.is_null() {
            unsafe { (shell_vtbl.release)(shell_item) };
            return Err(hresult_message(hr));
        }

        let result = run_popup_menu(ctx, cm, pos, hwnd);
        unsafe { (shell_vtbl.release)(shell_item) };
        result
    }

    /// 弹出菜单并执行用户选择的命令。cm 的所有权交给本函数，由本函数负责释放。
    fn run_popup_menu(
        ctx: &egui::Context,
        cm: *mut c_void,
        pos: egui::Pos2,
        hwnd: *mut c_void,
    ) -> Result<bool, String> {
        let cm_vtbl = unsafe { &**(cm as *const *const IContextMenuVtbl) };
        let mut cm2: *mut c_void = null_mut();
        let mut cm3: *mut c_void = null_mut();
        unsafe {
            (cm_vtbl.query_interface)(cm, &IID_ICONTEXTMENU2, &mut cm2);
            (cm_vtbl.query_interface)(cm, &IID_ICONTEXTMENU3, &mut cm3);
        }

        let menu = unsafe { CreatePopupMenu() };
        if menu == 0 {
            unsafe {
                release_com(cm3);
                release_com(cm2);
                release_com(cm);
            }
            return Err(crate::tr("Could not create the menu", "创建菜单失败").to_string());
        }

        let first_cmd = 1u32;
        let hr = unsafe {
            (cm_vtbl.query_context_menu)(cm, menu, 0, first_cmd, 0x7fff, 0)
        };
        if hr < 0 {
            unsafe {
                DestroyMenu(menu);
                release_com(cm3);
                release_com(cm2);
                release_com(cm);
            }
            return Err(hresult_message(hr));
        }

        let mut origin = Point { x: 0, y: 0 };
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            GetClientRect(hwnd, &mut rect);
            ClientToScreen(hwnd, &mut origin);
        }
        let scale = ctx.pixels_per_point();
        let screen_x = origin.x + (pos.x * scale) as i32;
        let screen_y = origin.y + (pos.y * scale) as i32;

        let menu_ctx = MenuContext { cm2, cm3 };
        let subclassed = unsafe {
            SetWindowSubclass(
                hwnd,
                subclass_proc,
                1,
                &menu_ctx as *const MenuContext as usize,
            )
        };
        let command = unsafe {
            TrackPopupMenuEx(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                screen_x,
                screen_y,
                hwnd,
                null(),
            )
        };
        let mut invoked = false;
        let mut invoke_error: Option<String> = None;
        if command > 0 {
            let cmd = (command as u32) - first_cmd;
            // 取出菜单项对应的 Unicode verb（如 open / delete / rename / properties）。
            // 该 Shell 实现不接受整数或 ANSI verb，必须用 CMINVOKECOMMANDINFOEX + Unicode verb。
            let mut verb_buf_w = [0u16; 128];
            let mut reserved: u32 = 0;
            let gcs_w_hr = unsafe {
                (cm_vtbl.get_command_string)(
                    cm,
                    cmd,
                    GCS_VERBW,
                    &mut reserved,
                    verb_buf_w.as_mut_ptr() as *mut u8,
                    verb_buf_w.len() as u32,
                )
            };
            let verb_len = verb_buf_w
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(verb_buf_w.len());

            let mut hr = -1i32;
            if gcs_w_hr >= 0 && verb_len > 0 {
                let info_ex = CminvokeCommandInfoEx {
                    cb_size: size_of::<CminvokeCommandInfoEx>() as u32,
                    f_mask: CMIC_MASK_UNICODE,
                    hwnd,
                    lp_verb: cmd as usize as *const c_char,
                    lp_parameters: null(),
                    lp_directory: null(),
                    n_show: 1,
                    lp_verb_w: verb_buf_w.as_ptr(),
                    lp_parameters_w: null(),
                    lp_directory_w: null(),
                    lp_title: null(),
                    lp_title_w: null(),
                    pt_invoke_x: 0,
                    pt_invoke_y: 0,
                };
                hr = unsafe {
                    (cm_vtbl.invoke_command)(
                        cm,
                        &info_ex as *const CminvokeCommandInfoEx as *const CminvokeCommandInfo,
                    )
                };
            }
            if hr < 0 {
                invoke_error = Some(hresult_message(hr));
            } else {
                invoked = true;
            }
        }

        if subclassed != 0 {
            unsafe { RemoveWindowSubclass(hwnd, subclass_proc, 1) };
        }
        unsafe { DestroyMenu(menu) };

        unsafe {
            release_com(menu_ctx.cm3);
            release_com(menu_ctx.cm2);
            release_com(cm);
        }
        match invoke_error {
            Some(error) => Err(error),
            None => Ok(invoked),
        }
    }
}

#[cfg(not(windows))]
mod windows_menu {
    use std::path::PathBuf;

    pub fn show_multi(
        _ctx: &egui::Context,
        _paths: &[PathBuf],
        _pos: egui::Pos2,
    ) -> Result<bool, String> {
        Ok(false)
    }
}

#[cfg(windows)]
mod windows_icons {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    const SHGFI_ICON: u32 = 0x0000_0100;
    const SHGFI_SMALLICON: u32 = 0x0000_0001;

    #[repr(C)]
    struct IconInfo {
        f_icon: i32,
        x_hotspot: u32,
        y_hotspot: u32,
        hbm_mask: isize,
        hbm_color: isize,
    }

    #[repr(C)]
    struct Bitmap {
        bm_type: i32,
        bm_width: i32,
        bm_height: i32,
        bm_width_bytes: i32,
        bm_planes: u16,
        bm_bits_pixel: u16,
        bm_bits: *mut c_void,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct ShellFileInfoW {
        h_icon: isize,
        i_icon: i32,
        dw_attributes: u32,
        sz_display_name: [u16; 260],
        sz_type_name: [u16; 80],
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetFileInfoW(
            path: *const u16,
            attributes: u32,
            info: *mut ShellFileInfoW,
            size: u32,
            flags: u32,
        ) -> isize;
    }

    #[link(name = "user32")]
    extern "system" {
        fn DestroyIcon(icon: isize) -> i32;
        fn GetIconInfo(icon: isize, info: *mut IconInfo) -> i32;
        fn GetDC(window: isize) -> isize;
        fn ReleaseDC(window: isize, dc: isize) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn GetObjectW(object: isize, size: i32, out: *mut c_void) -> i32;
        fn GetDIBits(
            dc: isize,
            bitmap: isize,
            start: u32,
            count: u32,
            bits: *mut c_void,
            info: *mut BitmapInfoHeader,
            usage: u32,
        ) -> i32;
        fn DeleteObject(object: isize) -> i32;
    }

    pub fn icon_rgba(path: &Path) -> Option<(Vec<u8>, usize, usize)> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut shell_info: ShellFileInfoW = unsafe { std::mem::zeroed() };
        let result = unsafe {
            SHGetFileInfoW(
                wide.as_ptr(),
                0,
                &mut shell_info,
                std::mem::size_of::<ShellFileInfoW>() as u32,
                SHGFI_ICON | SHGFI_SMALLICON,
            )
        };
        if result == 0 || shell_info.h_icon == 0 {
            return None;
        }

        let icon = shell_info.h_icon;
        let mut icon_info: IconInfo = unsafe { std::mem::zeroed() };
        if unsafe { GetIconInfo(icon, &mut icon_info) } == 0 {
            unsafe {
                DestroyIcon(icon);
            }
            return None;
        }

        let mut bitmap: Bitmap = unsafe { std::mem::zeroed() };
        let got = unsafe {
            GetObjectW(
                icon_info.hbm_color,
                std::mem::size_of::<Bitmap>() as i32,
                &mut bitmap as *mut Bitmap as *mut c_void,
            )
        };
        if got == 0 || icon_info.hbm_color == 0 || bitmap.bm_width <= 0 || bitmap.bm_height <= 0 {
            unsafe {
                if icon_info.hbm_mask != 0 {
                    DeleteObject(icon_info.hbm_mask);
                }
                if icon_info.hbm_color != 0 {
                    DeleteObject(icon_info.hbm_color);
                }
                DestroyIcon(icon);
            }
            return None;
        }

        let width = bitmap.bm_width as usize;
        let height = bitmap.bm_height as usize;
        let mut header: BitmapInfoHeader = unsafe { std::mem::zeroed() };
        header.bi_size = std::mem::size_of::<BitmapInfoHeader>() as u32;
        header.bi_width = width as i32;
        header.bi_height = -(height as i32);
        header.bi_planes = 1;
        header.bi_bit_count = 32;
        header.bi_compression = 0;
        header.bi_size_image = (width * height * 4) as u32;

        let mut bgra = vec![0u8; width * height * 4];
        let dc = unsafe { GetDC(0) };
        let copied = unsafe {
            GetDIBits(
                dc,
                icon_info.hbm_color,
                0,
                height as u32,
                bgra.as_mut_ptr() as *mut c_void,
                &mut header,
                0,
            )
        };
        unsafe {
            if dc != 0 {
                ReleaseDC(0, dc);
            }
            if icon_info.hbm_mask != 0 {
                DeleteObject(icon_info.hbm_mask);
            }
            if icon_info.hbm_color != 0 {
                DeleteObject(icon_info.hbm_color);
            }
            DestroyIcon(icon);
        }
        if copied == 0 {
            return None;
        }

        let mut rgba = vec![0u8; width * height * 4];
        for index in 0..width * height {
            let source = index * 4;
            rgba[source] = bgra[source + 2];
            rgba[source + 1] = bgra[source + 1];
            rgba[source + 2] = bgra[source];
            rgba[source + 3] = bgra[source + 3];
        }
        Some((rgba, width, height))
    }
}

#[cfg(not(windows))]
mod windows_icons {
    use std::path::Path;

    pub fn icon_rgba(_path: &Path) -> Option<(Vec<u8>, usize, usize)> {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaneLayout {
    Horizontal,
    Vertical,
}

#[derive(Clone)]
struct DriveInfo {
    name: String,
    total: u64,
    free: u64,
    kind: &'static str,
}

struct FileEntry {
    name: String,
    path: PathBuf,
    is_dir: bool,
    size: u64,
    modified: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortColumn {
    Name,
    Size,
    Modified,
}

/// 一行的三段排版结果。Galley 可跨帧复用，绘制时用 override 颜色覆盖，
/// 避免每帧为每个单元格重新排版（在大目录下这曾是最大的临时内存开销）。
struct RowView {
    name: Arc<egui::Galley>,
    size: Arc<egui::Galley>,
    time: Arc<egui::Galley>,
    /// 快速过滤的检索键（原名 + 拼音首字母），随排版缓存一起生成。
    search_key: String,
}

struct RowCache {
    revision: u64,
    pixels_per_point: f32,
    /// 字号也纳入缓存键：字号变化时 Galley 必须重新排版。
    font_size: f32,
    rows: Vec<RowView>,
    name_width: f32,
    size_width: f32,
    time_width: f32,
}

/// 一个标签的内容来源。平时是磁盘上的目录；当启动时发现配置里保存的路径
/// 已经不存在，标签会退回「驱动器列表」这个虚拟视图，而不是显示一个空错误。
#[derive(Clone, Copy, PartialEq, Eq)]
enum TabSource {
    Directory,
    Drives,
}

struct Tab {
    title: String,
    /// 当前视图的来源；`Drives` 时 `path` 为空。
    source: TabSource,
    path: PathBuf,
    path_input: String,
    /// 路径栏是否处于输入框模式（false 时显示面包屑）。
    path_editing: bool,
    /// 切换到输入框模式的下一帧请求键盘焦点。
    path_edit_focus: bool,
    history: Vec<PathBuf>,
    history_index: usize,
    entries: Vec<FileEntry>,
    /// entries 变化计数，用于让排版缓存失效。
    revision: u64,
    /// 文件列表每行的排版结果，仅在目录内容/缩放变化时重建。
    row_cache: Option<RowCache>,
    sort: SortColumn,
    ascending: bool,
    /// 选中的条目下标（支持多选）。
    selected: BTreeSet<usize>,
    /// Shift 范围选择的锚点（最近一次普通点击/按下的条目下标）。
    selection_anchor: Option<usize>,
}

impl Tab {
    fn new(path: PathBuf) -> Self {
        let mut tab = Self {
            title: title_of(&path),
            source: TabSource::Directory,
            path: path.clone(),
            path_input: path.to_string_lossy().into_owned(),
            path_editing: false,
            path_edit_focus: false,
            history: vec![path],
            history_index: 0,
            entries: Vec::new(),
            revision: 0,
            row_cache: None,
            sort: SortColumn::Name,
            ascending: true,
            selected: BTreeSet::new(),
            selection_anchor: None,
        };
        let _ = tab.reload();
        tab
    }

    /// 「驱动器列表」标签：内容是驱动器清单，不绑定任何目录。
    fn drives() -> Self {
        let mut tab = Self {
            title: crate::tr("Drives", "驱动器").to_string(),
            source: TabSource::Drives,
            path: PathBuf::new(),
            path_input: String::new(),
            path_editing: false,
            path_edit_focus: false,
            history: Vec::new(),
            history_index: 0,
            entries: Vec::new(),
            revision: 0,
            row_cache: None,
            sort: SortColumn::Name,
            ascending: true,
            selected: BTreeSet::new(),
            selection_anchor: None,
        };
        let _ = tab.reload();
        tab
    }

    fn apply_path(&mut self, path: PathBuf) -> io::Result<()> {
        self.source = TabSource::Directory;
        self.path = path.clone();
        self.path_input = path.to_string_lossy().into_owned();
        // 跳转后回到面包屑显示。
        self.path_editing = false;
        self.path_edit_focus = false;
        self.title = title_of(&path);
        self.selected.clear();
        self.selection_anchor = None;
        self.reload()
    }

    fn reload(&mut self) -> io::Result<()> {
        // 驱动器列表：从系统枚举驱动器，按普通条目呈现，双击即进入对应盘符。
        if self.source == TabSource::Drives {
            self.entries = refresh_drives()
                .into_iter()
                .map(|drive| FileEntry {
                    name: drive.name.clone(),
                    path: PathBuf::from(&drive.name),
                    is_dir: true,
                    size: drive.total,
                    modified: 0,
                })
                .collect();
            self.sort_entries();
            return Ok(());
        }
        let mut entries = Vec::new();
        for item in fs::read_dir(&self.path)? {
            let item = match item {
                Ok(item) => item,
                Err(_) => continue,
            };
            let metadata = match item.metadata() {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            let is_dir = metadata.is_dir();
            // 是否展示隐藏 / 系统目录由 [System] 里的配置决定（默认不展示）；
            // 普通文件不受影响。
            if is_dir && !show_hidden_system() && should_hide_directory(&metadata) {
                continue;
            }
            entries.push(FileEntry {
                name: item.file_name().to_string_lossy().into_owned(),
                path: item.path(),
                is_dir,
                size: if metadata.is_dir() { 0 } else { metadata.len() },
                modified: system_time_secs(metadata.modified().ok()),
            });
        }
        self.entries = entries;
        self.sort_entries();
        Ok(())
    }

    fn navigate(&mut self, path: PathBuf) -> io::Result<()> {
        if !path.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                crate::tf!("Not a valid folder: {}", "不是有效文件夹：{}", path.display()),
            ));
        }
        if self.history.get(self.history_index) == Some(&path) {
            return Ok(());
        }
        self.history.truncate(self.history_index + 1);
        self.history.push(path.clone());
        self.history_index = self.history.len() - 1;
        self.apply_path(path)
    }

    fn back(&mut self) -> io::Result<()> {
        if self.history_index == 0 {
            return Ok(());
        }
        self.history_index -= 1;
        let path = self.history[self.history_index].clone();
        self.apply_path(path)
    }

    fn forward(&mut self) -> io::Result<()> {
        if self.history_index + 1 >= self.history.len() {
            return Ok(());
        }
        self.history_index += 1;
        let path = self.history[self.history_index].clone();
        self.apply_path(path)
    }

    fn go_up(&mut self) -> io::Result<()> {
        // 驱动器列表没有上一级。
        if self.source == TabSource::Drives {
            return Ok(());
        }
        let parent = self.path.parent().map(|path| path.to_path_buf());
        if let Some(parent) = parent {
            if !parent.as_os_str().is_empty() && parent != self.path {
                return self.navigate(parent);
            }
        }
        Ok(())
    }

    fn toggle_sort(&mut self, column: SortColumn) {
        if self.sort == column {
            self.ascending = !self.ascending;
        } else {
            self.sort = column;
            self.ascending = true;
        }
        self.sort_entries();
    }

    fn sort_entries(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        // 排序会改变下标：先按路径记下已选中项，排序后重新映射为新的下标，
        // 避免多选集合指向错误的条目。
        let selected_paths: HashSet<PathBuf> = self
            .selected
            .iter()
            .filter_map(|&index| self.entries.get(index))
            .map(|entry| entry.path.clone())
            .collect();
        self.entries.sort_by(|left, right| {
            if left.is_dir != right.is_dir {
                return right.is_dir.cmp(&left.is_dir);
            }
            let ordering = match self.sort {
                SortColumn::Name => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
                SortColumn::Size => left.size.cmp(&right.size),
                SortColumn::Modified => left.modified.cmp(&right.modified),
            };
            if self.ascending {
                ordering
            } else {
                ordering.reverse()
            }
        });
        self.selected = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| selected_paths.contains(&entry.path))
            .map(|(index, _)| index)
            .collect();
        let anchor_valid = self
            .selection_anchor
            .map_or(false, |anchor| self.selected.contains(&anchor));
        if !anchor_valid {
            self.selection_anchor = self.selected.iter().next().copied();
        }
    }

    /// 排版缓存：目录内容或缩放比例没变时，直接复用上一帧的 Galley。
    fn ensure_row_cache(&mut self, ui: &egui::Ui) {
        let pixels_per_point = ui.ctx().pixels_per_point();
        let font_size = egui::TextStyle::Button.resolve(ui.style()).size;
        if let Some(cache) = &self.row_cache {
            if cache.revision == self.revision
                && (cache.pixels_per_point - pixels_per_point).abs() < f32::EPSILON
                && (cache.font_size - font_size).abs() < f32::EPSILON
            {
                return;
            }
        }
        // 先把文本准备好，避免 ui.fonts 的闭包与 &mut self 冲突。
        let labels: Vec<(String, String, String)> = self
            .entries
            .iter()
            .map(|entry| {
                let size_label = if entry.is_dir {
                    crate::tr("Folder", "文件夹").to_string()
                } else {
                    format_bytes(entry.size)
                };
                (entry.name.clone(), size_label, format_time(entry.modified))
            })
            .collect();
        let font_id = egui::TextStyle::Button.resolve(ui.style());
        let rows = ui.fonts(|fonts| {
            labels
                .iter()
                .map(|(name, size, time)| RowView {
                    search_key: crate::filter_search_key(name),
                    name: fonts.layout_no_wrap(
                        name.clone(),
                        font_id.clone(),
                        egui::Color32::WHITE,
                    ),
                    size: fonts.layout_no_wrap(
                        size.clone(),
                        font_id.clone(),
                        egui::Color32::WHITE,
                    ),
                    time: fonts.layout_no_wrap(
                        time.clone(),
                        font_id.clone(),
                        egui::Color32::WHITE,
                    ),
                })
                .collect::<Vec<_>>()
        });
        let name_width = rows
            .iter()
            .map(|row| row.name.rect.width())
            .fold(0.0, f32::max)
            + 32.0;
        let size_width = rows
            .iter()
            .map(|row| row.size.rect.width())
            .fold(0.0, f32::max)
            + 16.0;
        let time_width = rows
            .iter()
            .map(|row| row.time.rect.width())
            .fold(0.0, f32::max)
            + 16.0;
        self.row_cache = Some(RowCache {
            revision: self.revision,
            pixels_per_point,
            font_size,
            rows,
            name_width,
            size_width,
            time_width,
        });
    }

    fn sort_label(&self, column: SortColumn, label: &str) -> String {
        if self.sort != column {
            return label.to_string();
        }
        if self.ascending {
            format!("{} ↑", label)
        } else {
            format!("{} ↓", label)
        }
    }
}

struct FilePane {
    tabs: Vec<Tab>,
    active: usize,
}

impl FilePane {
    fn new(path: PathBuf) -> Self {
        Self {
            tabs: vec![Tab::new(path)],
            active: 0,
        }
    }

    fn active_tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn active_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    fn drives() -> Self {
        Self {
            tabs: vec![Tab::drives()],
            active: 0,
        }
    }

    /// 用一组已建好的标签构造分栏（按配置文件恢复时用）。
    fn from_tabs(mut tabs: Vec<Tab>, active: usize) -> Self {
        if tabs.is_empty() {
            tabs.push(Tab::drives());
        }
        let active = active.min(tabs.len() - 1);
        Self { tabs, active }
    }

    /// 新建标签并继承当前标签的位置；当前是驱动器列表时新标签也是驱动器列表。
    fn new_tab_like_active(&mut self) {
        if self.active_tab().source == TabSource::Drives {
            self.tabs.push(Tab::drives());
        } else {
            let path = self.active_tab().path.clone();
            self.tabs.push(Tab::new(path));
        }
        self.active = self.tabs.len() - 1;
    }

    fn close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        } else if index < self.active {
            self.active -= 1;
        }
    }
}

enum IconResult {
    Ready {
        key: String,
        rgba: Vec<u8>,
        width: usize,
        height: usize,
    },
    Failed(String),
}

/// 拖拽落下后待用户确认的操作：源路径、目标目录、提示用的描述。
#[derive(Clone)]
struct PendingTransfer {
    sources: Vec<PathBuf>,
    dest_dir: PathBuf,
    /// 提示文字里的「“a.txt”」或「这 3 个项目」。
    describe: String,
}

/// 正在进行的拖拽：要搬走的路径，以及跟着光标走的悬浮标签文字。
#[derive(Clone)]
struct DragPayload {
    paths: Vec<PathBuf>,
    label: String,
    /// 拖拽从哪一栏开始，用来区分「拖回本栏空白处 = 取消」和「拖进本栏的子文件夹」。
    pane: usize,
}

/// 一栏里可以作为拖拽落点的区域。整栏是宽泛的默认落点（放到当前目录），
/// 文件夹行与地址栏的面包屑级别则更精确（放到那个子目录），命中时优先。
#[derive(Default)]
struct PaneDropZones {
    base: Option<(egui::Rect, PathBuf)>,
    inner: Vec<(egui::Rect, PathBuf)>,
}

/// 落点解析结果：目标目录、需要高亮的矩形、以及是否属于行/面包屑这类精确落点。
struct DropTarget {
    path: PathBuf,
    rect: egui::Rect,
    inner: bool,
}

/// 在松手位置找目标目录：文件夹行 / 面包屑级别优先于整栏；同栏内的精确落点
/// 也算有效（把文件拖进本栏的子文件夹），只有同栏空白处才是取消。
fn resolve_drop_target(
    zones: &[PaneDropZones],
    pos: egui::Pos2,
    source_pane: usize,
    payload: &DragPayload,
) -> Option<DropTarget> {
    for (index, zone) in zones.iter().enumerate() {
        let base_path = zone.base.as_ref().map(|(_, path)| path.as_path());
        // 倒序：后画的（更靠下的行）优先命中。
        for (rect, path) in zone.inner.iter().rev() {
            if !rect.contains(pos) {
                continue;
            }
            // 拖到自己身上、或拖进自己的子目录里都没有意义（transfer_paths 也会拒绝）。
            if payload.paths.iter().any(|source| path.starts_with(source)) {
                continue;
            }
            // 一栏的当前目录不用行/面包屑表达：那是"空白处"，同栏时按取消处理。
            if index == source_pane && Some(path.as_path()) == base_path {
                continue;
            }
            return Some(DropTarget {
                path: path.clone(),
                rect: *rect,
                inner: true,
            });
        }
        if index == source_pane {
            continue;
        }
        if let Some((rect, path)) = &zone.base {
            if rect.contains(pos) {
                return Some(DropTarget {
                    path: path.clone(),
                    rect: *rect,
                    inner: false,
                });
            }
        }
    }
    None
}

/// 面包屑 "…" 被点击后弹出的层级列表。
struct CrumbMenu {
    pane: usize,
    /// "…" 所占的矩形，点击它本身不算点击外部。
    anchor: egui::Rect,
    /// 弹出菜单左上角位置。
    pos: egui::Pos2,
    /// 被折叠的层级（由浅到深）。
    items: Vec<(String, PathBuf)>,
}

/// 界面配色：浅色 / 深色 / 铁锈三套，可在标题栏下方的工具栏里随时切换，
/// 默认值也可用 `--theme=light|dark|rust` / `RUFDIR_THEME` 指定。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Theme {
    Dark,
    Light,
    Rust,
}

impl Theme {
    fn visuals(self) -> egui::Visuals {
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
    fn label(self) -> &'static str {
        match self {
            Self::Dark => crate::tr("Dark", "深色"),
            Self::Light => crate::tr("Light", "浅色"),
            Self::Rust => crate::tr("Rust", "铁锈"),
        }
    }

    /// 配色的清单，顺序即菜单里的顺序。
    const ALL: [Theme; 3] = [Theme::Light, Theme::Dark, Theme::Rust];
}

/// 工具栏图标按钮的贴图：从 `resources/icons/<name>.svg` 读取并栅格化成 alpha 贴图。
/// 按屏幕上的实际像素尺寸生成、1:1 贴上，所以小字号下也清晰；贴图只含透明通道，
/// 颜色在绘制时染色，深色 / 浅色配色共用同一张。
fn ui_icon_texture(
    ctx: &egui::Context,
    cache: &mut HashMap<String, (u32, egui::TextureHandle)>,
    name: &str,
    px: u32,
) -> egui::TextureHandle {
    if let Some((cached_px, texture)) = cache.get(name) {
        if *cached_px == px {
            return texture.clone();
        }
    }
    let mask = svg_icon::rasterize(&load_icon_svg(name), px);
    let mut image = egui::ColorImage::new(
        [px as usize, px as usize],
        egui::Color32::TRANSPARENT,
    );
    for (pixel, alpha) in image.pixels.iter_mut().zip(mask) {
        *pixel = egui::Color32::from_white_alpha(alpha);
    }
    let texture = ctx.load_texture(
        format!("ui-icon:{name}:{px}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    cache.insert(name.to_string(), (px, texture.clone()));
    texture
}

/// 优先读磁盘上的 `resources/icons/<name>.svg`（改图后不必重新编译），
/// 找不到时退回编译期嵌入的副本。
fn load_icon_svg(name: &str) -> String {
    let file = format!("{name}.svg");
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("resources/icons"));
            dirs.push(dir.join("../../resources/icons"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("resources/icons"));
    }
    for dir in dirs {
        if let Ok(text) = std::fs::read_to_string(dir.join(&file)) {
            return text;
        }
    }
    match name {
        "bw" => include_str!("../resources/icons/bw.svg").to_string(),
        "left-right" => include_str!("../resources/icons/left-right.svg").to_string(),
        "up-down" => include_str!("../resources/icons/up-down.svg").to_string(),
        "add-panel" => include_str!("../resources/icons/add-panel.svg").to_string(),
        "remove-panel" => include_str!("../resources/icons/remove-panel.svg").to_string(),
        "refresh" => include_str!("../resources/icons/refresh.svg").to_string(),
        "folder" => include_str!("../resources/icons/folder.svg").to_string(),
        "drive" => include_str!("../resources/icons/drive.svg").to_string(),
        "sidebar" => include_str!("../resources/icons/sidebar.svg").to_string(),
        "favorites" => include_str!("../resources/icons/favorites.svg").to_string(),
        "setting" => include_str!("../resources/icons/setting.svg").to_string(),
        "about" => include_str!("../resources/icons/about.svg").to_string(),
        "star" => include_str!("../resources/icons/star.svg").to_string(),
        _ => String::new(),
    }
}

/// 让此后添加到 `ui` 的按钮「静止时无底色、无边框」，只有悬停/按下时才浮出。
///
/// egui 的 `Button` 会按 `style.interact(&response)` 取视觉：未交互时用
/// `widgets.inactive`，悬停时用 `widgets.hovered`，按下用 `widgets.active`。
/// 所以只要把 `inactive` 的底色与描边抹成透明，就得到"悬停才出现"的效果，
/// 而不必放弃 `Button` 自带的对齐、图标、点击区域与文字颜色。
fn hide_idle_button_frame(ui: &mut egui::Ui) {
    let widgets = &mut ui.style_mut().visuals.widgets;
    widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    widgets.inactive.bg_stroke = egui::Stroke::NONE;
}

/// 把一个按钮的响应往右平移自身的宽度，让随后弹出的菜单落在按钮右侧而不是正下方。
///
/// `popup_below_widget` 用 `rect.left_bottom()` 决定落点，所以只改 `rect` 就够；
/// `interact_rect` 保持原样，"点按钮关菜单 / 点别处关菜单"的判断不受影响。
fn anchor_to_the_right(response: &egui::Response, gap: f32) -> egui::Response {
    let mut anchor = response.clone();
    anchor.rect = anchor.rect.translate(egui::vec2(anchor.rect.width() + gap, 0.0));
    anchor
}

/// 方形图标按钮的边长：按钮文字行高加上下内边距，与 [`svg_icon_button`]
/// 实际绘制出来的方块一致。侧栏收起时按这个尺寸算宽度。
fn icon_button_side(ui: &egui::Ui) -> f32 {
    ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y
}

/// 只画图标的「装饰图标」：没有底色、边框，也不参与点击，用于标题文字前面。
/// 颜色跟标题字一样取 `strong_text_color`，看起来和后面的粗体字是一体的。
fn svg_icon_still(
    ui: &mut egui::Ui,
    cache: &mut HashMap<String, (u32, egui::TextureHandle)>,
    name: &str,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let px = (size * ui.ctx().pixels_per_point())
        .round()
        .clamp(8.0, 256.0) as u32;
    let texture = ui_icon_texture(ui.ctx(), cache, name, px);
    let tint = ui.visuals().strong_text_color();
    ui.painter().image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
}

/// 侧栏小标题：图标 + 粗体文字。
///
/// 图标与文字之间用比按钮间距更紧的 4px，读起来是一个整体；画完就把间距还原，
/// 后面紧跟的按钮（比如「驱动器」右侧的刷新）仍按原来的间距排。
fn sidebar_heading(
    ui: &mut egui::Ui,
    cache: &mut HashMap<String, (u32, egui::TextureHandle)>,
    icon: &str,
    text: &str,
) -> egui::Response {
    let previous = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 4.0;
    svg_icon_still(ui, cache, icon, 16.0);
    let response = ui.strong(text);
    ui.spacing_mut().item_spacing.x = previous;
    response
}

/// 方形图标按钮。默认只有图标本身——没有底色也没有边框，鼠标悬停时才浮出
/// 按钮底色与边框；`selected` 为真时保留选中底色，让"当前排列方式"这类互斥
/// 状态仍然看得见。
fn svg_icon_button(
    ui: &mut egui::Ui,
    cache: &mut HashMap<String, (u32, egui::TextureHandle)>,
    name: &str,
    selected: bool,
) -> egui::Response {
    let side = icon_button_side(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let interaction = ui.style().interact(&response);
    let tint = if selected {
        ui.visuals().selection.stroke.color
    } else {
        interaction.fg_stroke.color
    };
    // 悬停（含按下）才画底色与边框，静止时完全透明。
    let (fill, stroke) = if selected {
        let selection = ui.visuals().selection;
        (selection.bg_fill, selection.stroke)
    } else if response.hovered() {
        (interaction.weak_bg_fill, interaction.bg_stroke)
    } else {
        (egui::Color32::TRANSPARENT, egui::Stroke::NONE)
    };
    let inner = (side - 4.0).max(6.0);
    let px = (inner * ui.ctx().pixels_per_point()).round().clamp(8.0, 256.0) as u32;
    let texture = ui_icon_texture(ui.ctx(), cache, name, px);
    let painter = ui.painter();
    if fill != egui::Color32::TRANSPARENT || stroke != egui::Stroke::NONE {
        painter.rect(rect, interaction.rounding, fill, stroke);
    }
    painter.image(
        texture.id(),
        egui::Rect::from_center_size(rect.center(), Vec2::splat(inner)),
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
    response
}

/// 文件列表栏标签按钮的宽度上限：标题过长时用「…」截断，不再撑宽整行。
const TAB_MAX_WIDTH: f32 = 220.0;
/// 文件列表栏标签按钮的宽度下限：标题很短时也留出足够的点击区域。
const TAB_MIN_WIDTH: f32 = 96.0;
/// 标签行右侧给「双击新建标签」留的空白宽度。
const TAB_BAR_TAIL_GAP: f32 = 48.0;

/// 按分栏宽度与标签数量算出单个标签的宽度上限。
///
/// 上限先取 [`TAB_MAX_WIDTH`]，再按 "可用宽度均分给每个标签" 收紧，
/// 这样标签多的时候整行仍能放下、不会顶出分栏右边界；同时不低于
/// [`TAB_MIN_WIDTH`]，保证标签不会被压到点不中。
fn tab_width_limit(bar_width: f32, tab_count: usize) -> f32 {
    let share = (bar_width - TAB_BAR_TAIL_GAP) / tab_count.max(1) as f32;
    share.clamp(TAB_MIN_WIDTH, TAB_MAX_WIDTH)
}

/// 文件列表栏的标签按钮。
///
/// 视觉效果与 `ui.selectable_label` 一致（选中/悬停/按下时才画底色与边框），
/// 但宽度被限制在 [`TAB_MIN_WIDTH`] 与 `max_width` 之间：
/// 太短的标题不会缩成不好点的窄条，太长的标题用省略号截断而不是越拖越宽，
/// 被截断时悬停显示完整标题。
fn tab_label(
    ui: &mut egui::Ui,
    text: egui::RichText,
    full_title: &str,
    selected: bool,
    max_width: f32,
) -> egui::Response {
    let padding = ui.spacing().button_padding;
    let total_extra = Vec2::new(padding.x * 2.0, padding.y * 2.0);
    let max_width = max_width.max(TAB_MIN_WIDTH);
    let max_text_width = (max_width - total_extra.x).max(8.0);
    // 先用不限宽的方式量一下自然宽度，超过上限才重新排一份带省略号的。
    // 不能反过来用"截断结果是否正好占满"判断：省略号会让结果比上限窄一截。
    let natural = egui::WidgetText::from(text.clone()).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let truncated = natural.size().x > max_text_width;
    let galley = if truncated {
        egui::WidgetText::from(text).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            max_text_width,
            egui::TextStyle::Button,
        )
    } else {
        natural
    };
    let width = (galley.size().x + total_extra.x).clamp(TAB_MIN_WIDTH, max_width);
    let height = (galley.size().y + total_extra.y).max(ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, selected);
        if selected || response.hovered() || response.highlighted() || response.has_focus() {
            ui.painter().rect(
                rect.expand(visuals.expansion),
                visuals.rounding,
                visuals.weak_bg_fill,
                visuals.bg_stroke,
            );
        }
        // 文字左对齐、垂直居中，与 selectable_label 的观感保持一致。
        let text_pos = egui::pos2(
            rect.left() + padding.x,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, visuals.text_color());
    }
    if truncated {
        response.on_hover_text(full_title)
    } else {
        response
    }
}

/// 极简 SVG 栅格化：只实现本项目图标用到的子集——`<path d="...">` 里的
/// M/L/H/V/C/S/Q/T/Z（绝对与相对两种写法、科学计数法、可省略的命令字母），
/// 按 nonzero 填充规则光栅化，输出 size×size 的 alpha 掩码。
/// 不支持的指令（例如圆弧 A）会让该条 path 被整条跳过，避免画出错误图形。
mod svg_icon {
    type Point = (f32, f32);

    pub fn rasterize(svg: &str, size: u32) -> Vec<u8> {
        let mut fills: Vec<Vec<Vec<Point>>> = Vec::new();
        for data in path_data(svg) {
            let mut subpaths: Vec<Vec<Point>> = Vec::new();
            walk(&data, 1.0, 0.0, 0.0, &mut subpaths);
            if !subpaths.is_empty() {
                fills.push(subpaths);
            }
        }

        let mut alpha = vec![0u8; (size * size) as usize];
        if fills.is_empty() {
            return alpha;
        }

        // 按图形实际外框（而不是 viewBox）等比缩放并居中：各图标自带的留白不一样，
        // 按外框归一会让它们在按钮里看起来一样大。
        let mut bounds = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for path in &fills {
            for subpath in path {
                for &(x, y) in subpath {
                    bounds.0 = bounds.0.min(x);
                    bounds.1 = bounds.1.min(y);
                    bounds.2 = bounds.2.max(x);
                    bounds.3 = bounds.3.max(y);
                }
            }
        }
        let (width, height) = (bounds.2 - bounds.0, bounds.3 - bounds.1);
        if width <= 0.0 || height <= 0.0 {
            return alpha;
        }
        let extent = size as f32;
        let scale = extent / width.max(height);
        let ox = (extent - width * scale) * 0.5 - bounds.0 * scale;
        let oy = (extent - height * scale) * 0.5 - bounds.1 * scale;
        for path in &mut fills {
            for subpath in path.iter_mut() {
                for point in subpath.iter_mut() {
                    point.0 = point.0 * scale + ox;
                    point.1 = point.1 * scale + oy;
                }
            }
        }
        // 每像素 8×8 超采样，小字号下也能得到自然的灰度过渡。
        const SS: u32 = 8;
        let step = 1.0 / SS as f32;
        let total = (SS * SS) as f32;
        for y in 0..size {
            for x in 0..size {
                let mut hits = 0.0f32;
                for sub_y in 0..SS {
                    let sample_y = y as f32 + (sub_y as f32 + 0.5) * step;
                    for sub_x in 0..SS {
                        let sample_x = x as f32 + (sub_x as f32 + 0.5) * step;
                        if fills
                            .iter()
                            .any(|path| winding(path, sample_x, sample_y) != 0)
                        {
                            hits += 1.0;
                        }
                    }
                }
                alpha[(y * size + x) as usize] = (hits / total * 255.0).round() as u8;
            }
        }
        alpha
    }

    /// 取出所有 `d="..."` 属性值。要求属性名前是空白，避免把 `p-id="..."` 误认。
    fn path_data(svg: &str) -> Vec<String> {
        let bytes = svg.as_bytes();
        let mut result = Vec::new();
        let mut index = 0usize;
        while index + 3 < bytes.len() {
            if bytes[index] == b'd'
                && bytes[index + 1] == b'='
                && bytes[index + 2] == b'"'
                && index > 0
                && bytes[index - 1].is_ascii_whitespace()
            {
                let value_start = index + 3;
                let mut end = value_start;
                while end < bytes.len() && bytes[end] != b'"' {
                    end += 1;
                }
                result.push(String::from_utf8_lossy(&bytes[value_start..end]).into_owned());
                index = end + 1;
            } else {
                index += 1;
            }
        }
        result
    }

    /// 相对坐标换算：`relative` 为真时在 `base` 上累加。
    fn abs(relative: bool, base: Point, delta: Point) -> Point {
        if relative {
            (base.0 + delta.0, base.1 + delta.1)
        } else {
            delta
        }
    }

    /// 子路径为空时补上起点（`Z` 之后继续绘制时会出现）。
    fn ensure_start(current: &mut Vec<Point>, point: Point) {
        if current.is_empty() {
            current.push(point);
        }
    }

    /// 把一条 path 的 d 串展开成若干子路径，坐标已经换算到像素空间。
    fn walk(data: &str, scale: f32, ox: f32, oy: f32, out: &mut Vec<Vec<Point>>) {
        let mut cursor = Cursor {
            bytes: data.as_bytes(),
            index: 0,
        };
        let to_px = |point: Point| (point.0 * scale + ox, point.1 * scale + oy);
        let mut command = 0u8;
        let mut pos: Point = (0.0, 0.0);
        let mut start: Point = (0.0, 0.0);
        let mut control: Option<Point> = None;
        let mut current: Vec<Point> = Vec::new();

        loop {
            let Some(next) = cursor.peek() else { break };
            if next.is_ascii_alphabetic() {
                command = next;
                cursor.index += 1;
            } else if command == 0 {
                break;
            }
            let relative = command.is_ascii_lowercase();

            match command.to_ascii_uppercase() {
                b'M' => {
                    let (Some(x), Some(y)) = (cursor.number(), cursor.number()) else {
                        break;
                    };
                    pos = abs(relative, pos, (x, y));
                    start = pos;
                    if current.len() > 1 {
                        out.push(std::mem::take(&mut current));
                    } else {
                        current.clear();
                    }
                    current.push(to_px(pos));
                    // M 后面继续跟坐标时按 L 处理。
                    command = if relative { b'l' } else { b'L' };
                    control = None;
                }
                b'L' => {
                    let (Some(x), Some(y)) = (cursor.number(), cursor.number()) else {
                        break;
                    };
                    ensure_start(&mut current, to_px(pos));
                    pos = abs(relative, pos, (x, y));
                    current.push(to_px(pos));
                    control = None;
                }
                b'H' => {
                    let Some(x) = cursor.number() else { break };
                    ensure_start(&mut current, to_px(pos));
                    pos = (if relative { pos.0 + x } else { x }, pos.1);
                    current.push(to_px(pos));
                    control = None;
                }
                b'V' => {
                    let Some(y) = cursor.number() else { break };
                    ensure_start(&mut current, to_px(pos));
                    pos = (pos.0, if relative { pos.1 + y } else { y });
                    current.push(to_px(pos));
                    control = None;
                }
                b'C' | b'S' => {
                    let (first, second, end) = if command.eq_ignore_ascii_case(&b'C') {
                        let (
                            Some(x1),
                            Some(y1),
                            Some(x2),
                            Some(y2),
                            Some(x),
                            Some(y),
                        ) = (
                            cursor.number(),
                            cursor.number(),
                            cursor.number(),
                            cursor.number(),
                            cursor.number(),
                            cursor.number(),
                        )
                        else {
                            break;
                        };
                        (
                            abs(relative, pos, (x1, y1)),
                            abs(relative, pos, (x2, y2)),
                            abs(relative, pos, (x, y)),
                        )
                    } else {
                        let (Some(x2), Some(y2), Some(x), Some(y)) =
                            (cursor.number(), cursor.number(), cursor.number(), cursor.number())
                        else {
                            break;
                        };
                        // S：上一个控制点以当前点为轴镜像。
                        let first = match control {
                            Some(previous) => {
                                (2.0 * pos.0 - previous.0, 2.0 * pos.1 - previous.1)
                            }
                            None => pos,
                        };
                        (
                            first,
                            abs(relative, pos, (x2, y2)),
                            abs(relative, pos, (x, y)),
                        )
                    };
                    ensure_start(&mut current, to_px(pos));
                    flatten_cubic(to_px(pos), to_px(first), to_px(second), to_px(end), &mut current);
                    pos = end;
                    control = Some(second);
                }
                b'Q' | b'T' => {
                    let (handle, end) = if command.eq_ignore_ascii_case(&b'Q') {
                        let (Some(x1), Some(y1), Some(x), Some(y)) =
                            (cursor.number(), cursor.number(), cursor.number(), cursor.number())
                        else {
                            break;
                        };
                        (abs(relative, pos, (x1, y1)), abs(relative, pos, (x, y)))
                    } else {
                        let (Some(x), Some(y)) = (cursor.number(), cursor.number()) else {
                            break;
                        };
                        let handle = match control {
                            Some(previous) => {
                                (2.0 * pos.0 - previous.0, 2.0 * pos.1 - previous.1)
                            }
                            None => pos,
                        };
                        (handle, abs(relative, pos, (x, y)))
                    };
                    // 二次曲线升阶成三次，统一走同一套展开。
                    let first = (
                        pos.0 + 2.0 / 3.0 * (handle.0 - pos.0),
                        pos.1 + 2.0 / 3.0 * (handle.1 - pos.1),
                    );
                    let second = (
                        end.0 + 2.0 / 3.0 * (handle.0 - end.0),
                        end.1 + 2.0 / 3.0 * (handle.1 - end.1),
                    );
                    ensure_start(&mut current, to_px(pos));
                    flatten_cubic(to_px(pos), to_px(first), to_px(second), to_px(end), &mut current);
                    pos = end;
                    control = Some(handle);
                }
                b'A' => {
                    let (
                        Some(rx),
                        Some(ry),
                        Some(rotation),
                        Some(large),
                        Some(sweep),
                        Some(x),
                        Some(y),
                    ) = (
                        cursor.number(),
                        cursor.number(),
                        cursor.number(),
                        cursor.number(),
                        cursor.number(),
                        cursor.number(),
                        cursor.number(),
                    )
                    else {
                        break;
                    };
                    let end = abs(relative, pos, (x, y));
                    ensure_start(&mut current, to_px(pos));
                    let mut points: Vec<Point> = Vec::new();
                    flatten_arc(
                        pos,
                        rx,
                        ry,
                        rotation,
                        large != 0.0,
                        sweep != 0.0,
                        end,
                        &mut points,
                    );
                    for point in points {
                        current.push(to_px(point));
                    }
                    pos = end;
                    control = None;
                }
                b'Z' => {
                    if current.len() > 1 {
                        out.push(std::mem::take(&mut current));
                    } else {
                        current.clear();
                    }
                    pos = start;
                    control = None;
                }
                _ => break,
            }
        }

        if current.len() > 1 {
            out.push(current);
        }
    }

    fn flatten_cubic(p0: Point, p1: Point, p2: Point, p3: Point, out: &mut Vec<Point>) {
        let rough = distance(p0, p1) + distance(p1, p2) + distance(p2, p3);
        let steps = (rough / 1.5).ceil().clamp(3.0, 32.0) as usize;
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let u = 1.0 - t;
            out.push((
                u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0,
                u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1,
            ));
        }
    }

    fn distance(a: Point, b: Point) -> f32 {
        ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
    }

    /// 椭圆弧（`A` / `a`）转成折线：按 SVG 规范的端点参数化求出圆心与起始角，
    /// 再切成不超过 90° 的若干段、每段用三次贝塞尔逼近。外部图标的弧线全靠这里。
    fn flatten_arc(
        from: Point,
        rx: f32,
        ry: f32,
        rotation_degrees: f32,
        large_arc: bool,
        sweep: bool,
        to: Point,
        out: &mut Vec<Point>,
    ) {
        let (mut rx, mut ry) = (rx.abs(), ry.abs());
        if rx <= f32::EPSILON || ry <= f32::EPSILON || (from == to) {
            out.push(to);
            return;
        }
        let phi = rotation_degrees.to_radians();
        let (sin_phi, cos_phi) = phi.sin_cos();
        let (dx, dy) = ((from.0 - to.0) * 0.5, (from.1 - to.1) * 0.5);
        let x1 = cos_phi * dx + sin_phi * dy;
        let y1 = -sin_phi * dx + cos_phi * dy;
        // 半径不足以连接两端点时按规范同比放大到刚好够。
        let lambda = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
        if lambda > 1.0 {
            let factor = lambda.sqrt();
            rx *= factor;
            ry *= factor;
        }
        let numerator = (rx * rx * ry * ry) - (rx * rx * y1 * y1) - (ry * ry * x1 * x1);
        let denominator = (rx * rx * y1 * y1) + (ry * ry * x1 * x1);
        let factor = if large_arc != sweep { 1.0 } else { -1.0 }
            * (numerator / denominator).max(0.0).sqrt();
        let center_x1 = factor * rx * y1 / ry;
        let center_y1 = factor * -ry * x1 / rx;
        let center = (
            cos_phi * center_x1 - sin_phi * center_y1 + (from.0 + to.0) * 0.5,
            sin_phi * center_x1 + cos_phi * center_y1 + (from.1 + to.1) * 0.5,
        );
        let start_angle = angle_between(1.0, 0.0, (x1 - center_x1) / rx, (y1 - center_y1) / ry);
        let mut sweep_angle = angle_between(
            (x1 - center_x1) / rx,
            (y1 - center_y1) / ry,
            (-x1 - center_x1) / rx,
            (-y1 - center_y1) / ry,
        );
        if !sweep && sweep_angle > 0.0 {
            sweep_angle -= std::f32::consts::TAU;
        } else if sweep && sweep_angle < 0.0 {
            sweep_angle += std::f32::consts::TAU;
        }
        let segments = (sweep_angle.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
        let delta = sweep_angle / segments as f32;
        let alpha = 4.0 / 3.0 * (delta * 0.25).tan();
        let point_at = |angle: f32| -> Point {
            (
                center.0 + rx * cos_phi * angle.cos() - ry * sin_phi * angle.sin(),
                center.1 + rx * sin_phi * angle.cos() + ry * cos_phi * angle.sin(),
            )
        };
        // 参数方程的导数，用来算贝塞尔控制点。
        let derivative_at = |angle: f32| -> Point {
            (
                -rx * cos_phi * angle.sin() - ry * sin_phi * angle.cos(),
                -rx * sin_phi * angle.sin() + ry * cos_phi * angle.cos(),
            )
        };
        for segment in 0..segments {
            let from_angle = start_angle + delta * segment as f32;
            let to_angle = from_angle + delta;
            let p0 = point_at(from_angle);
            let p3 = point_at(to_angle);
            let d0 = derivative_at(from_angle);
            let d1 = derivative_at(to_angle);
            let p1 = (p0.0 + alpha * d0.0, p0.1 + alpha * d0.1);
            let p2 = (p3.0 - alpha * d1.0, p3.1 - alpha * d1.1);
            flatten_cubic(p0, p1, p2, p3, out);
        }
    }

    /// 从 `u` 转到 `v` 的有向夹角（弧度，逆时针为正）。
    fn angle_between(ux: f32, uy: f32, vx: f32, vy: f32) -> f32 {
        (ux * vy - uy * vx).atan2(ux * vx + uy * vy)
    }

    /// nonzero 填充规则下的环绕数；子路径按隐式闭合处理。
    fn winding(subpaths: &[Vec<Point>], x: f32, y: f32) -> i32 {
        let mut winding = 0;
        for subpath in subpaths {
            if subpath.len() < 2 {
                continue;
            }
            for index in 0..subpath.len() {
                let a = subpath[index];
                let b = subpath[(index + 1) % subpath.len()];
                let side = (b.0 - a.0) * (y - a.1) - (x - a.0) * (b.1 - a.1);
                if a.1 <= y {
                    if b.1 > y && side > 0.0 {
                        winding += 1;
                    }
                } else if b.1 <= y && side < 0.0 {
                    winding -= 1;
                }
            }
        }
        winding
    }

    struct Cursor<'a> {
        bytes: &'a [u8],
        index: usize,
    }

    impl<'a> Cursor<'a> {
        fn skip_separators(&mut self) {
            while let Some(&byte) = self.bytes.get(self.index) {
                if byte == b',' || byte.is_ascii_whitespace() {
                    self.index += 1;
                } else {
                    break;
                }
            }
        }

        fn peek(&mut self) -> Option<u8> {
            self.skip_separators();
            self.bytes.get(self.index).copied()
        }

        /// 解析一个数字：支持正负号、小数点、指数，数字之间的分隔符可以省略。
        fn number(&mut self) -> Option<f32> {
            self.skip_separators();
            let start = self.index;
            let mut seen_digit = false;
            if matches!(self.bytes.get(self.index), Some(b'+') | Some(b'-')) {
                self.index += 1;
            }
            while matches!(self.bytes.get(self.index), Some(c) if c.is_ascii_digit()) {
                self.index += 1;
                seen_digit = true;
            }
            if self.bytes.get(self.index) == Some(&b'.') {
                self.index += 1;
                while matches!(self.bytes.get(self.index), Some(c) if c.is_ascii_digit()) {
                    self.index += 1;
                    seen_digit = true;
                }
            }
            if seen_digit && matches!(self.bytes.get(self.index), Some(b'e') | Some(b'E')) {
                let save = self.index;
                self.index += 1;
                if matches!(self.bytes.get(self.index), Some(b'+') | Some(b'-')) {
                    self.index += 1;
                }
                let mut seen_exponent = false;
                while matches!(self.bytes.get(self.index), Some(c) if c.is_ascii_digit()) {
                    self.index += 1;
                    seen_exponent = true;
                }
                if !seen_exponent {
                    self.index = save;
                }
            }
            if !seen_digit {
                return None;
            }
            std::str::from_utf8(&self.bytes[start..self.index])
                .ok()?
                .parse()
                .ok()
        }
    }
}

struct FileExplorerApp {
    panes: Vec<FilePane>,
    layout: PaneLayout,
    drives: Vec<DriveInfo>,
    favorites: Vec<(String, PathBuf)>,
    active_pane: usize,
    /// 最近一次操作的消息。底部状态栏只显示其中的警告 / 错误，
    /// 普通操作结果仍记录在这里，但不再打扰用户。
    status: String,
    /// `status` 是否为警告 / 错误；false 时不绘制底部状态栏内容。
    status_alert: bool,
    last_drive_refresh: Instant,
    icons: HashMap<String, egui::TextureHandle>,
    icon_request_tx: Sender<(String, PathBuf)>,
    icon_result_rx: Receiver<IconResult>,
    pending_icons: HashSet<String>,
    loaded_real_icons: HashSet<String>,
    icons_initialized: bool,
    /// 地址栏输入框是否持有焦点（持有期间文件快捷键让位给文本编辑）。
    path_edit_focused: bool,
    /// 地址栏的控件 Id 和矩形，用于判断点击是否落在地址栏内。
    path_edit_id: Option<egui::Id>,
    path_edit_rect: Option<egui::Rect>,
    /// 等待确认的彻底删除（路径列表、描述）。
    pending_permanent_delete: Option<(Vec<PathBuf>, String)>,
    /// 拖拽落下后等待用户选择「复制 / 移动 / 取消」的一批路径与目标目录。
    pending_transfer: Option<PendingTransfer>,
    /// 正在拖拽的条目（源路径与悬浮标签文字），松手即清空。
    drag_payload: Option<DragPayload>,
    /// 各分栏的拖拽落点（整栏区域 + 文件夹行/面包屑级别的精确落点），
    /// 每帧在 `draw_pane` 里刷新；读到的可能是上一帧的值，分栏布局稳定，够用。
    pane_drop_zones: Vec<PaneDropZones>,
    /// 面包屑 "…" 展开出的层级列表。
    crumb_menu: Option<CrumbMenu>,
    /// 本程序标记的剪切项，用于列表中的淡化显示（Windows 的 ghosted 效果）。
    cut_paths: HashSet<PathBuf>,
    /// 当前配色（浅色 / 深色 / 铁锈），默认铁锈色。
    theme: Theme,
    /// 已确认下发给 egui 的配色；None 表示首帧尚未强制应用，避免窗口初始化覆盖样式。
    /// 不能只比较 dark_mode，因为深色和铁锈都属于暗色。
    applied_theme: Option<Theme>,
    /// 侧栏是否收起成只有图标按钮的竖向工具条。收起后驱动器与收藏栏
    /// 各自变成一个按钮，点开才是列表菜单。
    sidebar_collapsed: bool,
    /// 工具栏图标的贴图缓存：名字 → (已生成的像素尺寸, 贴图)。DPI 变化时重生成。
    ui_icons: HashMap<String, (u32, egui::TextureHandle)>,
    /// 收藏栏目录图标的贴图缓存：路径 → 系统图标贴图（`None` 表示取不到，
    /// 绘制时退回内置文件夹图标，且不再重复尝试）。
    shell_icons: HashMap<String, Option<egui::TextureHandle>>,
    /// 上一帧各快捷键是否按下，用于识别"刚按下"的上升沿。
    prev_delete_down: bool,
    prev_ctrl_c_down: bool,
    prev_ctrl_v_down: bool,
    prev_ctrl_x_down: bool,
    prev_ctrl_a_down: bool,
    prev_esc_down: bool,
    /// 快速过滤：当前激活栏状态栏里的输入框是否打开、输入内容、待请求焦点、
    /// 输入框矩形（用于点击时保留焦点），以及 36 个字母/数字键的上一帧按下状态。
    filter_open: bool,
    filter_query: String,
    filter_focus_pending: bool,
    filter_edit_rect: Option<egui::Rect>,
    prev_alnum: [bool; 36],
    /// 窗口位置（外框左上角）与内容区大小，每帧从 viewport 更新，退出时写进配置。
    /// 最大化时保留最大化之前的普通尺寸，这样下次启动取消最大化能回到原大小。
    window_pos: Option<egui::Pos2>,
    window_inner_size: Option<egui::Vec2>,
    window_maximized: bool,
    /// 上次退出时是最大化状态：等首帧再发一次最大化指令。
    /// 只靠 `ViewportBuilder::with_maximized` 在 Windows 上会被
    /// `with_position` 覆盖掉（窗口开来还是普通尺寸），所以要补这一下。
    pending_maximize: bool,
    /// 关于窗口是否打开。
    about_open: bool,
    /// 系统配置窗口是否打开。
    config_open: bool,
    /// 系统配置窗口里的草稿值：点「应用 / 保存」之前不影响程序。
    config_draft: SystemConfig,
    /// 当前已生效的系统配置（「应用」会改它，但不写盘）。
    config_current: SystemConfig,
    /// 已写入配置文件的系统配置：启动读它、退出也按它写回，
    /// 这样「应用但未保存」不会在退出时被意外持久化。
    config_saved: SystemConfig,
}

impl FileExplorerApp {
    fn new(saved_window: Option<WindowState>, theme: Theme, system: SystemConfig) -> Self {
        let (icon_request_tx, icon_request_rx) = mpsc::channel::<(String, PathBuf)>();
        let (icon_result_tx, icon_result_rx) = mpsc::channel::<IconResult>();
        std::thread::spawn(move || {
            for (key, path) in icon_request_rx {
                match windows_icons::icon_rgba(&path) {
                    Some((rgba, width, height)) => {
                        let _ = icon_result_tx.send(IconResult::Ready {
                            key,
                            rgba,
                            width,
                            height,
                        });
                    }
                    None => {
                        let _ = icon_result_tx.send(IconResult::Failed(key));
                    }
                }
            }
        });
        // 优先按配置恢复每栏的路径；配置里没有 `[分栏]` 段（首次运行/旧版本）时
        // 才退回「两栏 + 当前目录」的默认布局。
        let saved = load_saved_layout();
        let (panes, layout, active_pane) = match &saved {
            Some(saved) => {
                let panes = restore_panes(saved);
                let active_pane = saved.active_pane.min(panes.len() - 1);
                (panes, saved.layout, active_pane)
            }
            // 配置里没有任何路径（首次运行，或 `[分栏]` 段为空）时，
            // 两栏都显示「驱动器列表」，而不是当前 exe 所在目录。
            None => (
                vec![FilePane::drives(), FilePane::drives()],
                PaneLayout::Horizontal,
                0,
            ),
        };
        let mut app = Self {
            panes,
            layout,
            drives: refresh_drives(),
            favorites: match load_favorites() {
                // 配置里显式写了收藏项就按文件来；段为空（或没有配置）时
                // 说明是首次运行 / 出厂模板，自动填入本机系统文件夹。
                // new() 末尾的 persist_config 会把结果写回配置文件。
                Some(list) if !list.is_empty() => list
                    .into_iter()
                    .map(|(label, path)| (favorite_label_for(&label, system.language), path))
                    .collect(),
                _ => default_favorites(),
            },
            active_pane,
            status: String::new(),
            status_alert: false,
            last_drive_refresh: Instant::now(),
            icons: HashMap::new(),
            icon_request_tx,
            icon_result_rx,
            pending_icons: HashSet::new(),
            loaded_real_icons: HashSet::new(),
            icons_initialized: false,
            path_edit_focused: false,
            path_edit_id: None,
            path_edit_rect: None,
            filter_open: false,
            filter_query: String::new(),
            filter_focus_pending: false,
            filter_edit_rect: None,
            prev_alnum: [false; 36],
            pending_permanent_delete: None,
            pending_transfer: None,
            drag_payload: None,
            pane_drop_zones: Vec::new(),
            crumb_menu: None,
            cut_paths: HashSet::new(),
            theme,
            applied_theme: None,
            // 上次退出（或上次点开关）时侧栏是收起的，就按收起状态启动；
            // 配置里缺 Sidebar 段或 Collapsed 键时默认展开，直接显示驱动器与收藏。
            sidebar_collapsed: load_sidebar_collapsed().unwrap_or(false),
            ui_icons: HashMap::new(),
            shell_icons: HashMap::new(),
            prev_delete_down: false,
            prev_ctrl_c_down: false,
            prev_ctrl_v_down: false,
            prev_ctrl_x_down: false,
            prev_ctrl_a_down: false,
            prev_esc_down: false,
            // 先把配置里的几何记下来：首帧还没上报真实窗口尺寸，
            // 启动时那次 persist_config 靠它把原值原样写回，不会把 [窗口] 抹掉。
            window_pos: saved_window.map(|state| state.pos),
            window_inner_size: saved_window.map(|state| state.inner_size),
            window_maximized: saved_window.map(|state| state.maximized).unwrap_or(false),
            pending_maximize: saved_window.map(|state| state.maximized).unwrap_or(false),
            about_open: false,
            config_open: false,
            config_draft: system.clone(),
            config_current: system.clone(),
            config_saved: system,
        };
        // 启动即落盘一次：既方便用户随后手工编辑，也让旧版本只有 `[收藏栏]`
        // 的配置补上 `[分栏]` 段。
        app.persist_config();
        app
    }

    fn poll_icons(&mut self, ctx: &egui::Context) {
        if !self.icons_initialized {
            self.icons.insert(
                "__folder__".to_string(),
                ctx.load_texture(
                    "__folder__",
                    default_folder_icon(),
                    egui::TextureOptions::default(),
                ),
            );
            // 驱动器与普通文件夹分开缓存，避免先显示驱动器列表后，
            // Shell 返回的盘符图标覆盖所有文件夹共用的 __folder__。
            self.icons.insert(
                "__drive__".to_string(),
                self.icons["__folder__"].clone(),
            );
            self.icons.insert(
                "__file__".to_string(),
                ctx.load_texture(
                    "__file__",
                    default_file_icon(),
                    egui::TextureOptions::default(),
                ),
            );
            self.icons_initialized = true;
        }
        while let Ok(result) = self.icon_result_rx.try_recv() {
            match result {
                IconResult::Ready {
                    key,
                    rgba,
                    width,
                    height,
                } => {
                    self.pending_icons.remove(&key);
                    self.loaded_real_icons.insert(key.clone());
                    let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                    let texture =
                        ctx.load_texture(key.clone(), image, egui::TextureOptions::default());
                    self.icons.insert(key, texture);
                    ctx.request_repaint();
                }
                IconResult::Failed(key) => {
                    self.pending_icons.remove(&key);
                }
            }
        }
    }

    /// 记录一次普通操作结果：不显示在底部状态栏，同时清掉上一条警告 / 错误。
    fn set_info(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_alert = false;
    }

    /// 记录一条警告 / 错误：底部状态栏以橙色显示。
    fn set_alert(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_alert = true;
    }

    fn navigate_active(&mut self, path: PathBuf) {
        let mut message = None;
        {
            let pane = &mut self.panes[self.active_pane];
            if let Err(error) = pane.active_mut().navigate(path) {
                message = Some(error.to_string());
            }
        }
        match message {
            Some(error) => self.set_alert(error),
            None => self.set_info(String::new()),
        }
    }

    /// 全局键盘操作（与 Windows 资源管理器一致）：
    /// Delete 移入回收站，Shift+Delete 彻底删除，
    /// Ctrl+C 复制选中项到剪贴板，Ctrl+V 把剪贴板中的文件粘贴到当前文件夹。
    ///
    /// egui 在 Windows 上会把 Shift+Delete 识别成"剪切"（Event::Cut）并吞掉
    /// Delete 按键事件，Ctrl+C / Ctrl+V 也会被转成内部事件；同时修饰键状态
    /// 在 Key 事件里并不可靠。因此这里不依赖 egui 事件，直接轮询 Windows
    /// 物理键盘状态，用下降/上升沿识别按键。
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        const VK_SHIFT: i32 = 0x10;
        const VK_CONTROL: i32 = 0x11;
        const VK_DELETE: i32 = 0x2E;
        const VK_C: i32 = 0x43;
        const VK_V: i32 = 0x56;
        const VK_X: i32 = 0x58;
        const VK_A: i32 = 0x41;
        const VK_ESCAPE: i32 = 0x1B;
        const VK_MENU: i32 = 0x12; // Alt

        // 轮询需要持续重绘（eframe 默认只在有事件时重绘）。
        // 30ms 足够覆盖真人按键的按住时长，又不会让空闲时 CPU 占用过高。
        // 窗口失焦时不需要检测文件快捷键，停止轮询让程序完全空闲；
        // 重新获得焦点时 winit 会自动触发一次重绘。
        if ctx.input(|input| input.focused) {
            ctx.request_repaint_after(Duration::from_millis(30));
        }

        // 与 Windows 一致：点击地址栏以外的地方时，让地址栏失去焦点，
        // 否则 egui 会一直保留文本框焦点，文件快捷键将被永久屏蔽。
        let (primary_clicked, pointer_pos) = ctx.input(|input| {
            (
                input.pointer.primary_clicked(),
                input.pointer.interact_pos(),
            )
        });
        if primary_clicked {
            // 地址栏和快速过滤输入框都允许保留 egui 焦点，点其它地方才让位。
            let inside_edit = pointer_pos.map_or(false, |pos| {
                self.path_edit_rect
                    .map_or(false, |rect| rect.contains(pos))
                    || self
                        .filter_edit_rect
                        .map_or(false, |rect| rect.contains(pos))
            });
            if !inside_edit {
                ctx.memory_mut(|mem| {
                    if let Some(focused_id) = mem.focused() {
                        mem.surrender_focus(focused_id);
                    }
                });
            }
        }

        // GetAsyncKeyState 是全局状态，窗口没有键盘焦点时不能响应，
        // 否则切到别的程序按快捷键会误删本程序里的文件。
        let window_focused = ctx.input(|input| input.focused);
        let down = |vk: i32| window_focused && windows_api::key_down(vk);
        let (egui_shift, cut_event) = ctx.input(|input| {
            (
                input.modifiers.shift,
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Cut)),
            )
        });
        // Windows 上 egui 把 Shift+Delete 识别成"剪切"并生成 Event::Cut，
        // 因此它也是 Shift+Delete 的可靠信号；三个来源取或。Ctrl+X 同样会
        // 产生 Event::Cut，需要排除，避免被误判成 Shift+Delete。
        let ctrl_down = down(VK_CONTROL);
        let shift_held = down(VK_SHIFT) || egui_shift || (cut_event && !ctrl_down);
        let delete_down = down(VK_DELETE);
        let ctrl_c_down = ctrl_down && down(VK_C);
        let ctrl_v_down = ctrl_down && down(VK_V);
        let ctrl_x_down = ctrl_down && down(VK_X);
        let ctrl_a_down = ctrl_down && down(VK_A);
        let esc_down = down(VK_ESCAPE);

        let delete_pressed = delete_down && !self.prev_delete_down;
        let copy_pressed = ctrl_c_down && !self.prev_ctrl_c_down;
        let paste_pressed = ctrl_v_down && !self.prev_ctrl_v_down;
        let cut_pressed = ctrl_x_down && !self.prev_ctrl_x_down;
        let select_all_pressed = ctrl_a_down && !self.prev_ctrl_a_down;
        let esc_pressed = esc_down && !self.prev_esc_down;
        self.prev_delete_down = delete_down;
        self.prev_ctrl_c_down = ctrl_c_down;
        self.prev_ctrl_v_down = ctrl_v_down;
        self.prev_ctrl_x_down = ctrl_x_down;
        self.prev_ctrl_a_down = ctrl_a_down;
        self.prev_esc_down = esc_down;

        // 快速过滤：只检测字母 / 数字键的「刚按下」上升沿（VK_0..9、VK_A..Z），
        // 与现有快捷键一致用 GetAsyncKeyState 轮询；Ctrl / Alt 组合不触发。
        let alt_down = down(VK_MENU);
        // 过滤输入框聚焦时，文件快捷键让位给文本编辑（Ctrl+A / Ctrl/C 等）。
        let filter_edit_focused = ctx.memory(|mem| mem.focused() == Some(filter_edit_id()));
        let mut typed: Option<char> = None;
        for index in 0..36usize {
            let virtual_key = if index < 10 {
                0x30 + index as i32
            } else {
                0x41 + (index - 10) as i32
            };
            let pressed = down(virtual_key);
            if pressed && !self.prev_alnum[index] && typed.is_none() {
                typed = Some(if index < 10 {
                    char::from(b'0' + index as u8)
                } else {
                    let letter = char::from(b'A' + (index - 10) as u8);
                    if shift_held {
                        letter
                    } else {
                        letter.to_ascii_lowercase()
                    }
                });
            }
            self.prev_alnum[index] = pressed;
        }

        // Esc 优先关闭过滤框，并消费掉这一帧的 Esc，避免同时取消剪切 / 关弹窗。
        if esc_pressed && self.filter_open {
            self.filter_open = false;
            self.filter_query.clear();
            return;
        }

        // 地址栏开始编辑时退出过滤，避免两处输入互相抢字符。
        if self.path_edit_focused && self.filter_open {
            self.filter_open = false;
            self.filter_query.clear();
        }

        // 弹窗 / 确认框 / 拖拽期间不接受新的过滤输入。
        let filter_blocked = self.path_edit_focused
            || self.pending_permanent_delete.is_some()
            || self.pending_transfer.is_some()
            || self.config_open
            || self.about_open
            || self.drag_payload.is_some();
        if !filter_blocked && !alt_down && !ctrl_down {
            if let Some(character) = typed {
                if !self.filter_open {
                    self.filter_open = true;
                    self.filter_query.clear();
                    self.filter_query.push(character);
                    self.filter_focus_pending = true;
                } else if !filter_edit_focused {
                    // 输入框失焦（例如点过文件列表）时继续追加字符并重新聚焦。
                    self.filter_query.push(character);
                    self.filter_focus_pending = true;
                }
                // 输入框已聚焦时交给 TextEdit 自己处理，避免字符重复。
            }
        }

        // 地址栏编辑期间、确认框弹出期间、或系统配置 / 关于窗口打开期间，
        // 快捷键不触发文件操作。
        if self.path_edit_focused
            || self.pending_permanent_delete.is_some()
            || self.pending_transfer.is_some()
            || self.config_open
            || self.about_open
            || filter_edit_focused
        {
            return;
        }

        // 拖拽期间：Esc 中断这次拖拽（松手后不再弹确认框），
        // 其它文件快捷键一律不响应，避免拖着文件时误删、误粘贴。
        if self.drag_payload.is_some() {
            if esc_pressed {
                self.drag_payload = None;
                self.set_info(crate::tr("Drag canceled (Esc)", "已取消拖拽（Esc）").to_string());
            }
            return;
        }

        if select_all_pressed {
            // Ctrl+A 只全选当前可见项，否则过滤时会把被隐藏的文件一起选上。
            let filtering = self.filter_open;
            let query = if filtering {
                self.filter_query.to_lowercase()
            } else {
                String::new()
            };
            let tab = self.panes[self.active_pane].active_mut();
            let count = tab.entries.len();
            tab.selected.clear();
            for (index, entry) in tab.entries.iter().enumerate() {
                if !filtering
                    || crate::filter_matches(&crate::filter_search_key(&entry.name), &query)
                {
                    tab.selected.insert(index);
                }
            }
            let selected_count = tab.selected.len();
            tab.selection_anchor = if count > 0 { Some(0) } else { None };
            self.set_info(crate::tf!("{} items selected", "已选中 {} 个项目", selected_count));
        }

        // 当前分栏的全部选中项（多选）：(路径, 名称)，按下标顺序排列。
        let selected: Vec<(PathBuf, String)> = {
            // 过滤中被隐藏的选中项不参与复制 / 剪切 / 删除 / 打开，
            // 避免「只看得见 3 个却一次操作 30 个」。
            let filtering = self.filter_open;
            let query = if filtering {
                self.filter_query.to_lowercase()
            } else {
                String::new()
            };
            let tab = self.panes[self.active_pane].active_tab();
            tab.selected
                .iter()
                .filter_map(|&index| tab.entries.get(index))
                .filter(|entry| {
                    !filtering
                        || crate::filter_matches(&crate::filter_search_key(&entry.name), &query)
                })
                .map(|entry| (entry.path.clone(), entry.name.clone()))
                .collect()
        };
        let selected_paths: Vec<PathBuf> =
            selected.iter().map(|(path, _)| path.clone()).collect();
        let selected_summary = selection_summary(&selected);

        // 与 Windows 一致：Esc 取消剪切标记并释放剪贴板。
        if esc_pressed && !self.cut_paths.is_empty() {
            self.cut_paths.clear();
            windows_fileops::clear_clipboard();
            self.set_info(crate::tr("Cut canceled", "已取消剪切").to_string());
        }

        if cut_pressed {
            if selected_paths.is_empty() {
                self.set_alert(crate::tr("Select files or folders to cut first", "请先选中要剪切的文件或文件夹").to_string());
            } else {
                match windows_fileops::copy_to_clipboard(&selected_paths, true) {
                    Ok(()) => {
                        self.cut_paths.clear();
                        self.cut_paths.extend(selected_paths.iter().cloned());
                        self.set_info(crate::tf!("Cut: {}", "已剪切：{}", selected_summary));
                    }
                    Err(error) => self.set_alert(crate::tf!("Cut failed: {}", "剪切失败：{}", error)),
                }
            }
        }
        if copy_pressed {
            // 新的复制操作会覆盖剪切标记。
            self.cut_paths.clear();
            if selected_paths.is_empty() {
                self.set_alert(crate::tr("Select files or folders to copy first", "请先选中要复制的文件或文件夹").to_string());
            } else {
                match windows_fileops::copy_to_clipboard(&selected_paths, false) {
                    Ok(()) => self.set_info(crate::tf!("Copied: {}", "已复制：{}", selected_summary)),
                    Err(error) => self.set_alert(crate::tf!("Copy failed: {}", "复制失败：{}", error)),
                }
            }
        }
        if paste_pressed && self.panes[self.active_pane].active_tab().source == TabSource::Drives {
            self.set_alert(crate::tr("Cannot paste into the drive list; open a drive first", "驱动器列表不能粘贴，请先进入某个驱动器").to_string());
        } else if paste_pressed {
            let files = windows_fileops::clipboard_files();
            // 剪贴板声明为 MOVE 时执行剪切移动（源会被移走），
            // 这样资源管理器里 Ctrl+X 的文件在本程序粘贴同样是移动。
            let is_move = windows_fileops::clipboard_is_move();
            if files.is_empty() {
                self.set_alert(crate::tr("No files to paste in the clipboard", "剪贴板中没有可粘贴的文件").to_string());
                self.cut_paths.clear();
            } else {
                let dest_dir = self.panes[self.active_pane].active_tab().path.clone();
                let (done, failures) = transfer_paths(&files, &dest_dir, is_move);
                let verb = if is_move { crate::tr("Move", "移动") } else { crate::tr("Paste", "粘贴") };
                let mut message = crate::tf!("{} {} items", "已{} {} 个项目", verb, done);
                if !failures.is_empty() {
                    message.push_str(&crate::tf!(", {} failed", "，失败 {} 个", failures.len()));
                }
                if is_move && failures.is_empty() {
                    // 与 Windows 一致：一次剪切只能粘贴一次，完成后清空剪贴板。
                    windows_fileops::clear_clipboard();
                }
                if failures.is_empty() {
                    self.set_info(message);
                } else {
                    self.set_alert(message);
                }
                self.cut_paths.clear();
                // 刷新内容发生变化的分栏：目标目录必刷，剪切时源目录也要刷。
                let mut affected: Vec<PathBuf> = if is_move {
                    files
                        .iter()
                        .filter_map(|path| path.parent().map(Path::to_path_buf))
                        .collect()
                } else {
                    Vec::new()
                };
                affected.push(dest_dir);
                for pane in &mut self.panes {
                    let path = pane.active_tab().path.clone();
                    if affected.contains(&path) {
                        let _ = pane.active_mut().reload();
                    }
                }
            }
        }
        if delete_pressed && self.panes[self.active_pane].active_tab().source == TabSource::Drives {
            // 驱动器列表里的"条目"是盘符，不能走删除逻辑。
            self.set_alert(crate::tr("Drives cannot be deleted", "驱动器不能被删除").to_string());
        } else if delete_pressed {
            if selected_paths.is_empty() {
                self.set_alert(crate::tr("Select files or folders to delete first", "请先选中要删除的文件或文件夹").to_string());
            } else if shift_held {
                // 与 Windows 一致：彻底删除前需要确认。用程序内确认框，
                // 不依赖系统 Shell 对话框，保证一定有可见反馈。
                let describe = if selected.len() == 1 {
                    format!("“{}”", selected[0].1)
                } else {
                    crate::tf!("these {} items", "这 {} 个项目", selected.len())
                };
                self.set_alert(crate::tf!("Confirm permanent deletion: {}", "确认彻底删除：{}", describe));
                self.pending_permanent_delete = Some((selected_paths.clone(), describe));
            } else {
                let result = windows_fileops::delete(&selected_paths, true);
                match result {
                    Ok(()) => self.set_info(crate::tf!("Moved to Recycle Bin: {}", "已删除到回收站：{}", selected_summary)),
                    Err(error) => self.set_alert(crate::tf!("Delete failed: {}", "删除失败：{}", error)),
                };
                let tab = self.panes[self.active_pane].active_mut();
                tab.selected.clear();
                tab.selection_anchor = None;
                let _ = tab.reload();
            }
        }
    }

    fn add_pane(&mut self) {
        // 当前栏是驱动器列表时，新栏也用驱动器列表（空路径新建目录会失败）。
        if self.panes[self.active_pane].active_tab().source == TabSource::Drives {
            self.panes.push(FilePane::drives());
        } else {
            let path = self.panes[self.active_pane].active_tab().path.clone();
            self.panes.push(FilePane::new(path));
        }
        self.active_pane = self.panes.len() - 1;
        self.set_info(crate::tf!("Pane {} added", "已添加第 {} 栏", self.active_pane + 1));
    }

    fn remove_pane(&mut self) {
        if self.panes.len() <= 1 {
            self.set_alert(crate::tr("At least one pane must remain", "至少需要保留一栏").to_string());
            return;
        }
        let index = self.active_pane;
        self.panes.remove(index);
        self.active_pane = self.active_pane.min(self.panes.len() - 1);
        self.set_info(crate::tf!("Pane removed; {} panes remain", "已删除一栏，当前共 {} 栏", self.panes.len()));
    }

    /// 把指定目录加入收藏栏（右键标签页的「添加到收藏栏」走这里）。
    fn add_favorite_path(&mut self, path: PathBuf) {
        let name = title_of(&path);
        if name.is_empty() || path.parent().is_none() {
            self.set_alert(crate::tr("The root directory cannot be added to favorites", "根目录无法加入收藏").to_string());
            return;
        }
        if self.favorites.iter().any(|(_, favorite)| *favorite == path) {
            self.set_alert(crate::tr("This folder is already in favorites", "该文件夹已在收藏栏中").to_string());
            return;
        }
        self.favorites.push((name, path));
        self.set_info(crate::tr("Added to favorites", "已加入收藏栏").to_string());
        self.persist_config();
    }

    /// 从收藏栏移除指定目录（右键收藏条目的「移除」走这里）。
    fn remove_favorite_path(&mut self, path: &Path) {
        let before = self.favorites.len();
        self.favorites.retain(|(_, favorite)| favorite != path);
        if self.favorites.len() != before {
            self.set_info(crate::tf!("Removed from favorites: {}", "已从收藏栏移除：{}", path.file_name().unwrap_or_default().to_string_lossy()));
            self.persist_config();
        }
    }

    /// 当前窗口几何，供写配置使用；位置还没拿到时返回 `None`。
    fn window_state(&self) -> Option<WindowState> {
        Some(WindowState {
            pos: self.window_pos?,
            inner_size: self.window_inner_size?,
            maximized: self.window_maximized,
        })
    }

    /// 每帧记录窗口位置与大小。最小化时数据不可信（部分平台会给出 0），直接跳过；
    /// 最大化时只记 "已最大化" 而保留上一次的普通尺寸，取消最大化才能回到原样。
    ///
    /// 大小取 `screen_rect()`（egui 自己的内容区矩形）而不是 `viewport.inner_rect`：
    /// 后者在 0.29 的 Windows 实现里偶尔会给出 65535 这类哨兵值，写进配置就废了。
    /// 另外对所有数值做一次合理性检查，异常时保留上一次的好值。
    fn track_window(&mut self, ctx: &egui::Context) {
        let (outer, maximized, minimized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.outer_rect,
                viewport.maximized.unwrap_or(false),
                viewport.minimized.unwrap_or(false),
            )
        });
        if minimized {
            return;
        }
        if maximized {
            self.window_maximized = true;
            return;
        }
        self.window_maximized = false;
        if let Some(outer) = outer {
            let pos = outer.min;
            if pos.x.is_finite() && pos.y.is_finite() && pos.x.abs() < 20000.0 && pos.y.abs() < 20000.0
            {
                self.window_pos = Some(pos);
            }
        }
        let size = ctx.screen_rect().size();
        if (200.0..=20000.0).contains(&size.x) && (150.0..=20000.0).contains(&size.y) {
            self.window_inner_size = Some(size);
        }
    }

    /// 把当前收藏栏与分栏路径写回配置文件；失败时在状态栏追加提示，不打断操作。
    fn persist_config(&mut self) {
        if let Err(error) = write_config(
            &self.favorites,
            self.layout,
            &self.panes,
            self.active_pane,
            self.sidebar_collapsed,
            self.theme,
            self.window_state(),
            self.config_saved.clone(),
        ) {
            let message = crate::tf!("{} (failed to save settings: {})", "{}（配置写入失败：{}）", self.status, error);
            self.set_alert(message);
        }
    }

    fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            sidebar_heading(ui, &mut self.ui_icons, "drive", crate::tr("Drives", "驱动器"));
            if svg_icon_button(ui, &mut self.ui_icons, "refresh", false)
                .on_hover_text(crate::tr("Refresh drives", "刷新驱动器"))
                .clicked()
            {
                self.drives = refresh_drives();
                self.last_drive_refresh = Instant::now();
            }
        });
        let drive_height = (ui.available_height() * 0.42).max(140.0);

        let mut drive_path = None;
        // 克隆一份驱动器清单：遍历期间要写 shell_icons 缓存，不能同时借住 self.drives。
        let drives = self.drives.clone();
        ScrollArea::vertical()
            .id_salt("drives_scroll")
            .max_height(drive_height)
            .show(ui, |ui| {
                // 驱动器按钮静止时无底无框，悬停才浮出。
                hide_idle_button_frame(ui);
                for drive in &drives {
                    // 简略描述：C: 124GB/500GB（剩余/总容量）。
                    let label_name = drive.name.trim_end_matches('\\');
                    let text = if drive.total > 0 {
                        format!(
                            "{} {}/{}",
                            label_name,
                            format_capacity(drive.free),
                            format_capacity(drive.total)
                        )
                    } else {
                        crate::tf!("{} capacity unknown", "{} 容量未知", label_name)
                    };
                    // 按钮撑满侧栏宽度；文字前带该盘符的系统图标（取不到用内置磁盘图标）。
                    let row_width = ui.available_width();
                    let drive_root = PathBuf::from(&drive.name);
                    let image = match self.shell_icon(ui.ctx(), &drive_root) {
                        Some(texture) => egui::Image::new(&texture),
                        None => {
                            let fallback =
                                ui_icon_texture(ui.ctx(), &mut self.ui_icons, "drive", 16);
                            egui::Image::new(&fallback)
                                .tint(egui::Color32::from_rgb(0x9A, 0xA6, 0xB2))
                        }
                    };
                    let response = ui
                        .add(
                            egui::Button::image_and_text(
                                image.fit_to_exact_size(egui::vec2(16.0, 16.0)),
                                text,
                            )
                            .min_size(egui::vec2(row_width, ui.spacing().interact_size.y)),
                        )
                        .on_hover_text(if drive.total > 0 {
                            crate::tf!("{}  {}  total {} · free {}", "{}  {}  共 {} · 剩余 {}", drive.name,
                                drive.kind,
                                format_bytes(drive.total),
                                format_bytes(drive.free))
                        } else {
                            crate::tf!("{}  {}  capacity unknown", "{}  {}  容量未知", drive.name, drive.kind)
                        });
                    if response.clicked() {
                        drive_path = Some(PathBuf::from(&drive.name));
                    }
                    let used = if drive.total > 0 {
                        (drive.total.saturating_sub(drive.free)) as f32 / drive.total as f32
                    } else {
                        0.0
                    };
                    // 容量指示器：无文字、细条状，紧贴按钮下方。
                    let prev_spacing = ui.spacing().item_spacing.y;
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(
                        ProgressBar::new(used.clamp(0.0, 1.0))
                            .desired_width(row_width)
                            .desired_height(3.0)
                            .animate(false),
                    );
                    ui.spacing_mut().item_spacing.y = prev_spacing;
                    // 指示器之后留出间隙，区分相邻驱动器。
                    ui.add_space(10.0);
                }
            });
        if let Some(path) = drive_path {
            self.navigate_active(path);
        }

        ui.separator();
        ui.horizontal(|ui| {
            sidebar_heading(ui, &mut self.ui_icons, "favorites", crate::tr("Favorites", "收藏栏")).on_hover_text(crate::tf!("Config file: {}", "配置文件：{}", config_path()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| crate::tr("(no config directory available)", "（无可用配置目录）").to_string())));
        });

        let mut favorite_path = None;
        let mut remove_favorite = None;
        // 克隆一份，避免「遍历 favorites」与「写 shell_icons 缓存」互相借住。
        let favorites = self.favorites.clone();
        ScrollArea::vertical()
            .id_salt("favorites_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // 收藏条目同样静止无底无框，悬停才浮出。
                hide_idle_button_frame(ui);
                for (label, path) in &favorites {
                    // 条目按钮撑满侧栏宽度；删除入口只保留标题栏的「-」。
                    let row_width = ui.available_width();
                    let image = match self.shell_icon(ui.ctx(), path) {
                        // 系统图标本身是彩色的，直接原样显示。
                        Some(texture) => egui::Image::new(&texture),
                        // 取不到系统图标时退回内置文件夹图标，染成暖黄色。
                        None => {
                            let fallback =
                                ui_icon_texture(ui.ctx(), &mut self.ui_icons, "folder", 16);
                            egui::Image::new(&fallback)
                                .tint(egui::Color32::from_rgb(0xE8, 0xB4, 0x44))
                        }
                    };
                    let response = ui.add(
                        egui::Button::image_and_text(
                            image.fit_to_exact_size(egui::vec2(16.0, 16.0)),
                            label.as_str(),
                        )
                        .min_size(egui::vec2(row_width, ui.spacing().interact_size.y)),
                    );
                    if response.clicked() {
                        // 目录已被移动/删除时给出明确提示，而不是让导航去报
                        // 一个笼统的「系统找不到指定的路径」。
                        if path.is_dir() {
                            favorite_path = Some(path.clone());
                        } else {
                            self.set_alert(crate::tf!("Favorite folder no longer exists: {}", "收藏的目录已不存在：{}", path.display()));
                        }
                    }
                    // 右键菜单：移除该收藏条目。
                    response.context_menu(|ui| {
                        if ui.button(crate::tr("Remove", "移除")).clicked() {
                            remove_favorite = Some(path.clone());
                            ui.close_menu();
                        }
                    });
                }
            });
        if let Some(path) = favorite_path {
            self.navigate_active(path);
        }
        if let Some(path) = remove_favorite {
            self.remove_favorite_path(&path);
        }
    }

    /// 收起状态的侧栏：只剩一个图标按钮宽的竖向工具条。
    ///
    /// 驱动器列表和收藏栏各自收成一个按钮，点开才弹出列表菜单；菜单项
    /// 点了就把当前活动分栏切到那个目录。布局用 `vertical_centered` 让
    /// 图标在窄条里居中，菜单用 `popup_below_widget` 挂在按钮正下方。
    fn draw_sidebar_rail(&mut self, ui: &mut egui::Ui) {
        // 克隆一份：遍历期间可能要写 shell_icons 之外的字段，不能同时借住 self.drives。
        let drives = self.drives.clone();
        let favorites = self.favorites.clone();

        let mut drive_target: Option<PathBuf> = None;
        let mut refresh = false;
        let mut favorite_target: Option<PathBuf> = None;
        let mut missing_favorite: Option<PathBuf> = None;

        ui.vertical_centered(|ui| {
            ui.add_space(2.0);

            // ── 驱动器 ──────────────────────────────────────────────
            let drives_id = ui.make_persistent_id("rail_drives_popup");
            let drives_open = ui.memory(|memory| memory.is_popup_open(drives_id));
            let drives_button = svg_icon_button(
                ui,
                &mut self.ui_icons,
                "drive",
                drives_open,
            )
            .on_hover_text(crate::tr("Drive list", "驱动器列表"));
            if drives_button.clicked() {
                ui.memory_mut(|memory| memory.toggle_popup(drives_id));
            }
            // 竖条太窄，菜单必须弹在按钮右侧，否则会盖住下面的收藏按钮，
            // 想切到另一个菜单还得先点空白处。只挪 rect（决定菜单落点），
            // 不动 interact_rect，点击判定照旧。留出的间距还要盖住按钮右侧的
            // 分隔线（item_spacing + 线宽），否则菜单左边缘会压在那条线上。
            let drives_anchor = anchor_to_the_right(&drives_button, ui.spacing().item_spacing.x * 2.0);
            egui::popup_below_widget(
                ui,
                drives_id,
                &drives_anchor,
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    ui.set_min_width(210.0);
                    for drive in &drives {
                        let label_name = drive.name.trim_end_matches('\\');
                        let text = if drive.total > 0 {
                            format!(
                                "{}  {}/{}",
                                label_name,
                                format_capacity(drive.free),
                                format_capacity(drive.total)
                            )
                        } else {
                            crate::tf!("{}  capacity unknown", "{}  容量未知", label_name)
                        };
                        if ui.button(text).on_hover_text(&drive.name).clicked() {
                            drive_target = Some(PathBuf::from(&drive.name));
                        }
                    }
                    ui.separator();
                    if ui.button(crate::tr("Refresh drive list", "刷新驱动器列表")).clicked() {
                        refresh = true;
                    }
                },
            );

            ui.add_space(6.0);

            // ── 收藏栏 ──────────────────────────────────────────────
            let favorites_id = ui.make_persistent_id("rail_favorites_popup");
            let favorites_open = ui.memory(|memory| memory.is_popup_open(favorites_id));
            let favorites_button =
                svg_icon_button(ui, &mut self.ui_icons, "favorites", favorites_open)
                    .on_hover_text(crate::tr("Favorites", "收藏目录"));
            if favorites_button.clicked() {
                ui.memory_mut(|memory| memory.toggle_popup(favorites_id));
            }
            let favorites_anchor =
                anchor_to_the_right(&favorites_button, ui.spacing().item_spacing.x * 2.0);
            egui::popup_below_widget(
                ui,
                favorites_id,
                &favorites_anchor,
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    ui.set_min_width(210.0);
                    if favorites.is_empty() {
                        ui.add_enabled(false, egui::Button::new(crate::tr("(Favorites is empty)", "（收藏栏为空）")));
                    }
                    for (label, path) in &favorites {
                        if ui
                            .button(label.as_str())
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            // 目录不存在时不直接导航，交给调用方在状态栏说明。
                            if path.is_dir() {
                                favorite_target = Some(path.clone());
                            } else {
                                missing_favorite = Some(path.clone());
                            }
                        }
                    }
                },
            );
        });

        if refresh {
            self.drives = refresh_drives();
            self.last_drive_refresh = Instant::now();
        }
        if let Some(path) = drive_target {
            self.navigate_active(path);
        }
        if let Some(path) = favorite_target {
            self.navigate_active(path);
        }
        if let Some(path) = missing_favorite {
            self.set_alert(crate::tf!("Favorite folder no longer exists: {}", "收藏的目录已不存在：{}", path.display()));
        }
    }

    /// 目录/盘符图标：走 Windows 外壳取真实图标（16×16），按路径缓存；
    /// 取不到就缓存 `None`，绘制时退回内置图标。
    fn shell_icon(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
    ) -> Option<egui::TextureHandle> {
        let key = path.to_string_lossy().into_owned();
        if let Some(cached) = self.shell_icons.get(&key) {
            return cached.clone();
        }
        let texture = windows_icons::icon_rgba(path).and_then(|(rgba, width, height)| {
            if width == 0 || height == 0 || rgba.len() != width * height * 4 {
                return None;
            }
            let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
            Some(ctx.load_texture(
                format!("shell-icon:{key}"),
                image,
                egui::TextureOptions::LINEAR,
            ))
        });
        self.shell_icons.insert(key, texture.clone());
        texture
    }

    /// 彻底删除的确认框（对应 Windows 的“确实要永久删除吗”提示）。
    fn draw_delete_confirm(&mut self, ctx: &egui::Context) {
        let Some((paths, describe)) = self.pending_permanent_delete.clone() else {
            return;
        };
        let keyboard = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Y),
                input.key_pressed(egui::Key::N) || input.key_pressed(egui::Key::Escape),
            )
        });
        let mut confirmed = keyboard.0;
        let mut cancelled = keyboard.1;
        egui::Window::new(crate::tr("Confirm deletion", "确认删除"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(crate::tf!("Permanently delete {}?", "确实要永久删除{}吗？", describe));
                ui.add_space(4.0);
                ui.label(crate::tr("This will not move the item to the Recycle Bin and cannot be undone.", "此操作不会移入回收站，且无法撤销。"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(crate::tr("Yes (Y)", "是(Y)")).clicked() {
                        confirmed = true;
                    }
                    if ui.button(crate::tr("No (N)", "否(N)")).clicked() {
                        cancelled = true;
                    }
                });
            });
        if confirmed {
            let result = windows_fileops::delete(&paths, false);
            match result {
                Ok(()) => self.set_info(crate::tf!("Permanently deleted: {}", "已彻底删除：{}", describe)),
                Err(error) => self.set_alert(crate::tf!("Delete failed: {}", "删除失败：{}", error)),
            };
            self.pending_permanent_delete = None;
            let tab = self.panes[self.active_pane].active_mut();
            tab.selected.clear();
            tab.selection_anchor = None;
            let _ = tab.reload();
        } else if cancelled {
            self.pending_permanent_delete = None;
            self.set_info(crate::tr("Deletion canceled", "已取消删除").to_string());
        }
    }

    /// 拖拽过程中：给光标下方的目标分栏描一圈高亮，并让一个小标签跟着光标走，
    /// 明确"现在松手会放到这一栏"。
    fn draw_drag_feedback(&mut self, ctx: &egui::Context) {
        // 松手事件没有落到行上（例如在窗口外松手）时兜底清掉，避免悬浮标签残留。
        if self.drag_payload.is_some() && !ctx.input(|input| input.pointer.primary_down()) {
            self.drag_payload = None;
        }
        let pointer = ctx.input(|input| input.pointer.interact_pos());
        let visuals = ctx.style().visuals.clone();
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drag_feedback"));
        let painter = ctx.layer_painter(layer);
        // 只有真的在拖拽时才描落点的边；松手后这个提示必须消失。
        let target = match (&self.drag_payload, pointer) {
            (Some(payload), Some(pos)) => resolve_drop_target(
                &self.pane_drop_zones,
                pos,
                payload.pane,
                payload,
            ),
            _ => None,
        };
        if let Some(target) = &target {
            painter.rect_stroke(
                target.rect.shrink(1.0),
                2.0,
                egui::Stroke::new(2.0_f32, visuals.selection.bg_fill),
            );
            // 行/面包屑这类精确落点再铺一层淡色，和"整栏"区分开。
            if target.inner {
                painter.rect_filled(target.rect.shrink(1.0), 2.0, visuals.selection.bg_fill.gamma_multiply(0.22));
            }
        }
        let Some(payload) = &self.drag_payload else {
            return;
        };
        let Some(pos) = pointer else { return };
        // 精确落点时把目标目录名补在标签后面，松手前就能看清会放进哪里。
        let label = match &target {
            Some(target) if target.inner => format!(
                "{} → {}",
                payload.label,
                path_display_name(&target.path)
            ),
            _ => payload.label.clone(),
        };
        let font = egui::FontId::proportional(13.0);
        let color = visuals.strong_text_color();
        let galley = painter.layout_no_wrap(label, font, color);
        let rect = egui::Rect::from_min_size(
            pos + Vec2::new(14.0, 12.0),
            galley.size() + Vec2::new(12.0, 8.0),
        );
        painter.rect_filled(rect, 4.0, visuals.window_fill());
        painter.rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, visuals.window_stroke().color));
        painter.galley(rect.min + Vec2::new(6.0, 4.0), galley, color);
    }

    /// 拖拽落下后的确认框：复制 / 移动 / 取消，默认按钮是「复制」，
    /// 所以直接回车就是复制，Esc 取消。
    fn draw_transfer_confirm(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_transfer.clone() else {
            return;
        };
        let (enter, escape) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Escape),
            )
        });
        // Some(false) = 复制，Some(true) = 移动，None = 还没决定。
        let mut action: Option<bool> = if enter { Some(false) } else { None };
        let mut cancelled = escape;
        egui::Window::new(crate::tr("Drag and drop", "拖拽操作"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(crate::tf!("Move or copy {} into the folder below?", "要把{}放到下面的目录吗？", pending.describe));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(crate::tf!("Destination: {}", "目标：{}", pending.dest_dir.display()))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    // 默认按钮：用选中色填充，回车即触发。
                    let fill = ui.visuals().selection.bg_fill;
                    let text_color = ui.visuals().selection.stroke.color;
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(crate::tr("Copy", "复制")).color(text_color))
                                .fill(fill),
                        )
                        .on_hover_text(crate::tr("Enter", "回车"))
                        .clicked()
                    {
                        action = Some(false);
                    }
                    if ui.button(crate::tr("Move", "移动")).clicked() {
                        action = Some(true);
                    }
                    if ui.button(crate::tr("Cancel", "取消")).clicked() {
                        cancelled = true;
                    }
                });
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(crate::tr("Enter = Copy · Esc = Cancel", "回车 = 复制 · Esc = 取消"))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
            });
        if let Some(is_move) = action {
            let (done, failures) = transfer_paths(&pending.sources, &pending.dest_dir, is_move);
            let verb = if is_move { crate::tr("Move", "移动") } else { crate::tr("Copy", "复制") };
            let mut message = crate::tf!("{} {} items to {}", "已{} {} 个到 {}", verb, done, pending.dest_dir.display());
            if !failures.is_empty() {
                message.push_str(&crate::tf!(", {} failed ({})", "，失败 {} 个（{}）", failures.len(),
                    failures[0]));
            }
            if failures.is_empty() {
                self.set_info(message);
            } else {
                self.set_alert(message);
            }
            // 目标目录必刷；移动时源目录也要刷。
            let mut affected: Vec<PathBuf> = vec![pending.dest_dir.clone()];
            if is_move {
                affected.extend(
                    pending
                        .sources
                        .iter()
                        .filter_map(|path| path.parent().map(Path::to_path_buf)),
                );
            }
            for pane in &mut self.panes {
                let path = pane.active_tab().path.clone();
                if affected.contains(&path) {
                    let _ = pane.active_mut().reload();
                }
            }
            self.pending_transfer = None;
        } else if cancelled {
            self.pending_transfer = None;
            self.set_info(crate::tr("Drag canceled", "已取消拖拽").to_string());
        }
    }

    /// 关于窗口：显示版本、构建信息、技术栈与许可。
    /// 关闭走标题栏 X / Esc / 关闭按钮；两个居中窗口互斥，不会互相盖住。
    fn draw_about(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let mut close = escape;
        // 用局部副本交给 Window::open，避免 `&mut self.about_open` 与闭包里
        // `&mut self.ui_icons` 同时借用 self；收尾时再同步回字段。
        let mut open = true;
        let _ = egui::Window::new(default_size_window_title("About Rufdir", "关于 Rufdir"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size([420.0, 372.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    svg_icon_still(ui, &mut self.ui_icons, "about", 48.0);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("Rufdir").size(24.0).strong());
                        ui.label(
                            egui::RichText::new(format!(
                                "{} {}",
                                crate::tr("Version", "版本"),
                                env!("CARGO_PKG_VERSION")
                            ))
                            .color(ui.visuals().weak_text_color()),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.label(crate::tr(
                    "A fast dual-pane file manager for Windows, with multi-tab browsing, drag-and-drop transfers and fully persisted UI state.",
                    "一款面向 Windows 的双栏文件管理器，支持多标签浏览、拖拽传输与界面状态完整持久化。",
                ));
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                egui::Grid::new("about_info_grid")
                    .num_columns(2)
                    .spacing([16.0, 5.0])
                    .show(ui, |ui| {
                        let rows: [(&str, String); 7] = [
                            (crate::tr("Version", "版本"), env!("CARGO_PKG_VERSION").to_string()),
                            (crate::tr("Build date", "构建日期"), "2026-12-02".to_string()),
                            (crate::tr("Platform", "运行平台"), "Windows (x64)".to_string()),
                            (crate::tr("Built with", "技术栈"), "Rust · eframe / egui 0.29.1".to_string()),
                            (
                                crate::tr("UI font", "界面字体"),
                                format!(
                                    "{} · {} px",
                                    font_display_name(&self.config_current.font),
                                    self.config_current.font_size
                                ),
                            ),
                            (crate::tr("License", "许可协议"), "MIT".to_string()),
                            (crate::tr("Copyright", "版权所有"), "© 2026 David Duan".to_string()),
                        ];
                        for (key, value) in rows {
                            ui.label(egui::RichText::new(key).strong());
                            ui.label(value);
                            ui.end_row();
                        }
                    });
                // 底部按钮栏：bottom_up 让关闭按钮贴住窗口下沿。
                ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(crate::tr("Close", "关闭")).clicked() {
                            close = true;
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(crate::tr(
                            "Esc = Close · Built with eframe / egui",
                            "Esc = 关闭 · 基于 eframe / egui 构建",
                        ))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                    );
                });
            });
        if close || !open {
            self.about_open = false;
        }
    }

    /// 系统配置窗口：草稿值 →「应用」立即生效但不写盘 /「保存」生效并写盘
    /// /「取消」回滚到已保存的配置。窗口右下角三个按钮。
    fn draw_system_config(&mut self, ctx: &egui::Context) {
        if !self.config_open {
            return;
        }
        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let mut apply = false;
        let mut save = false;
        let mut cancel = escape;
        // 窗口尺寸只跟「已生效字号」走，与草稿字号完全脱钩：拖动滑块、来回调
        // 字号时窗口纹丝不动；只有「应用 / 保存 / 取消」真正改变界面字号时，
        // 窗口才按同一比例调整，避免大字号下内容被裁掉。
        let scale = (f32::from(self.config_current.font_size) / f32::from(FONT_SIZE_DEFAULT))
            .clamp(0.9, 2.0);
        egui::Window::new(default_size_window_title("System Settings", "系统配置"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            // 明确固定尺寸：窗口高度未定时，跨轴居中的布局会把窗口撑到
            // 接近整个屏幕高，按钮也会落到正中而不是右下角。
            // 不显示标题栏的 X：关闭一律走「取消」按钮或 Esc，语义单一。
            .fixed_size([460.0 * scale, 400.0 * scale])
            .show(ctx, |ui| {
                // 按钮栏固定在窗口底部，不参与内容滚动：任何字号、任何内容
                // 高度下「应用 / 保存 / 取消」都可见可点。
                // 面板会记住上次的高度；把生效字号并入 Id，字号变化后重新
                // 按新字形计算，避免从 32px 回到 16px 时底部留一大块空白。
                let footer_id = egui::Id::new("system_config_footer")
                    .with(self.config_current.font_size);
                egui::TopBottomPanel::bottom(footer_id)
                    .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(0.0, 6.0)))
                    .show_inside(ui, |ui| {
                        ui.label(
                            egui::RichText::new(crate::tr(
                                "Apply = take effect now without saving · Save = apply and save · Esc = Cancel",
                                "应用 = 立即生效但不写入配置文件 · 保存 = 生效并写入 · Esc = 取消",
                            ))
                            .small()
                            .color(ui.visuals().weak_text_color()),
                        );
                        // right_to_left 布局下先添加的按钮靠右，视觉顺序仍是
                        //「应用 / 保存 / 取消」。
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(crate::tr("Cancel", "取消")).clicked() {
                                cancel = true;
                            }
                            if ui.button(crate::tr("Save", "保存")).clicked() {
                                save = true;
                            }
                            if ui.button(crate::tr("Apply", "应用")).clicked() {
                                apply = true;
                            }
                        });
                    });
                // 上半部分可滚动：在窗口里「应用」了更大的字号、内容超过固定
                // 尺寸时也不会裁掉控件或盖住按钮。常规字号下内容放得下，
                // 不会出现滚动条。
                egui::CentralPanel::default()
                    .frame(egui::Frame::none())
                    .show_inside(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // 控件顺序：语言 → 字体 / 字号 → 显示隐藏 / 系统文件。
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(crate::tr("Language", "语言"))
                                            .strong(),
                                    );
                                    // 选项来自 Language::ALL：以后加语言只需扩充那个数组，这里不用改。
                                    egui::ComboBox::from_id_salt("system_language")
                                        .selected_text(self.config_draft.language.label())
                                        .width(140.0)
                                        .show_ui(ui, |ui| {
                                            for language in Language::ALL {
                                                ui.selectable_value(
                                                    &mut self.config_draft.language,
                                                    language,
                                                    language.label(),
                                                );
                                            }
                                        });
                                });
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(crate::tr(
                                        "Takes effect on the whole interface after Apply or Save.",
                                        "应用或保存后整个界面立即切换。",
                                    ))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(10.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(crate::tr("Appearance", "外观"))
                                        .strong(),
                                );
                                ui.add_space(6.0);
                                let selected_font = font_display_name(&self.config_draft.font);
                                ui.horizontal(|ui| {
                                    ui.label(crate::tr("Font", "字体"));
                                    // 选项来自系统字体目录的完整扫描结果，通常上百项，
                                    // 因此弹出列表自带滚动区域；显示字体文件里的完整名称。
                                    egui::ComboBox::from_id_salt("system_font")
                                        .selected_text(selected_font)
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            egui::ScrollArea::vertical()
                                                .max_height(260.0)
                                                .auto_shrink([false, false])
                                                .show(ui, |ui| {
                                                    for font in system_fonts() {
                                                        ui.selectable_value(
                                                            &mut self.config_draft.font,
                                                            font.id.clone(),
                                                            font.label.as_str(),
                                                        );
                                                    }
                                                });
                                        });
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(crate::tr("Font size", "字体大小"));
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.config_draft.font_size,
                                            FONT_SIZE_MIN..=FONT_SIZE_MAX,
                                        )
                                        .suffix(" px"),
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(crate::tr(
                                        "Shows each font's full name from its name table, sorted alphabetically; fonts without a readable name fall back to the file name. Default: Microsoft YaHei on Chinese Windows, Segoe UI otherwise. Takes effect after Apply or Save.",
                                        "按字体文件 name 表里的完整名称显示并排序；少数读不到名称的字体回退到文件名。中文系统默认微软雅黑，其它系统默认 Segoe UI；应用或保存后生效。",
                                    ))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(12.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(crate::tr("File list", "文件列表"))
                                        .strong(),
                                );
                                ui.add_space(6.0);
                                ui.checkbox(
                                    &mut self.config_draft.show_hidden_system,
                                    crate::tr("Show hidden / system files", "显示隐藏 / 系统文件"),
                                );
                                ui.label(
                                    egui::RichText::new(crate::tr(
                                        "When enabled, directories with Hidden or System attributes are shown in the file list; when disabled they are filtered out.",
                                        "开启后，带隐藏或系统属性的目录会显示在文件列表中；关闭时自动过滤。",
                                    ))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                            });
                    });
            });
        if apply {
            self.apply_system_config(ctx, false);
        } else if save {
            self.apply_system_config(ctx, true);
            self.config_open = false;
        } else if cancel {
            self.cancel_system_config(ctx);
            self.config_open = false;
        }
    }

    /// 让草稿值生效；`persist = true` 时同时写回配置文件。
    fn apply_system_config(&mut self, ctx: &egui::Context, persist: bool) {
        let config = self.config_draft.clone();
        let previous = self.config_current.clone();
        let font_ok = self.apply_font_settings(ctx, &config);
        let mut reload = false;
        if config.show_hidden_system != previous.show_hidden_system {
            set_show_hidden_system(config.show_hidden_system);
            reload = true;
        }
        self.config_current = config.clone();
        if config.language != previous.language {
            set_language(config.language);
            self.refresh_localized_views();
        }
        if reload {
            self.reload_all_tabs();
        }
        if !font_ok {
            self.set_alert(crate::tr(
                "No usable font file found; the previous font is kept.",
                "未找到可用字体文件，已保留原字体。",
            ));
        } else if persist {
            self.config_saved = config;
            self.persist_config();
            self.set_info(crate::tr("System settings saved", "系统配置已保存"));
        } else {
            self.set_info(crate::tr(
                "System settings applied (not saved to config file)",
                "系统配置已应用（未保存到配置文件）",
            ));
        }
    }

    /// 取消：丢弃草稿，并撤销本次「应用」带来的临时改动，回到已保存的配置。
    fn cancel_system_config(&mut self, ctx: &egui::Context) {
        let config = self.config_saved.clone();
        let previous = self.config_current.clone();
        let font_ok = self.apply_font_settings(ctx, &config);
        let mut reload = false;
        if config.show_hidden_system != previous.show_hidden_system {
            set_show_hidden_system(config.show_hidden_system);
            reload = true;
        }
        self.config_current = config.clone();
        if config.language != previous.language {
            set_language(config.language);
            self.refresh_localized_views();
        }
        self.config_draft = config;
        if reload {
            self.reload_all_tabs();
        }
        if font_ok {
            self.set_info(crate::tr(
                "System settings changes canceled",
                "已取消系统配置修改",
            ));
        } else {
            self.set_alert(crate::tr(
                "No usable font file found; the previous font is kept.",
                "未找到可用字体文件，已保留原字体。",
            ));
        }
    }

    /// 应用字体与字号：两者都能在运行时切换，不必重启。返回是否找到可用字体。
    fn apply_font_settings(&mut self, ctx: &egui::Context, config: &SystemConfig) -> bool {
        let font_changed = config.font != self.config_current.font;
        let size_changed = config.font_size != self.config_current.font_size;
        let mut font_ok = true;
        if font_changed {
            font_ok = install_chinese_font(ctx, &font_candidates_for(&config.font));
            // 字形宽度变了，行缓存里的排版结果必须按新字体重建。
            self.invalidate_row_caches();
            ctx.request_repaint();
        }
        if size_changed {
            install_font_size(ctx, f32::from(config.font_size));
        }
        font_ok
    }

    /// 字体或语言切换后丢弃行缓存，让文字按新字形重新排版。
    fn invalidate_row_caches(&mut self) {
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                tab.row_cache = None;
            }
        }
    }

    /// 语言切换后刷新那些缓存了文案的视图（驱动器类型名、虚拟标签标题）。
    fn refresh_localized_views(&mut self) {
        self.drives = refresh_drives();
        for (label, _) in &mut self.favorites {
            *label = favorite_label_for(label, self.config_current.language);
        }
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                if tab.source == TabSource::Drives {
                    tab.title = crate::tr("Drives", "驱动器").to_string();
                }
                // 行缓存里存着「Folder」这类文字，重建后才会用新语言。
                tab.row_cache = None;
            }
        }
    }

    /// 配置变化后刷新所有分栏、所有标签页里缓存的目录内容。
    fn reload_all_tabs(&mut self) {
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                let _ = tab.reload();
            }
        }
    }

    /// 面包屑 "…" 的层级下拉：列出被折叠的各级路径，点击即跳转。
    fn draw_crumb_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.crumb_menu.take() else {
            return;
        };
        let (pointer_pos, clicked, escape) = ctx.input(|input| {
            (
                input.pointer.interact_pos(),
                input.pointer.any_click(),
                input.key_pressed(egui::Key::Escape),
            )
        });
        let mut keep = !escape;
        let mut nav_target: Option<PathBuf> = None;
        let area = egui::Area::new(egui::Id::new("crumb_more_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(menu.pos)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(160.0);
                    for (label, target) in &menu.items {
                        if ui.selectable_label(false, label).clicked() {
                            nav_target = Some(target.clone());
                        }
                    }
                });
            });
        let area_rect = area.response.rect;
        if let Some(path) = nav_target {
            if let Err(error) = self.panes[menu.pane].active_mut().navigate(path) {
                self.set_alert(error.to_string());
            }
            self.active_pane = menu.pane;
            keep = false;
        } else if clicked && keep {
            // 点在菜单外、也不在 "…" 上时关闭（点 "…" 本身不算外部）。
            let inside = pointer_pos
                .map_or(false, |pos| area_rect.contains(pos) || menu.anchor.contains(pos));
            if !inside {
                keep = false;
            }
        }
        if keep {
            self.crumb_menu = Some(menu);
        }
    }

    fn draw_pane(&mut self, pane_index: usize, ui: &mut egui::Ui) {
        // 每个分栏使用固定分配到的矩形，超出的内容由各自内部的滚动条处理，
        // 不允许长文件名把相邻分栏撑宽。
        let pane_rect = ui.max_rect();
        ui.set_clip_rect(pane_rect);

        // 点击分栏内的任意位置（标签、按钮、文件、空白处）都把它设为当前分栏。
        // 用分栏矩形做命中判断，比逐个控件挂 activate 标记更完整。
        let (primary_clicked, secondary_clicked, pointer_pos) = ui.input(|input| {
            (
                input.pointer.primary_clicked(),
                input.pointer.secondary_clicked(),
                input.pointer.interact_pos(),
            )
        });
        if (primary_clicked || secondary_clicked)
            && pointer_pos.map_or(false, |pos| pane_rect.contains(pos))
        {
            self.active_pane = pane_index;
        }
        let is_active = pane_index == self.active_pane;

        // 非当前分栏：选中背景与选中文件的文字淡化，标签文字保持正常颜色。
        // egui 的 SelectableLabel 选中态背景/文字完全取自 visuals.selection，
        // 因此按分栏覆盖即可同时作用于标签栏和文件列表。这里的 ui 是各栏
        // 独立的子 Ui，样式修改不会串到其它分栏；每帧都会从默认样式重建，
        // 分栏重新成为当前栏时会自动恢复完整的选中高亮。
        let faded_tab_colors = if is_active {
            None
        } else {
            let (faded_bg, faded_text, normal_text, selected_text) = {
                let visuals = ui.visuals();
                (
                    mix_color(visuals.selection.bg_fill, visuals.panel_fill, 0.72),
                    mix_color(
                        visuals.selection.stroke.color,
                        visuals.widgets.inactive.text_color(),
                        0.80,
                    ),
                    visuals.widgets.inactive.text_color(),
                    visuals.selection.stroke.color,
                )
            };
            let selection = &mut ui.visuals_mut().selection;
            selection.bg_fill = faded_bg;
            selection.stroke.color = faded_text;
            // (未选中标签文字色, 选中标签文字色)：与获得焦点时一致，不淡化。
            Some((normal_text, selected_text))
        };

        // 本程序标记剪切的条目在列表中淡化显示（Windows 的 ghosted 效果）。
        let cut_paths = self.cut_paths.clone();
        // 右键标签需要判断是否已在收藏栏，先取一份路径清单（条目很少，开销可忽略）。
        let favorite_paths: Vec<PathBuf> =
            self.favorites.iter().map(|(_, path)| path.clone()).collect();

        ui.vertical(|ui| {
            let mut select_tab = None;
            let mut close_tab = None;
            let mut add_tab = false;
            let mut add_favorite = None;
            let mut activate = false;
            {
                let pane = &self.panes[pane_index];
                // 先按分栏可用宽度与标签数量定出统一的宽度上限，避免后面的标签
                // 因为前面的标签已经占位而被越挤越窄。
                let bar_width = ui.available_width();
                let tab_max = tab_width_limit(bar_width, pane.tabs.len());
                ui.horizontal(|ui| {
                    for (index, tab) in pane.tabs.iter().enumerate() {
                        // 非当前分栏的标签背景淡化呈现"失去焦点"，但文字颜色不变；
                        // 当前分栏保持完整的选中高亮。
                        let label = match faded_tab_colors {
                            Some((normal_text, selected_text)) => {
                                let color = if index == pane.active {
                                    selected_text
                                } else {
                                    normal_text
                                };
                                egui::RichText::new(tab.title.as_str()).color(color)
                            }
                            None => egui::RichText::new(tab.title.as_str()),
                        };
                        let response =
                            tab_label(ui, label, tab.title.as_str(), index == pane.active, tab_max);
                        if response.clicked() {
                            select_tab = Some(index);
                            activate = true;
                        }
                        if response.middle_clicked() {
                            close_tab = Some(index);
                            activate = true;
                        }
                        // 右键标签：把该标签所在的文件夹加入收藏栏。
                        // 已在收藏栏中时给出禁用态提示，避免重复添加。
                        // 驱动器列表是虚拟视图，没有可收藏的目录。
                        let is_drives = tab.source == TabSource::Drives;
                        let already = is_drives || favorite_paths.iter().any(|item| item == &tab.path);
                        response.context_menu(|ui| {
                            let text = if is_drives {
                                crate::tr("The drive list cannot be added to favorites", "驱动器列表不能加入收藏")
                            } else if already {
                                crate::tr("Already in favorites", "已在收藏栏中")
                            } else {
                                crate::tr("Add to favorites", "添加到收藏栏")
                            };
                            if ui.add_enabled(!already, egui::Button::new(text)).clicked() {
                                add_favorite = Some(tab.path.clone());
                                ui.close_menu();
                            }
                        });
                    }
                    let blank_height = ui.spacing().interact_size.y;
                    let blank_width = ui.available_width().max(24.0);
                    let blank = ui.allocate_response(
                        Vec2::new(blank_width, blank_height),
                        egui::Sense::click(),
                    );
                    if blank.double_clicked() {
                        add_tab = true;
                        activate = true;
                    }
                    blank
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(crate::tr("Double-click to open a tab", "双击新建标签"));
                });
            }
            if activate {
                self.active_pane = pane_index;
            }
            if let Some(index) = select_tab {
                self.panes[pane_index].active = index;
            }
            if let Some(index) = close_tab {
                self.panes[pane_index].close_tab(index);
            }
            if let Some(path) = add_favorite {
                self.add_favorite_path(path);
            }
            if add_tab {
                self.panes[pane_index].new_tab_like_active();
            }

            let mut message = None;
            let mut activate = false;
            let mut edit_focused = false;
            let mut edit_id = None;
            let mut edit_rect = None;
            let mut crumb_request: Option<(egui::Rect, Vec<(String, PathBuf)>)> = None;
            // 面包屑的每一级也是拖拽落点：拖到某一级就放进那个目录。
            let mut crumb_drops: Vec<(egui::Rect, PathBuf)> = Vec::new();
            {
                let tab = self.panes[pane_index].active_mut();
                ui.horizontal(|ui| {
                    if ui.button("←").clicked() {
                        if let Err(error) = tab.back() {
                            message = Some(error.to_string());
                        }
                        activate = true;
                    }
                    if ui.button("→").clicked() {
                        if let Err(error) = tab.forward() {
                            message = Some(error.to_string());
                        }
                        activate = true;
                    }
                    if ui.button("↑").clicked() {
                        if let Err(error) = tab.go_up() {
                            message = Some(error.to_string());
                        }
                        activate = true;
                    }
                    if ui.button("⟳").clicked() {
                        if let Err(error) = tab.reload() {
                            message = Some(error.to_string());
                        }
                        activate = true;
                    }
                    if tab.path_editing {
                        // 输入框模式：右键面包屑进入，回车跳转，Esc 或点击别处取消。
                        // 右侧留 8px，与面包屑模式保持一致的右缩进。
                        let edit_width = (ui.available_width() - ADDRESS_BAR_RIGHT_GAP).max(120.0);
                        let response = ui.add(
                            TextEdit::singleline(&mut tab.path_input)
                                .desired_width(edit_width)
                                .hint_text(crate::tr("Enter a folder path and press Enter", "输入文件夹路径，回车跳转")),
                        );
                        if tab.path_edit_focus {
                            response.request_focus();
                            tab.path_edit_focus = false;
                        }
                        edit_focused = response.has_focus();
                        edit_id = Some(response.id);
                        edit_rect = Some(response.rect);
                        let enter = response.lost_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter));
                        let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                        if enter {
                            let path = resolve_path(&tab.path_input, &tab.path);
                            match tab.navigate(path) {
                                Ok(()) => tab.path_editing = false,
                                Err(error) => message = Some(error.to_string()),
                            }
                            activate = true;
                        } else if escape || response.lost_focus() {
                            // 取消编辑，恢复显示当前路径的原始文本。
                            tab.path_editing = false;
                            tab.path_input = tab.path.to_string_lossy().into_owned();
                        }
                    } else {
                        // 面包屑模式：逐段点击跳转，任意位置右键切换为输入框。
                        // 路径过长时优先保留末几级，前面的层级折叠成 "…"，点击 "…" 选择被折叠的层级。
                        // 右侧留一点缩进，不让地址栏直接顶到分栏右边界。
                        let bar_width =
                            (ui.available_width() - ADDRESS_BAR_RIGHT_GAP).max(60.0);
                        let (rect, bar_response) = ui.allocate_exact_size(
                            Vec2::new(bar_width, ui.spacing().interact_size.y),
                            egui::Sense::click(),
                        );
                        let visuals = ui.style().visuals.clone();
                        ui.painter().rect_filled(rect, 3.0, visuals.extreme_bg_color);
                        ui.painter().rect_stroke(
                            rect,
                            3.0,
                            visuals.widgets.noninteractive.bg_stroke,
                        );
                        let font_id = egui::TextStyle::Button.resolve(ui.style());
                        let text_color = visuals.widgets.inactive.text_color();
                        let hover_fill = visuals.widgets.hovered.weak_bg_fill;
                        let separator_color = visuals.weak_text_color();
                        let segments = if tab.source == TabSource::Drives {
                            // 驱动器列表没有层级，地址栏只显示一个不可跳转的标题。
                            vec![(crate::tr("Drives", "驱动器").to_string(), PathBuf::new())]
                        } else {
                            breadcrumb_segments(&tab.path)
                        };
                        // 先排版好每一段，用于判断在可用宽度内能放下末几级。
                        let mut galleys = Vec::with_capacity(segments.len());
                        let mut widths = Vec::with_capacity(segments.len());
                        for (label, _) in &segments {
                            let galley = ui.fonts(|fonts| {
                                fonts.layout_no_wrap(label.clone(), font_id.clone(), text_color)
                            });
                            widths.push(galley.size().x + 8.0);
                            galleys.push(galley);
                        }
                        let separator_width = 14.0;
                        let ellipsis_galley = ui.fonts(|fonts| {
                            fonts.layout_no_wrap("…".to_string(), font_id.clone(), separator_color)
                        });
                        let ellipsis_width = ellipsis_galley.size().x + 10.0;
                        let avail = (rect.width() - 12.0).max(24.0);
                        let total: f32 = widths.iter().sum::<f32>()
                            + separator_width * segments.len().saturating_sub(1) as f32;
                        // first：仍然显示的第一段下标；ellipsis：前面有被折叠的层级。
                        let mut first = 0usize;
                        let mut ellipsis = total > avail;
                        if ellipsis {
                            let mut used = ellipsis_width;
                            first = segments.len();
                            let mut index = segments.len();
                            while index > 0 {
                                index -= 1;
                                // 至少保留最后一级，即使放不下也不能整条空着。
                                if first < segments.len() && used + widths[index] + separator_width > avail {
                                    break;
                                }
                                used += widths[index] + separator_width;
                                first = index;
                            }
                            // 没有折叠任何层级时没必要显示 "…"。
                            ellipsis = first > 0;
                        }
                        let mut x = rect.left() + 6.0;
                        let mut nav_target: Option<PathBuf> = None;
                        if ellipsis {
                            let ellipsis_rect = egui::Rect::from_min_size(
                                egui::pos2(x, rect.top() + 1.0),
                                Vec2::new(ellipsis_width, rect.height() - 2.0),
                            );
                            let response = ui
                                .interact(
                                    ellipsis_rect,
                                    egui::Id::new(("crumb_more", pane_index)),
                                    egui::Sense::click(),
                                )
                                .on_hover_text(crate::tf!("Expand {} collapsed path level(s)", "展开被折叠的 {} 级路径", first));
                            if response.hovered() {
                                ui.painter().rect_filled(ellipsis_rect, 3.0, hover_fill);
                            }
                            ui.painter().text(
                                egui::pos2(ellipsis_rect.center().x, rect.center().y),
                                egui::Align2::CENTER_CENTER,
                                "…",
                                font_id.clone(),
                                separator_color,
                            );
                            if response.clicked() {
                                crumb_request = Some((ellipsis_rect, segments[..first].to_vec()));
                                activate = true;
                            }
                            x += ellipsis_width;
                        }
                        for index in first..segments.len() {
                            let (_, target) = &segments[index];
                            if index > first || ellipsis {
                                ui.painter().text(
                                    egui::pos2(x + 6.0, rect.center().y),
                                    egui::Align2::CENTER_CENTER,
                                    "›",
                                    font_id.clone(),
                                    separator_color,
                                );
                                x += separator_width;
                            }
                            let galley = galleys[index].clone();
                            let segment_width = widths[index];
                            let segment_rect = egui::Rect::from_min_size(
                                egui::pos2(x, rect.top() + 1.0),
                                Vec2::new(segment_width, rect.height() - 2.0),
                            );
                            let response = ui.interact(
                                segment_rect,
                                egui::Id::new(("crumb", pane_index, index, target.clone())),
                                egui::Sense::click(),
                            );
                            if response.hovered() {
                                ui.painter().rect_filled(segment_rect, 3.0, hover_fill);
                            }
                            ui.painter().galley(
                                egui::pos2(x + 4.0, rect.center().y - galley.size().y * 0.5),
                                galley,
                                text_color,
                            );
                            if response.clicked() && !target.as_os_str().is_empty() {
                                nav_target = Some(target.clone());
                                activate = true;
                            }
                            if !target.as_os_str().is_empty() {
                                crumb_drops.push((segment_rect, target.clone()));
                            }
                            if response.secondary_clicked() {
                                tab.path_editing = true;
                                tab.path_edit_focus = true;
                                tab.path_input = tab.path.to_string_lossy().into_owned();
                            }
                            x += segment_width;
                        }
                        // 面包屑空白处右键同样切换到输入框。
                        if bar_response.secondary_clicked() {
                            tab.path_editing = true;
                            tab.path_edit_focus = true;
                            tab.path_input = tab.path.to_string_lossy().into_owned();
                        }
                        if let Some(path) = nav_target {
                            if let Err(error) = tab.navigate(path) {
                                message = Some(error.to_string());
                            }
                            activate = true;
                        }
                    }
                });
            }
            self.path_edit_focused = edit_focused;
            self.path_edit_id = edit_id;
            self.path_edit_rect = edit_rect;
            if let Some((anchor, items)) = crumb_request {
                self.crumb_menu = Some(CrumbMenu {
                    pane: pane_index,
                    anchor,
                    pos: egui::pos2(anchor.left(), anchor.bottom() + 2.0),
                    items,
                });
            }
            if activate {
                self.active_pane = pane_index;
            }
            if let Some(message) = message {
                self.set_alert(message);
            }

            let mut sort_column = None;
            {
                let tab = self.panes[pane_index].active_tab();
                ui.horizontal(|ui| {
                    if ui.button(tab.sort_label(SortColumn::Name, crate::tr("Name", "名称"))).clicked() {
                        sort_column = Some(SortColumn::Name);
                    }
                    if ui.button(tab.sort_label(SortColumn::Size, crate::tr("Size", "大小"))).clicked() {
                        sort_column = Some(SortColumn::Size);
                    }
                    if ui.button(tab.sort_label(SortColumn::Modified, crate::tr("Modified", "修改时间"))).clicked() {
                        sort_column = Some(SortColumn::Modified);
                    }
                    // 项目数量与选中信息统一由分栏底部状态栏展示，这里不再重复。
                });
            }
            if let Some(column) = sort_column {
                self.panes[pane_index].active_mut().toggle_sort(column);
            }
            ui.separator();

            let mut icon_specs = Vec::new();
            {
                let tab = self.panes[pane_index].active_tab();
                let mut seen = HashSet::new();
                for entry in &tab.entries {
                    let key = icon_key(entry);
                    if seen.insert(key.clone()) {
                        icon_specs.push((key, entry.path.clone()));
                    }
                }
            }
            // 真实图标交给后台线程提取；UI 线程只提交请求，不等待 Shell 调用。
            // 默认图标已经在 poll_icons 中加载，所以目录切换时不会卡顿。
            for (key, path) in icon_specs {
                if self.loaded_real_icons.contains(&key) || self.pending_icons.contains(&key) {
                    continue;
                }
                self.pending_icons.insert(key.clone());
                if self.icon_request_tx.send((key.clone(), path)).is_err() {
                    self.pending_icons.remove(&key);
                }
            }

            let mut open_path = None;
            let mut open_file = None;
            let mut context_target = None;
            let mut primary_index = None;
            let mut secondary_index = None;
            let mut clear_selection = false;
            let mut activate = false;
            // 拖拽：本帧开始的拖拽（源路径 + 悬浮标签）、是否本帧松手，
            // 以及本栏可用的落点（整栏背景 + 文件夹行/面包屑级别）。
            let mut drag_start: Option<(Vec<PathBuf>, String)> = None;
            let mut drag_released = false;
            let mut drop_zone: Option<(egui::Rect, PathBuf)> = None;
            let mut drop_targets: Vec<(egui::Rect, PathBuf)> = crumb_drops;
            // 点击时的修饰键：egui 事件里的修饰键在 Windows 上并不可靠，
            // 与快捷键保持一致，直接读取物理键盘状态。
            let (ctrl_click, shift_click) = ui.input(|input| {
                (
                    input.focused && windows_api::key_down(0x11),
                    input.focused && windows_api::key_down(0x10),
                )
            });
            // 排版缓存只在目录内容 / 缩放变化时重建，不再每帧重新量文字。
            // 先建缓存：底部状态栏要用缓存里的检索键统计过滤后的可见条数。
            {
                let tab = self.panes[pane_index].active_mut();
                tab.ensure_row_cache(ui);
            }
            // 分栏底部状态栏：先占住底部空间，再画文件列表。列表是
            // `auto_shrink([false,false])` 会吃掉整块剩余高度，否则状态栏会被顶出可视区。
            {
                let tab = self.panes[pane_index].active_tab();
                let item_count = tab.entries.len();
                let mut selected_count = 0usize;
                let mut selected_dirs = 0usize;
                let mut selected_bytes = 0u64;
                for &index in &tab.selected {
                    let Some(entry) = tab.entries.get(index) else {
                        continue;
                    };
                    selected_count += 1;
                    if entry.is_dir {
                        selected_dirs += 1;
                    } else {
                        selected_bytes += entry.size;
                    }
                }
                let text = if selected_count == 0 {
                    crate::tf!("{item_count} items", "{item_count} 个项目")
                } else if selected_dirs == 0 {
                    crate::tf!("{selected_count} items selected · total {} · {item_count} items in all", "已选中 {selected_count} 个项目 · 合计 {} · 共 {item_count} 个项目", format_bytes(selected_bytes))
                } else {
                    // 文件夹的大小不在这里统计（要递归遍历，代价太大），单独说明数量。
                    crate::tf!("{selected_count} items selected ({selected_dirs} folders) · files total {} · {item_count} items in all", "已选中 {selected_count} 个项目（含 {selected_dirs} 个文件夹）· 文件合计 {} · 共 {item_count} 个项目", format_bytes(selected_bytes))
                };

                // 快速过滤输入框只出现在「当前选中的文件列表栏」底部状态栏。
                let show_filter = is_active && self.filter_open;
                let query = if show_filter {
                    self.filter_query.to_lowercase()
                } else {
                    String::new()
                };
                let visible_count = if show_filter {
                    tab.row_cache.as_ref().map_or(0, |cache| {
                        cache
                            .rows
                            .iter()
                            .filter(|row| crate::filter_matches(&row.search_key, &query))
                            .count()
                    })
                } else {
                    item_count
                };
                let query_mut = &mut self.filter_query;
                let focus_pending = &mut self.filter_focus_pending;
                let edit_rect = &mut self.filter_edit_rect;
                let mut close_clicked = false;
                egui::TopBottomPanel::bottom(egui::Id::new(("pane_status", pane_index)))
                    .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(2.0, 2.0)))
                    .show_inside(ui, |ui| {
                        if show_filter {
                            ui.horizontal(|ui| {
                                let response = ui.add_sized(
                                    [170.0, 20.0],
                                    TextEdit::singleline(query_mut)
                                        .id(filter_edit_id())
                                        .hint_text(crate::tr("Filter files…", "过滤文件…")),
                                );
                                *edit_rect = Some(response.rect);
                                if *focus_pending {
                                    response.request_focus();
                                    *focus_pending = false;
                                }
                                if ui.small_button("×")
                                    .on_hover_text(crate::tr(
                                        "Close filter (Esc)",
                                        "关闭过滤（Esc）",
                                    ))
                                    .clicked()
                                {
                                    close_clicked = true;
                                }
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} / {}",
                                        visible_count, item_count
                                    ))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                            });
                        } else {
                            ui.label(
                                egui::RichText::new(text)
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                    });
                if close_clicked {
                    self.filter_open = false;
                    self.filter_query.clear();
                }
            }
            {
                let tab = self.panes[pane_index].active_tab();
                let icons = &self.icons;
                let cache = tab.row_cache.as_ref().expect("row cache");
                let rows = &cache.rows;
                let name_width = cache.name_width;
                let size_width = cache.size_width;
                let time_width = cache.time_width;

                // 内容宽度可以大于当前分栏宽度，由横向滚动条承载，分栏本身宽度不变。
                let viewport_width = ui.available_width();
                let content_width = (viewport_width).max(
                    name_width
                        + size_width
                        + time_width
                        + ui.spacing().item_spacing.x * 2.0
                        + 8.0,
                );

                // 本栏文件列表区（不含表头与底部状态栏）：拖拽落点判断用，
                // 也是拖拽时高亮的范围。驱动器列表是虚拟视图，不能作为落点。
                if tab.source == TabSource::Directory {
                    drop_zone = Some((ui.available_rect_before_wrap(), tab.path.clone()));
                }

                ScrollArea::both()
                    .id_salt(("files_scroll", pane_index))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(content_width);
                        // 用 interact 做空白区域的命中检测（不参与布局，
                        // 不会把文件表格挤到下方）。先注册，后加入的文件行
                        // 优先级更高，点击文件名仍然命中文件本身。
                        let background = ui.interact(
                            ui.available_rect_before_wrap(),
                            egui::Id::new(("files_background", pane_index)),
                            egui::Sense::click(),
                        );
                        if background.clicked() {
                            // 点击列表空白处取消全部选中（与 Windows 一致）。
                            clear_selection = true;
                        }
                        if background.secondary_clicked() {
                            clear_selection = true;
                            if let Some(pos) = background.interact_pointer_pos() {
                                context_target = Some((tab.path.clone(), pos, false));
                            }
                        }
                        // 每一行都按整行宽度自绘：选中/悬停时整行铺底色，
                        // 而不是只高亮文件名那一小截（与资源管理器一致）。
                        let row_height = ui.text_style_height(&egui::TextStyle::Button) + 6.0;
                        // 过滤只作用于当前激活栏；被隐藏的行不占位、不参与绘制与交互。
                        let filter_query = if is_active && self.filter_open {
                            self.filter_query.to_lowercase()
                        } else {
                            String::new()
                        };
                        let mut visible_index = 0usize;
                        for (index, row) in rows.iter().enumerate() {
                            if !crate::filter_matches(&row.search_key, &filter_query) {
                                continue;
                            }
                            let display_index = visible_index;
                            visible_index += 1;
                            let entry = &tab.entries[index];
                            let selected = tab.selected.contains(&index);
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(content_width, row_height),
                                egui::Sense::click_and_drag(),
                            );
                            let visuals = ui.visuals();
                            let background = if selected {
                                visuals.selection.bg_fill
                            } else if response.hovered() {
                                visuals.widgets.hovered.weak_bg_fill
                            } else if display_index % 2 == 1 {
                                visuals.faint_bg_color
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            if background != egui::Color32::TRANSPARENT {
                                ui.painter().rect_filled(rect, 2.0, background);
                            }

                            let text_color = if selected {
                                visuals.selection.stroke.color
                            } else if cut_paths.contains(&entry.path) {
                                // 剪切中的条目文字淡化。
                                mix_color(
                                    visuals.widgets.inactive.text_color(),
                                    visuals.panel_fill,
                                    0.62,
                                )
                            } else {
                                visuals.widgets.inactive.text_color()
                            };
                            let painter = ui.painter();
                            let mut left = rect.left() + 4.0;
                            if let Some(texture) = icons
                                .get(&icon_key(entry))
                                .or_else(|| icons.get("__file__"))
                            {
                                painter.image(
                                    texture.id(),
                                    egui::Rect::from_min_size(
                                        egui::pos2(left, rect.center().y - 8.0),
                                        Vec2::new(16.0, 16.0),
                                    ),
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    egui::Color32::WHITE,
                                );
                                left += 20.0;
                            }
                            // 复用缓存的 Galley，仅覆盖文字颜色（选中/剪切淡化）。
                            let draw_cell = |galley: &Arc<egui::Galley>, x: f32| {
                                let pos = egui::Align2::LEFT_CENTER
                                    .anchor_size(
                                        egui::pos2(x, rect.center().y),
                                        galley.size(),
                                    )
                                    .min;
                                painter.galley_with_override_text_color(
                                    pos,
                                    galley.clone(),
                                    text_color,
                                );
                            };
                            draw_cell(&row.name, left);
                            draw_cell(&row.size, rect.left() + name_width);
                            draw_cell(&row.time, rect.left() + name_width + size_width);

                            if response.clicked() {
                                primary_index = Some(index);
                                activate = true;
                            }
                            if response.secondary_clicked() {
                                secondary_index = Some(index);
                                activate = true;
                                if let Some(pos) = response.interact_pointer_pos() {
                                    context_target = Some((entry.path.clone(), pos, true));
                                }
                            }
                            if response.double_clicked() {
                                activate = true;
                                if entry.is_dir {
                                    open_path = Some(entry.path.clone());
                                } else {
                                    open_file = Some(entry.path.clone());
                                }
                            }
                            // 文件夹行本身就是更精确的落点：拖到哪里就放进那个子目录。
                            // 横向滚动时行矩形会超出分栏可视区，先按列表区裁剪，
                            // 否则长名字的行会"伸进"旁边那一栏、抢掉它的落点。
                            if entry.is_dir && tab.source == TabSource::Directory {
                                let visible = match &drop_zone {
                                    Some((list_rect, _)) => rect.intersect(*list_rect),
                                    None => rect,
                                };
                                if visible.width() > 0.0 && visible.height() > 0.0 {
                                    drop_targets.push((visible, entry.path.clone()));
                                }
                            }
                            // 拖拽：按在已选中的行上时带走整个选中集合，
                            // 按在未选中的行上只拖这一项（与资源管理器一致）。
                            if tab.source == TabSource::Directory {
                                if response.drag_started() {
                                    activate = true;
                                    let paths: Vec<PathBuf> =
                                        if tab.selected.contains(&index) && tab.selected.len() > 1 {
                                            tab.selected
                                                .iter()
                                                .filter_map(|&item| tab.entries.get(item))
                                                .map(|entry| entry.path.clone())
                                                .collect()
                                        } else {
                                            vec![entry.path.clone()]
                                        };
                                    let label = if paths.len() > 1 {
                                        crate::tf!("{} items", "{} 个项目", paths.len())
                                    } else {
                                        entry.name.clone()
                                    };
                                    drag_start = Some((paths, label));
                                }
                                if response.dragged() && self.drag_payload.is_some() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                }
                                if response.drag_stopped() {
                                    drag_released = true;
                                }
                            }
                        }
                    });
            }
            if activate {
                self.active_pane = pane_index;
            }
            // 刷新本栏的落点（供其它分栏拖拽过来时命中）。
            if self.pane_drop_zones.len() <= pane_index {
                self.pane_drop_zones.resize_with(pane_index + 1, PaneDropZones::default);
            }
            self.pane_drop_zones[pane_index] = PaneDropZones {
                base: drop_zone,
                inner: drop_targets,
            };
            // 分栏被删掉后留下的旧落点要一并丢弃，否则可能误命中已消失的区域。
            self.pane_drop_zones.truncate(self.panes.len());
            if let Some((paths, label)) = drag_start {
                self.drag_payload = Some(DragPayload {
                    paths,
                    label,
                    pane: pane_index,
                });
            }
            if drag_released {
                // 松手：拿着拖拽载荷去找落点（文件夹行/面包屑优先，其次整栏）。
                if let Some(payload) = self.drag_payload.take() {
                    let release = ui.input(|input| input.pointer.interact_pos());
                    let target = release.and_then(|pos| {
                        resolve_drop_target(
                            &self.pane_drop_zones,
                            pos,
                            payload.pane,
                            &payload,
                        )
                    });
                    match target {
                        Some(target) => {
                            let dest_dir = target.path;
                            let describe = if payload.paths.len() == 1 {
                                format!("“{}”", path_display_name(&payload.paths[0]))
                            } else {
                                crate::tf!("these {} items", "这 {} 个项目", payload.paths.len())
                            };
                            self.set_info(crate::tf!("Dropping into {}: choose copy or move", "拖拽到 {}：请选择复制还是移动", dest_dir.display()));
                            self.pending_transfer = Some(PendingTransfer {
                                sources: payload.paths,
                                dest_dir,
                                describe,
                            });
                        }
                        // 落在本栏空白处或无效区域：当作取消，不弹提示。
                        None => {
                            self.set_info(crate::tr("Drag canceled", "已取消拖拽").to_string());
                        }
                    }
                }
            }
            if clear_selection {
                let tab = self.panes[pane_index].active_mut();
                tab.selected.clear();
                tab.selection_anchor = None;
            }
            if let Some(index) = primary_index {
                let tab = self.panes[pane_index].active_mut();
                if shift_click {
                    // Shift+点击：从锚点到当前项做范围选择。
                    let anchor = tab.selection_anchor.unwrap_or(index);
                    let (start, end) = if anchor <= index {
                        (anchor, index)
                    } else {
                        (index, anchor)
                    };
                    tab.selected.clear();
                    tab.selected.extend(start..=end);
                } else if ctrl_click {
                    // Ctrl+点击：切换该条目的选中状态。
                    if !tab.selected.remove(&index) {
                        tab.selected.insert(index);
                    }
                    tab.selection_anchor = Some(index);
                } else {
                    // 普通点击：只选中这一项。
                    tab.selected.clear();
                    tab.selected.insert(index);
                    tab.selection_anchor = Some(index);
                }
            }
            if let Some(index) = secondary_index {
                // 右键点击未选中的条目时，先把它设为唯一选中项；
                // 点在已选中的条目上则保留整个多选集合。
                let tab = self.panes[pane_index].active_mut();
                if !tab.selected.contains(&index) {
                    tab.selected.clear();
                    tab.selected.insert(index);
                    tab.selection_anchor = Some(index);
                }
            }
            if let Some(path) = open_path {
                let result = self.panes[pane_index].active_mut().navigate(path);
                if let Err(error) = result {
                    self.set_alert(error.to_string());
                }
            }
            if let Some(path) = open_file {
                match windows_shell::open_with_default(&path) {
                    Ok(()) => {
                        self.set_info(crate::tf!("Opened: {}", "已打开：{}", path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()));
                    }
                    Err(error) => {
                        self.set_alert(crate::tf!("Could not open file: {}", "打开文件失败：{}", error));
                    }
                }
            }
            if let Some((path, pos, is_item)) = context_target {
                // 右键作用于整个选中集合（与资源管理器一致）：
                // 点在已选中的条目上 → 全部选中项一起进菜单；
                // 点空白处或未选中条目（此时已被单选）→ 只有该路径。
                let targets: Vec<PathBuf> = {
                    let tab = self.panes[pane_index].active_tab();
                    let selected: Vec<PathBuf> = if is_item {
                        tab.selected
                            .iter()
                            .filter_map(|&index| tab.entries.get(index))
                            .map(|entry| entry.path.clone())
                            .collect()
                    } else {
                        Vec::new()
                    };
                    if selected.iter().any(|item| item == &path) {
                        selected
                    } else {
                        vec![path.clone()]
                    }
                };
                match windows_menu::show_multi(ui.ctx(), &targets, pos) {
                    Ok(true) => {
                        self.set_info(if targets.len() > 1 {
                            crate::tf!("Menu command executed: {} items", "已执行菜单命令：{} 个项目", targets.len())
                        } else {
                            crate::tf!("Menu command executed: {}", "已执行菜单命令：{}", path.file_name().unwrap_or_default().to_string_lossy())
                        });
                        if let Err(error) = self.panes[pane_index].active_mut().reload() {
                            self.set_alert(error.to_string());
                        }
                    }
                    Ok(false) => {}
                    Err(error) => {
                        self.set_alert(crate::tf!("Context menu failed: {}", "右键菜单失败：{}", error));
                    }
                }
            }

        });
    }

    fn draw_panes_horizontal(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let count = self.panes.len();
        // 左右排列时，相邻控件之间还会自动插入 item_spacing，分隔条自身也占 8pt。
        // 计算栏宽必须把这两项开销一起扣掉，否则各栏宽度之和加间隔会超过可用宽度，
        // 最右一栏被裁掉一截，看上去比左边窄。
        const GAP: f32 = 8.0;
        let spacing = ui.spacing().item_spacing.x;
        let overhead = (GAP + spacing * 2.0) * count.saturating_sub(1) as f32;
        let pane_width = ((width - overhead) / count as f32).max(1.0);
        ui.with_layout(Layout::left_to_right(egui::Align::TOP), |ui| {
            for index in 0..count {
                if index > 0 {
                    let gap = ui
                        .allocate_response(
                            Vec2::new(GAP, height),
                            egui::Sense::hover(),
                        )
                        .rect;
                    let x = gap.center().x;
                    ui.painter().line_segment(
                        [
                            egui::Pos2::new(x, gap.top()),
                            egui::Pos2::new(x, gap.bottom()),
                        ],
                        ui.visuals().widgets.noninteractive.bg_stroke,
                    );
                }
                // 用固定矩形分配，保证每栏宽度严格等于 pane_width。
                // allocate_ui_with_layout 是按子 Ui 的实际最小矩形回填空间的，
                // 一旦栏内内容（长标签标题、横向滚动内容）超出预分配宽度，
                // 该栏就会被撑宽，左栏一宽右栏就被挤窄。
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(pane_width, height),
                    egui::Sense::hover(),
                );
                let mut pane_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(Layout::top_down(egui::Align::LEFT)),
                );
                self.draw_pane(index, &mut pane_ui);
            }
        });
    }
    fn draw_panes_vertical(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let count = self.panes.len();
        // 与左右排列同理：上下排列的 item_spacing 也要计入开销，保证各栏等高。
        const GAP: f32 = 8.0;
        let spacing = ui.spacing().item_spacing.y;
        let overhead = (GAP + spacing * 2.0) * count.saturating_sub(1) as f32;
        let pane_height = ((height - overhead) / count as f32).max(100.0);
        ui.vertical(|ui| {
            for index in 0..count {
                if index > 0 {
                    let gap = ui
                        .allocate_response(
                            Vec2::new(width, GAP),
                            egui::Sense::hover(),
                        )
                        .rect;
                    let y = gap.center().y;
                    ui.painter().line_segment(
                        [
                            egui::Pos2::new(gap.left(), y),
                            egui::Pos2::new(gap.right(), y),
                        ],
                        ui.visuals().widgets.noninteractive.bg_stroke,
                    );
                }
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(width, pane_height),
                    egui::Sense::hover(),
                );
                let mut pane_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(Layout::top_down(egui::Align::LEFT)),
                );
                self.draw_pane(index, &mut pane_ui);
            }
        });
    }
}

impl eframe::App for FileExplorerApp {
    /// 关闭窗口前把收藏栏、每栏的路径以及窗口位置/大小写回配置文件。
    /// 注意：被任务管理器强杀时不会走到这里（那是强杀，无法补救）。
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = write_config(
            &self.favorites,
            self.layout,
            &self.panes,
            self.active_pane,
            self.sidebar_collapsed,
            self.theme,
            self.window_state(),
            self.config_saved.clone(),
        );
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.track_window(ctx);
        // 上次退出时是最大化：首帧补发一次最大化指令（构造参数里的 maximized
        // 会和位置设置打架，在 Windows 上未必生效）。
        if self.pending_maximize {
            self.pending_maximize = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        // 比较完整主题标识：深色与铁锈的 dark_mode 都为 true，只比较明暗会漏掉切换。
        if self.applied_theme != Some(self.theme) {
            ctx.set_visuals(self.theme.visuals());
            self.applied_theme = Some(self.theme);
        }
        self.poll_icons(ctx);
        self.handle_shortcuts(ctx);
        if self.last_drive_refresh.elapsed() > Duration::from_secs(30) {
            self.drives = refresh_drives();
            self.last_drive_refresh = Instant::now();
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                // 不做选中高亮：跟「增加一栏」一样，只有图标本身，悬停才浮出底色。
                if svg_icon_button(ui, &mut self.ui_icons, "sidebar", false)
                    .on_hover_text(if self.sidebar_collapsed {
                        crate::tr("Expand sidebar", "展开侧栏")
                    } else {
                        crate::tr("Collapse sidebar", "收起侧栏")
                    })
                    .clicked()
                {
                    self.sidebar_collapsed = !self.sidebar_collapsed;
                    // 立刻落盘：折叠状态属于"看一眼就想保持"的偏好，
                    // 不必等到下次正常关窗才生效（强杀时也不会丢）。
                    self.persist_config();
                }
                ui.separator();
                if svg_icon_button(ui, &mut self.ui_icons, "add-panel", false)
                    .on_hover_text(crate::tr("Add pane", "增加一栏"))
                    .clicked()
                {
                    self.add_pane();
                }
                if svg_icon_button(ui, &mut self.ui_icons, "remove-panel", false)
                    .on_hover_text(crate::tr("Remove current pane (at least one must remain)", "删除当前栏（至少保留一栏）"))
                    .clicked()
                {
                    self.remove_pane();
                }
                ui.separator();
                // 排列方式的两个按钮同样不做选中高亮，与「增加一栏」保持一致的观感。
                if svg_icon_button(ui, &mut self.ui_icons, "left-right", false)
                    .on_hover_text(crate::tr("Arrange side by side", "左右排列"))
                    .clicked()
                {
                    self.layout = PaneLayout::Horizontal;
                }
                if svg_icon_button(ui, &mut self.ui_icons, "up-down", false)
                    .on_hover_text(crate::tr("Arrange top and bottom", "上下排列"))
                    .clicked()
                {
                    self.layout = PaneLayout::Vertical;
                }
                ui.separator();
                // 配色：点按钮弹出菜单（浅色 / 深色 / 铁锈），菜单项直接切到那一套。
                // 当前这一套显示为「…（当前）」，照常可点。
                let theme_id = ui.make_persistent_id("theme_popup");
                let theme_open = ui.memory(|memory| memory.is_popup_open(theme_id));
                let theme_button = svg_icon_button(ui, &mut self.ui_icons, "bw", theme_open)
                    .on_hover_text(crate::tf!("Theme (current: {})", "界面配色（当前：{}）", self.theme.label()));
                if theme_button.clicked() {
                    ui.memory_mut(|memory| memory.toggle_popup(theme_id));
                }
                let current_theme = self.theme;
                let mut picked_theme: Option<Theme> = None;
                egui::popup_below_widget(
                    ui,
                    theme_id,
                    &theme_button,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(110.0);
                        for theme in Theme::ALL {
                            // 当前这一套照常可点（点了只是保持不变），文字后面标出「当前」。
                            let text = if theme == current_theme {
                                crate::tf!("{} (current)", "{}（当前）", theme.label())
                            } else {
                                theme.label().to_string()
                            };
                            if ui.button(text).clicked() {
                                picked_theme = Some(theme);
                            }
                        }
                    },
                );
                if let Some(theme) = picked_theme {
                    self.theme = theme;
                    // 立即落盘，这样即使下次被强杀也记得这次选的是哪套配色。
                    self.persist_config();
                }
                // 工具栏最右侧的两个按钮：关于（最右）与系统配置（紧靠其左）。
                // right_to_left 布局下先添加的按钮显示在右边，所以先画关于。
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if svg_icon_button(ui, &mut self.ui_icons, "about", false)
                        .on_hover_text(crate::tr("About", "关于"))
                        .clicked()
                    {
                        self.about_open = true;
                        // 两个窗口都居中，互斥以免互相盖住。
                        self.config_open = false;
                        // 居中弹窗与过滤输入框互斥，避免 Esc 语义打架。
                        self.filter_open = false;
                        self.filter_query.clear();
                    }
                    if svg_icon_button(ui, &mut self.ui_icons, "setting", false)
                        .on_hover_text(crate::tr("System Settings", "系统配置"))
                        .clicked()
                    {
                        self.config_open = true;
                        self.about_open = false;
                        self.filter_open = false;
                        self.filter_query.clear();
                        // 每次打开都以当前生效值为草稿起点。
                        self.config_draft = self.config_current.clone();
                    }
                });
            });
            ui.separator();

            // 底部状态栏只呈现警告 / 错误（`status_alert`），普通操作结果不显示。
            // 仍要先占住底部空间再画分栏，否则分栏按「剩余高度」铺满会把反馈挤出可视区。
            egui::TopBottomPanel::bottom("status_bar")
                .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(6.0, 3.0)))
                .show_inside(ui, |ui| {
                    if self.status_alert && !self.status.is_empty() {
                        ui.colored_label(egui::Color32::from_rgb(235, 145, 80), &self.status);
                    }
                });

            let available = ui.available_rect_before_wrap();
            ui.with_layout(Layout::left_to_right(egui::Align::TOP), |ui| {
                // 收起状态只留一个图标按钮的宽度，侧栏变成竖向工具条。
                // 宽度正好取按钮边长，是为了让侧栏右侧的分隔线跟顶部工具栏里
                // 「侧栏开关」右边那条对齐：两处都是「一个 side 宽的控件 + 一个
                // item_spacing + 一条 separator」，宽度相同、起点相同，线就重合。
                let sidebar_width = if self.sidebar_collapsed {
                    icon_button_side(ui).min(available.width() * 0.32)
                } else {
                    230.0f32.min(available.width() * 0.32)
                };
                ui.allocate_ui_with_layout(
                    Vec2::new(sidebar_width, available.height()),
                    Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        if self.sidebar_collapsed {
                            self.draw_sidebar_rail(ui);
                        } else {
                            self.draw_sidebar(ui);
                        }
                    },
                );
                let sep = ui.separator();
                // 分栏区左右两侧的留白要对称：分隔线右侧还有一段 item_spacing，
                // 而分栏区右边到窗口边缘只有面板留白，直接铺满会让左侧多出一截空白，
                // 看起来左栏比右栏宽、分隔线偏右。这里按两侧实际间距的差值收窄分栏区。
                let panes = ui.available_rect_before_wrap();
                let left_gap = (panes.left() - sep.rect.center().x).max(0.0);
                let right_gap = (ui.ctx().screen_rect().right() - panes.right()).max(0.0);
                let content_width =
                    (panes.width() - (left_gap - right_gap).max(0.0)).max(1.0);
                let content_height = available.height();
                match self.layout {
                    PaneLayout::Horizontal => {
                        self.draw_panes_horizontal(ui, content_width, content_height)
                    }
                    PaneLayout::Vertical => {
                        self.draw_panes_vertical(ui, content_width, content_height)
                    }
                }
            });
        });

        self.draw_crumb_menu(ctx);
        self.draw_delete_confirm(ctx);
        self.draw_drag_feedback(ctx);
        self.draw_transfer_confirm(ctx);
        self.draw_system_config(ctx);
        self.draw_about(ctx);
    }
}

/// 为粘贴目标生成不重名的路径，命名规则与 Windows 资源管理器一致：
/// 已存在时优先使用"名称 - 副本"，再冲突则用"名称 - 副本 (2)"、"(3)"……
/// 按比例混合两个颜色（t=0 取 from，t=1 取 to），
/// 用于生成"失去焦点"状态的淡化选中色，且自动适配明暗主题。
fn mix_color(from: egui::Color32, to: egui::Color32, t: f32) -> egui::Color32 {
    let blend = |a: u8, b: u8| -> u8 {
        ((a as f32 * (1.0 - t) + b as f32 * t).round().clamp(0.0, 255.0)) as u8
    };
    egui::Color32::from_rgb(
        blend(from.r(), to.r()),
        blend(from.g(), to.g()),
        blend(from.b(), to.b()),
    )
}

/// 选中项的简短描述：单项显示名称，多项显示数量。
fn selection_summary(selected: &[(PathBuf, String)]) -> String {
    match selected.len() {
        0 => crate::tr("None", "无").to_string(),
        1 => selected[0].1.clone(),
        count => crate::tf!("{} items", "{} 个项目", count),
    }
}

fn unique_dest(dest_dir: &Path, source: &Path) -> PathBuf {
    let name = source
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    let first = dest_dir.join(&name);
    if !first.exists() {
        return first;
    }
    let stem = source
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = source
        .extension()
        .map(|ext| ext.to_string_lossy().into_owned())
        .unwrap_or_default();
    for attempt in 1..10000u32 {
        let candidate = if attempt == 1 {
            if extension.is_empty() {
                crate::tf!("{} - copy", "{} - 副本", stem)
            } else {
                crate::tf!("{} - copy.{}", "{} - 副本.{}", stem, extension)
            }
        } else if extension.is_empty() {
            crate::tf!("{} - copy ({})", "{} - 副本 ({})", stem, attempt)
        } else {
            crate::tf!("{} - copy ({}).{}", "{} - 副本 ({}).{}", stem, attempt, extension)
        };
        let candidate_path = dest_dir.join(candidate);
        if !candidate_path.exists() {
            return candidate_path;
        }
    }
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    dest_dir.join(format!("{}_{}", stem, suffix))
}

/// 递归复制文件夹及其全部内容。
fn copy_recursive(source: &Path, dest: &Path) -> io::Result<()> {
    let metadata = fs::metadata(source)?;
    if metadata.is_dir() {
        fs::create_dir_all(dest)?;
        for item in fs::read_dir(source)? {
            let item = item?;
            let child_dest = dest.join(item.file_name());
            if item.path().is_dir() {
                copy_recursive(&item.path(), &child_dest)?;
            } else {
                fs::copy(item.path(), child_dest)?;
            }
        }
        Ok(())
    } else {
        fs::copy(source, dest).map(|_| ())
    }
}

/// 移动文件/文件夹：同盘用 rename（瞬时完成且保留元数据），
/// 跨盘 rename 会失败，则先复制再删除源。与 Windows 的移动语义一致。
fn move_path(source: &Path, dest: &Path) -> io::Result<()> {
    if fs::rename(source, dest).is_ok() {
        return Ok(());
    }
    if source.is_dir() {
        copy_recursive(source, dest)?;
        fs::remove_dir_all(source)
    } else {
        fs::copy(source, dest)?;
        fs::remove_file(source)
    }
}

/// 路径在提示文字里的显示名：取最后一段，没有则退回完整路径（如 "C:\"）。
fn path_display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// 把一批路径复制或移动到目标目录，返回（成功数, 失败说明）。
/// 粘贴（Ctrl+V）与拖拽落下共用这一套：重名自动改名为「… - 副本」，
/// 不允许把文件夹放进它自己的子目录；移动时源已在目标目录里算作完成。
fn transfer_paths(sources: &[PathBuf], dest_dir: &Path, is_move: bool) -> (usize, Vec<String>) {
    let mut done = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for source in sources {
        let name = source
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| source.to_string_lossy().into_owned());
        if source.is_dir() && dest_dir.starts_with(source) {
            failures.push(crate::tf!("{}: cannot be moved inside itself", "{}：不能放入其自身内部", name));
            continue;
        }
        // 移动到自己所在的目录时，文件本来就在目标处，直接算成功，
        // 否则会被改名成"副本"再删掉源文件。
        if is_move && source.parent() == Some(dest_dir) {
            done += 1;
            continue;
        }
        let dest = unique_dest(dest_dir, source);
        let result = if is_move {
            move_path(source, &dest)
        } else if source.is_dir() {
            copy_recursive(source, &dest)
        } else {
            fs::copy(source, &dest).map(|_| ())
        };
        match result {
            Ok(()) => done += 1,
            Err(error) => failures.push(format!("{}：{}", name, error)),
        }
    }
    (done, failures)
}

/// 地址栏（面包屑 / 输入框）右侧留白，避免长路径直接顶到分栏右边界。
const ADDRESS_BAR_RIGHT_GAP: f32 = 8.0;

/// 命令行 / 环境变量里显式指定的字体（`--font=` / `RUFDIR_FONT`）。
/// 接受字体文件名（`--font=simhei`）、完整字体名（`--font="Microsoft YaHei"`）
/// 与旧版 ID；优先级高于配置文件；没指定或值不认识时返回 `None`。
fn resolve_font_arg() -> Option<String> {
    let requested = std::env::args()
        .find_map(|a| a.strip_prefix("--font=").map(|s| s.to_string()))
        .or_else(|| std::env::var("RUFDIR_FONT").ok())?;
    resolve_font_id(&requested)
}

/// 界面字号范围（整数 px），与配置窗口的滑块一致。
const FONT_SIZE_MIN: u8 = 8;
const FONT_SIZE_MAX: u8 = 32;
const FONT_SIZE_DEFAULT: u8 = 12;

fn normalize_font_size(value: f32) -> u8 {
    value
        .round()
        .clamp(f32::from(FONT_SIZE_MIN), f32::from(FONT_SIZE_MAX))
        as u8
}

/// 命令行 / 环境变量里显式指定的字号（`--font-size=` / `RUFDIR_FONT_SIZE`）。
fn resolve_font_size_arg() -> Option<u8> {
    let requested = std::env::args()
        .find_map(|a| a.strip_prefix("--font-size=").map(|s| s.to_string()))
        .or_else(|| std::env::var("RUFDIR_FONT_SIZE").ok())?;
    requested.parse::<f32>().ok().map(normalize_font_size)
}

/// 命令行 / 环境变量里显式指定的配色（`--theme=light|dark|rust` / `RUFDIR_THEME`）。
/// 没指定或值不认识时返回 `None`，交给配置文件里的记忆值决定。
fn resolve_theme_arg() -> Option<Theme> {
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
fn load_theme() -> Option<Theme> {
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
fn resolve_theme() -> Theme {
    resolve_theme_arg().or_else(load_theme).unwrap_or(Theme::Rust)
}

/// 只调整字号，字体族/颜色/间距保持不变。启动与运行时切换都走这里。
/// 其余 TextStyle 按 egui 默认比例缩放：Small 0.72×、Heading 1.44×。
///
/// egui 为 Dark / Light 各存一份 Style，`set_visuals` 会根据当前配色换用
/// 其中一份。只改当前那份的话，启动时设置主题或运行中切换配色都会把字号
/// 悄悄还原成默认值，所以这里两套 Style 一起改。
fn install_font_size(ctx: &egui::Context, size: f32) {
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |style| {
            for (text_style, font_id) in style.text_styles.iter_mut() {
                let new_size = match text_style {
                    egui::TextStyle::Small => size * 0.72,
                    egui::TextStyle::Body
                    | egui::TextStyle::Button
                    | egui::TextStyle::Monospace => size,
                    egui::TextStyle::Heading => size * 1.44,
                    _ => continue,
                };
                font_id.size = new_size;
            }
        });
    }
}

/// 系统配置 / 关于窗口的标题栏固定使用出厂默认字号，不随用户设置的界面字号放大。
/// egui 的 `Window` 标题默认走 `TextStyle::Heading`（被 `install_font_size`
/// 设成当前字号 × 1.44），用 `RichText::size` 显式覆盖即可；窗口 Id 仍由标题
/// 文本生成，不受影响。
fn default_size_window_title(en: &'static str, zh: &'static str) -> egui::RichText {
    egui::RichText::new(crate::tr(en, zh)).size(f32::from(FONT_SIZE_DEFAULT))
}

/// 窗口 / 任务栏图标：直接内嵌精简后的 `rufdir.png`（256×256、带透明通道）。
/// 运行时不依赖 resources 目录，便携发布包里也不用额外带图标文件。
fn app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../resources/icons/rufdir.png");
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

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

/// 已加载字体字节缓存：切换字体时反复 `set_fonts` 不再重复泄漏同一份数据。
static FONT_CACHE: OnceLock<Mutex<HashMap<PathBuf, &'static [u8]>>> = OnceLock::new();

fn load_font_bytes(path: &Path) -> Option<&'static [u8]> {
    let cache = FONT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(bytes) = map.get(path) {
            return Some(*bytes);
        }
    }
    let bytes = fs::read(path).ok()?;
    // egui 在 set_fonts 之后解析字体，解析失败会直接 panic；这里先按 face 0
    // 验一次，无法解析的系统字体（含某些 TTC）会被跳过，回退到下一个候选。
    if ab_glyph::FontRef::try_from_slice_and_index(&bytes, 0).is_err() {
        return None;
    }
    // 把字体字节一次性泄漏为 'static 切片。FontData 用 Cow::Owned 时，
    // FontDefinitions 会被 egui 克隆、ab_glyph 解析时又克隆一次，中文字体
    // 因此常驻多份；Cow::Borrowed 让所有副本共享同一份数据
    // （进程生命周期内字体本来就需要一直存在）。
    let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    if let Ok(mut map) = cache.lock() {
        map.insert(path.to_path_buf(), leaked);
    }
    Some(leaked)
}

/// 安装界面字体：把候选里前几个可用字体一起放进字体族，按优先级形成字形
/// 回退链。首选字体缺字时（例如 Segoe UI 没有中文字形，而界面是中文），
/// egui 会自动用后面的系统字体补齐；全部不可用时保留 egui 默认字体。
/// 启动与运行时切换都走这里（`ctx.set_fonts` 可重复调用）；返回是否成功。
fn install_chinese_font(ctx: &egui::Context, candidates: &[PathBuf]) -> bool {
    let mut fonts = FontDefinitions::default();
    let mut installed: Vec<String> = Vec::new();
    for path in candidates {
        let Some(font_bytes) = load_font_bytes(path) else {
            continue;
        };
        let key = format!("rufdir_font_{}", installed.len());
        fonts
            .font_data
            .insert(key.clone(), FontData::from_static(font_bytes));
        installed.push(key);
        if installed.len() >= 3 {
            break;
        }
    }
    if installed.is_empty() {
        return false;
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let list = fonts.families.entry(family).or_default();
        for (index, key) in installed.iter().enumerate() {
            list.insert(index, key.clone());
        }
    }
    ctx.set_fonts(fonts);
    true
}

fn refresh_drives() -> Vec<DriveInfo> {
    #[cfg(windows)]
    {
        windows_api::logical_drives()
            .into_iter()
            .map(|path| {
                let (free, total) = windows_api::disk_usage(&path).unwrap_or((0, 0));
                let kind = match windows_api::drive_type(&path) {
                    2 => crate::tr("Removable disk", "可移动磁盘"),
                    3 => crate::tr("Local disk", "本地磁盘"),
                    4 => crate::tr("Network drive", "网络驱动器"),
                    5 => crate::tr("CD/DVD drive", "光盘"),
                    6 => crate::tr("Virtual disk", "虚拟磁盘"),
                    _ => crate::tr("Drive", "驱动器"),
                };
                DriveInfo {
                    name: path,
                    total,
                    free,
                    kind,
                }
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        vec![DriveInfo {
            name: "/".to_string(),
            total: 0,
            free: 0,
            kind: crate::tr("Root directory", "根目录"),
        }]
    }
}

/// 配置文件路径：优先 `%APPDATA%\Rufdir\config.ini`，取不到 APPDATA 时退回
/// 可执行文件所在目录（便携用法）。用纯文本而不是 JSON，路径里的反斜杠不必转义，
/// 用户手工编辑也不会踩转义坑。
/// 配置文件的固定位置：可执行文件同目录下的 `config.ini`。
/// 这样整个目录（exe + resources + config.ini）可以整体拷走，换机器即用。
fn config_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("config.ini")))
}

/// 旧版本把配置放在 `%APPDATA%\Rufdir\config.ini`。只在 exe 同目录还没有配置时
/// 用它兜底读一次并迁移过去，避免升级后丢掉已经攒下的收藏。
fn legacy_config_path() -> Option<PathBuf> {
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
fn load_favorites() -> Option<Vec<(String, PathBuf)>> {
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
struct SavedPane {
    tabs: Vec<PathBuf>,
    active: usize,
}

/// `[Panes]` 段解析结果。
struct SavedLayout {
    panes: Vec<SavedPane>,
    layout: PaneLayout,
    active_pane: usize,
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
fn load_saved_layout() -> Option<SavedLayout> {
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
fn restore_panes(saved: &SavedLayout) -> Vec<FilePane> {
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
struct WindowState {
    pos: egui::Pos2,
    inner_size: egui::Vec2,
    maximized: bool,
}

/// 读取 `[Window]` 段。缺段、缺字段或数值明显不合理时返回 `None`，
/// 调用方据此使用默认尺寸、交给系统决定位置。键名兼容旧版中文写法
/// （`[窗口]` / `位置` / `大小` / `最大化`）。
fn load_window_geometry() -> Option<WindowState> {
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
fn load_sidebar_collapsed() -> Option<bool> {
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
struct SystemConfig {
    /// 文件列表是否显示带隐藏 / 系统属性的目录。
    show_hidden_system: bool,
    /// 界面语言，默认英文。
    language: Language,
    /// 界面字体 ID（系统 Fonts 目录里的字体文件名）；界面显示其完整字体名。
    /// 默认按系统语言决定。
    font: String,
    /// 界面字号（整数 px，8~32）。
    font_size: u8,
}

/// 读取 `[System]` 段。缺段、缺字段或值不认识时按默认处理
/// （隐藏系统目录 + 英文界面 + 系统默认字体 12px）。
/// 命令行 / 环境变量优先级最高，覆盖后作为本次会话的设置参与三态管理。
fn load_system_config() -> SystemConfig {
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
fn write_config(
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

fn default_favorites() -> Vec<(String, PathBuf)> {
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

fn resolve_path(input: &str, base: &Path) -> PathBuf {
    let text = input.trim();
    let mut path = PathBuf::from(text);
    if !path.is_absolute() {
        if let Some(rest) = text.strip_prefix('~') {
            if let Some(home) = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(PathBuf::from)
            {
                let rest = rest.trim_start_matches(&['\\', '/'][..]);
                path = home.join(rest);
            } else {
                path = base.join(path);
            }
        } else {
            path = base.join(path);
        }
    }
    path
}

fn default_folder_icon() -> egui::ColorImage {
    let mut image = egui::ColorImage::new([16, 16], egui::Color32::TRANSPARENT);
    let dark = egui::Color32::from_rgb(150, 105, 20);
    let body = egui::Color32::from_rgb(240, 190, 60);
    let light = egui::Color32::from_rgb(255, 220, 110);
    for y in 4..=13 {
        for x in 1..=14 {
            image.pixels[y * 16 + x] = if y == 4 || y == 13 || x == 1 || x == 14 {
                dark
            } else {
                body
            };
        }
    }
    for x in 2..=6 {
        image.pixels[2 * 16 + x] = dark;
        image.pixels[3 * 16 + x] = light;
    }
    image
}

fn default_file_icon() -> egui::ColorImage {
    let mut image = egui::ColorImage::new([16, 16], egui::Color32::TRANSPARENT);
    let border = egui::Color32::from_rgb(120, 130, 145);
    let page = egui::Color32::from_rgb(245, 246, 248);
    let fold = egui::Color32::from_rgb(175, 185, 198);
    for y in 1..=14 {
        for x in 3..=12 {
            image.pixels[y * 16 + x] = if y == 1 || y == 14 || x == 3 || x == 12 {
                border
            } else {
                page
            };
        }
    }
    for offset in 0..4 {
        image.pixels[(1 + offset) * 16 + (12 - offset)] = fold;
    }
    image
}

/// 系统配置里「显示隐藏 / 系统目录」的当前生效值。
/// `Tab::reload` 在列目录时读取它；启动时由 `[System]` 初始化，
/// 配置界面点「应用 / 保存」时更新，点「取消」时回滚。
static SHOW_HIDDEN_SYSTEM: AtomicBool = AtomicBool::new(false);

fn show_hidden_system() -> bool {
    SHOW_HIDDEN_SYSTEM.load(Ordering::Relaxed)
}

fn set_show_hidden_system(value: bool) {
    SHOW_HIDDEN_SYSTEM.store(value, Ordering::Relaxed);
}

/// 是否应从文件列表中隐藏该目录。
#[cfg(windows)]
fn should_hide_directory(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x02;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x04;
    let attributes = metadata.file_attributes();
    attributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
}

#[cfg(not(windows))]
fn should_hide_directory(metadata: &fs::Metadata) -> bool {
    // 非 Windows 没有对应的隐藏/系统属性，不做额外过滤。
    let _ = metadata;
    false
}

fn icon_key(entry: &FileEntry) -> String {
    if entry.is_dir {
        // Windows 盘符根（C:\）与 Unix 根（/）的 parent 为 None；
        // 普通子目录都有 parent，因此不会误判为驱动器。
        if entry.path.has_root() && entry.path.parent().is_none() {
            return "__drive__".to_string();
        }
        return "__folder__".to_string();
    }
    Path::new(&entry.name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| format!(".{}", extension.to_lowercase()))
        .unwrap_or_else(|| "__file__".to_string())
}

fn title_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn system_time_secs(time: Option<SystemTime>) -> u64 {
    time.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// 把路径拆成面包屑：(该段显示文本, 该段对应的完整路径)。
fn breadcrumb_segments(path: &Path) -> Vec<(String, PathBuf)> {
    use std::path::Component;
    let mut segments: Vec<(String, PathBuf)> = Vec::new();
    let mut current = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                current.push(prefix.as_os_str());
            }
            Component::RootDir => {
                // 把盘符与根合并成一段，显示为 "C:\"。
                current.push(std::path::MAIN_SEPARATOR.to_string());
                segments.push((current.display().to_string(), current.clone()));
            }
            Component::CurDir => {}
            Component::ParentDir => {
                current.push("..");
                segments.push(("..".to_string(), current.clone()));
            }
            Component::Normal(name) => {
                current.push(name);
                segments.push((name.to_string_lossy().into_owned(), current.clone()));
            }
        }
    }
    if segments.is_empty() {
        segments.push((path.display().to_string(), path.to_path_buf()));
    }
    segments
}

/// 容量紧凑显示：124GB（整数、无空格、无小数），用于驱动器列表。
fn format_capacity(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{}B", bytes)
    } else {
        format!("{:.0}{}", value, UNITS[unit])
    }
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

fn format_time(seconds: u64) -> String {
    if seconds == 0 {
        return "-".to_string();
    }
    let days = (seconds / 86_400) as i64;
    let remainder = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        year,
        month,
        day,
        remainder / 3600,
        (remainder % 3600) / 60
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let days = days_since_epoch + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches_plain_substring_case_insensitive() {
        let key = filter_search_key("Rufdir Setup.exe");
        assert!(filter_matches(&key, "ruf"));
        assert!(filter_matches(&key, "setup"));
        assert!(filter_matches(&key, "exe"));
        assert!(filter_matches(&key, ""));
        assert!(!filter_matches(&key, "zzz"));
    }

    #[cfg(windows)]
    #[test]
    fn filter_matches_chinese_pinyin_initials() {
        // 检索键 = 小写原名 + '\0' + 拼音首字母串
        assert_eq!(filter_search_key("文档"), "文档\0wd");
        assert_eq!(filter_search_key("主目录"), "主目录\0zml");
        assert!(filter_matches(&filter_search_key("文档"), "wd"));
        assert!(filter_matches(&filter_search_key("桌面"), "zm"));
        assert!(filter_matches(&filter_search_key("报告.docx"), "bg"));
        assert!(filter_matches(&filter_search_key("新建 文件夹"), "xjwjj"));
        // 输入中文时直接按原名子串匹配
        assert!(filter_matches(&filter_search_key("文档"), "文"));
        assert!(!filter_matches(&filter_search_key("文档"), "xx"));
    }

    #[cfg(windows)]
    #[test]
    fn pinyin_boundaries_cover_common_folders() {
        assert_eq!(windows_api::pinyin_initial('文'), Some(b'W'));
        assert_eq!(windows_api::pinyin_initial('档'), Some(b'D'));
        assert_eq!(windows_api::pinyin_initial('桌'), Some(b'Z'));
        assert_eq!(windows_api::pinyin_initial('面'), Some(b'M'));
        assert_eq!(windows_api::pinyin_initial('图'), Some(b'T'));
        assert_eq!(windows_api::pinyin_initial('片'), Some(b'P'));
        assert_eq!(windows_api::pinyin_initial('主'), Some(b'Z'));
        assert_eq!(windows_api::pinyin_initial('目'), Some(b'M'));
        assert_eq!(windows_api::pinyin_initial('录'), Some(b'L'));
        assert_eq!(windows_api::pinyin_initial('A'), None);
    }

    #[test]
    fn default_font_size_is_twelve() {
        assert_eq!(FONT_SIZE_DEFAULT, 12);
        assert_eq!(normalize_font_size(12.4), 12);
        assert_eq!(normalize_font_size(99.0), FONT_SIZE_MAX);
    }

    #[cfg(windows)]
    #[test]
    fn font_catalog_reads_every_system_font() {
        let fonts = system_fonts();
        assert!(!fonts.is_empty(), "Windows Fonts folder must contain fonts");
        assert!(fonts
            .iter()
            .all(|font| !font.id.is_empty() && font.path.is_file()));
        let default = default_font_id();
        assert!(fonts
            .iter()
            .any(|font| font.id.eq_ignore_ascii_case(&default)));
        assert_eq!(resolve_font_id(&default.to_ascii_uppercase()), Some(default));
    }

    #[cfg(windows)]
    #[test]
    fn font_ids_are_migrated_and_candidates_are_unique() {
        let default = default_font_id();
        assert_eq!(resolve_font_id("noto-sans-sc-w325"), Some(default.clone()));
        assert_eq!(resolve_font_id("w325"), Some(default.clone()));
        assert_eq!(resolve_font_id("1"), Some(default.clone()));
        assert_eq!(resolve_font_id("  "), None);
        assert_eq!(resolve_font_id("dengxian"), resolve_font_id("deng"));
        let candidates = font_candidates_for(&default);
        assert!(!candidates.is_empty());
        let mut seen = std::collections::HashSet::new();
        for path in &candidates {
            assert!(path.is_file());
            assert!(seen.insert(path.clone()), "duplicate candidate: {path:?}");
        }
    }

    /// 构造一份最小 sfnt `name` 表：en-US 的 Family=Bold 记录 + 中文 Family，
    /// 验证英文完整名优先、Subfamily 能拼进显示名。
    #[test]
    fn parse_font_name_table_prefers_english_full_name() {
        let count = 3u16;
        let string_offset = 6 + count * 12;
        let mut table = vec![0u8; string_offset as usize];
        table[2..4].copy_from_slice(&count.to_be_bytes());
        table[4..6].copy_from_slice(&string_offset.to_be_bytes());
        let records = [
            (3u16, 1u16, 0x0409u16, 1u16, 30u16, 0u16), // Microsoft YaHei
            (3, 1, 0x0409, 2, 8, 30),                   // Bold
            (3, 1, 0x0804, 1, 8, 38),                   // 微软雅黑（本地化，应被忽略）
        ];
        for (index, fields) in records.iter().enumerate() {
            let at = 6 + index * 12;
            let (platform, encoding, language, name_id, length, offset) = *fields;
            for (slot, value) in [platform, encoding, language, name_id, length, offset]
                .iter()
                .enumerate()
            {
                table[at + slot * 2..at + slot * 2 + 2].copy_from_slice(&value.to_be_bytes());
            }
        }
        for text in ["Microsoft YaHei", "Bold", "微软雅黑"] {
            for unit in text.encode_utf16() {
                table.extend_from_slice(&unit.to_be_bytes());
            }
        }
        let (family, subfamily) = parse_font_name_table(&table).expect("name table must parse");
        assert_eq!(family, "Microsoft YaHei");
        assert_eq!(subfamily, "Bold");
        assert_eq!(font_label(&family, &subfamily), "Microsoft YaHei Bold");
        assert_eq!(font_label("Arial", "Regular"), "Arial");
        assert!(parse_font_name_table(&[0u8; 4]).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn font_catalog_shows_full_names_and_accepts_them_as_ids() {
        let fonts = system_fonts();
        assert!(fonts
            .iter()
            .all(|font| !font.label.is_empty() && font.path.is_file()));
        let mut labels = HashSet::new();
        for font in fonts {
            assert!(
                labels.insert(font.label.to_ascii_lowercase()),
                "duplicate font label: {}",
                font.label
            );
        }
        // 置顶的默认字体之外，其余按完整名称排序。
        for pair in fonts.iter().skip(1).collect::<Vec<_>>().windows(2) {
            assert!(pair[0].label.to_ascii_lowercase() <= pair[1].label.to_ascii_lowercase());
        }
        if let Some(font) = fonts.iter().find(|font| font.id.eq_ignore_ascii_case("msyh")) {
            assert!(font.label.contains("Microsoft YaHei"), "{}", font.label);
            assert_eq!(font_display_name("msyh"), font.label);
            assert_eq!(resolve_font_id("Microsoft YaHei"), Some(font.id.clone()));
        }
        if let Some(font) = fonts
            .iter()
            .find(|font| font.id.eq_ignore_ascii_case("segoeui"))
        {
            assert!(font.label.contains("Segoe UI"), "{}", font.label);
            assert_eq!(resolve_font_id("Segoe UI"), Some(font.id.clone()));
        }
    }
}

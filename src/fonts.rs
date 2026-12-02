//! 系统字体：枚举字体目录、解析 sfnt `name` 表、字体回退链与字号。

use crate::prelude::*;

/// 界面字体：下拉框列出 Windows 系统字体目录（`%SystemRoot%\Fonts`）里
/// 所有 TrueType / OpenType 字体，显示从字体文件 name 表读出的完整名称
/// （`Microsoft YaHei`、`Segoe UI`…），而不是 `msyh` 这样的文件名简称。
/// 配置里 `[System] Font=<字体文件名去掉扩展名>`：文件名稳定且唯一，作为 ID；
/// 手写配置与命令行也接受完整字体名。默认字体按系统 UI 语言决定：
/// 中文系统用微软雅黑 `msyh`，其它系统用 Segoe UI `segoeui`。
/// 字体文件不随发布包分发；缺失或无法解析时顺次回退到后面的候选字体。
#[derive(Clone, Debug)]
pub(crate) struct SystemFont {
    /// 字体文件名去掉扩展名：配置文件里的稳定 ID。
    pub(crate) id: String,
    /// 下拉框显示的完整字体名（英文 Family，必要时附带 Subfamily）。
    pub(crate) label: String,
    pub(crate) path: PathBuf,
}

/// 系统字体目录只扫描一次；下拉框、配置读写与字体安装共用这份快照。
pub(crate) static SYSTEM_FONTS: OnceLock<Vec<SystemFont>> = OnceLock::new();

pub(crate) fn system_fonts() -> &'static [SystemFont] {
    SYSTEM_FONTS.get_or_init(enumerate_system_fonts).as_slice()
}

/// 把 name 表里的原始字节解成文字。Windows / Unicode 平台是 UTF-16BE，
/// 老式 Mac 名称是 MacRoman，这里按 Latin-1 近似处理（英文名称不受影响）。
pub(crate) fn decode_font_name(platform: u16, raw: &[u8]) -> Option<String> {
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
pub(crate) fn parse_font_name_table(table: &[u8]) -> Option<(String, String)> {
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
pub(crate) fn read_font_names(path: &Path) -> Option<(String, String)> {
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
pub(crate) fn font_label(family: &str, subfamily: &str) -> String {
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
pub(crate) fn font_display_name(id: &str) -> String {
    system_fonts()
        .iter()
        .find(|font| font.id.eq_ignore_ascii_case(id))
        .map(|font| font.label.clone())
        .unwrap_or_else(|| id.to_string())
}

/// 中文版 Windows：系统 UI 语言或用户 UI 语言的主语言是中文即算。
#[cfg(windows)]
pub(crate) fn is_chinese_windows() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDefaultUILanguage() -> u16;
        fn GetUserDefaultUILanguage() -> u16;
    }
    let languages = unsafe { [GetSystemDefaultUILanguage(), GetUserDefaultUILanguage()] };
    languages.iter().any(|lang| lang & 0x3ff == 0x04)
}

#[cfg(not(windows))]
pub(crate) fn is_chinese_windows() -> bool {
    false
}

/// 出厂默认字体 ID：中文系统微软雅黑，其余 Segoe UI；两者都不存在时依次
/// 试常见字体，最后退回扫描结果的第一项（列表为空时用 `segoeui` 占位）。
pub(crate) fn default_font_id() -> String {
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
pub(crate) fn enumerate_system_fonts() -> Vec<SystemFont> {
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
pub(crate) fn normalize_font_name(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_whitespace() && !matches!(ch, '-' | '_' | '(' | ')' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// 把配置值 / 命令行值解析成字体 ID。兼容旧版短 ID、内置字体 ID 与编号，
/// 也接受完整字体名或文件名片段；解析不了返回 None，由调用方使用默认字体。
pub(crate) fn resolve_font_id(value: &str) -> Option<String> {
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

pub(crate) fn push_font_path(paths: &mut Vec<PathBuf>, wanted: &str) {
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
pub(crate) fn font_candidates_for(id: &str) -> Vec<PathBuf> {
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

/// 命令行 / 环境变量里显式指定的字体（`--font=` / `RUFDIR_FONT`）。
/// 接受字体文件名（`--font=simhei`）、完整字体名（`--font="Microsoft YaHei"`）
/// 与旧版 ID；优先级高于配置文件；没指定或值不认识时返回 `None`。
pub(crate) fn resolve_font_arg() -> Option<String> {
    let requested = std::env::args()
        .find_map(|a| a.strip_prefix("--font=").map(|s| s.to_string()))
        .or_else(|| std::env::var("RUFDIR_FONT").ok())?;
    resolve_font_id(&requested)
}

/// 界面字号范围（整数 px），与配置窗口的滑块一致。
pub(crate) const FONT_SIZE_MIN: u8 = 8;

pub(crate) const FONT_SIZE_MAX: u8 = 32;

pub(crate) const FONT_SIZE_DEFAULT: u8 = 12;

pub(crate) fn normalize_font_size(value: f32) -> u8 {
    value
        .round()
        .clamp(f32::from(FONT_SIZE_MIN), f32::from(FONT_SIZE_MAX))
        as u8
}

/// 命令行 / 环境变量里显式指定的字号（`--font-size=` / `RUFDIR_FONT_SIZE`）。
pub(crate) fn resolve_font_size_arg() -> Option<u8> {
    let requested = std::env::args()
        .find_map(|a| a.strip_prefix("--font-size=").map(|s| s.to_string()))
        .or_else(|| std::env::var("RUFDIR_FONT_SIZE").ok())?;
    requested.parse::<f32>().ok().map(normalize_font_size)
}

/// 只调整字号，字体族/颜色/间距保持不变。启动与运行时切换都走这里。
/// 其余 TextStyle 按 egui 默认比例缩放：Small 0.72×、Heading 1.44×。
///
/// egui 为 Dark / Light 各存一份 Style，`set_visuals` 会根据当前配色换用
/// 其中一份。只改当前那份的话，启动时设置主题或运行中切换配色都会把字号
/// 悄悄还原成默认值，所以这里两套 Style 一起改。
pub(crate) fn install_font_size(ctx: &egui::Context, size: f32) {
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
pub(crate) fn default_size_window_title(en: &'static str, zh: &'static str) -> egui::RichText {
    egui::RichText::new(crate::tr(en, zh)).size(f32::from(FONT_SIZE_DEFAULT))
}

/// 已加载字体字节缓存：切换字体时反复 `set_fonts` 不再重复泄漏同一份数据。
pub(crate) static FONT_CACHE: OnceLock<Mutex<HashMap<PathBuf, &'static [u8]>>> = OnceLock::new();

pub(crate) fn load_font_bytes(path: &Path) -> Option<&'static [u8]> {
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
pub(crate) fn install_chinese_font(ctx: &egui::Context, candidates: &[PathBuf]) -> bool {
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

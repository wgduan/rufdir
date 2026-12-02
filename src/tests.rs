//! 单元测试：快速过滤、字体目录与 name 表解析。

use crate::prelude::*;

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

//! Unit tests: quick filter, system font directory and name-table parsing.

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

#[test]
fn preview_visible_tracks_active_preview_tab() {
    let mut panes = vec![FilePane::drives(), FilePane::drives()];
    assert!(!preview_visible(&panes));
    panes[1]
        .tabs
        .push(Tab::preview(PathBuf::from("sample.txt")));
    panes[1].active = 1;
    assert!(preview_visible(&panes));
    panes[1].active = 0;
    assert!(!preview_visible(&panes));
}

#[test]
fn active_preview_tab_is_found_without_file_selection() {
    let mut panes = vec![FilePane::drives(), FilePane::drives()];
    assert!(panes[0].active_tab().selected.is_empty());
    panes[1]
        .tabs
        .push(Tab::preview(PathBuf::from("sample.txt")));
    panes[1].active = 1;
    assert_eq!(active_preview_tab(&panes), Some((1, 1)));
}

#[test]
fn address_bar_editing_is_detected_from_tab_state() {
    let mut panes = vec![FilePane::drives(), FilePane::drives()];
    assert!(!FileExplorerApp::address_bar_editing(&panes));
    panes[1].active_mut().path_editing = true;
    assert!(FileExplorerApp::address_bar_editing(&panes));
}

#[cfg(windows)]
#[test]
fn filter_matches_chinese_pinyin_initials() {
    // Search key = lowercase original name + '\0' + pinyin initial string
    assert_eq!(filter_search_key("\u{6587}\u{6863}"), "\u{6587}\u{6863}\0wd");
    assert_eq!(filter_search_key("\u{4e3b}\u{76ee}\u{5f55}"), "\u{4e3b}\u{76ee}\u{5f55}\0zml");
    assert!(filter_matches(&filter_search_key("\u{6587}\u{6863}"), "wd"));
    assert!(filter_matches(&filter_search_key("\u{684c}\u{9762}"), "zm"));
    assert!(filter_matches(&filter_search_key("\u{62a5}\u{544a}.docx"), "bg"));
    assert!(filter_matches(&filter_search_key("\u{65b0}\u{5efa} \u{6587}\u{4ef6}\u{5939}"), "xjwjj"));
    // When the input is Chinese, match it directly against the original name substring
    assert!(filter_matches(&filter_search_key("\u{6587}\u{6863}"), "\u{6587}"));
    assert!(!filter_matches(&filter_search_key("\u{6587}\u{6863}"), "xx"));
}

#[cfg(windows)]
#[test]
fn pinyin_boundaries_cover_common_folders() {
    assert_eq!(windows_api::pinyin_initial('\u{6587}'), Some(b'W'));
    assert_eq!(windows_api::pinyin_initial('\u{6863}'), Some(b'D'));
    assert_eq!(windows_api::pinyin_initial('\u{684c}'), Some(b'Z'));
    assert_eq!(windows_api::pinyin_initial('\u{9762}'), Some(b'M'));
    assert_eq!(windows_api::pinyin_initial('\u{56fe}'), Some(b'T'));
    assert_eq!(windows_api::pinyin_initial('\u{7247}'), Some(b'P'));
    assert_eq!(windows_api::pinyin_initial('\u{4e3b}'), Some(b'Z'));
    assert_eq!(windows_api::pinyin_initial('\u{76ee}'), Some(b'M'));
    assert_eq!(windows_api::pinyin_initial('\u{5f55}'), Some(b'L'));
    assert_eq!(windows_api::pinyin_initial('A'), None);
}

#[cfg(windows)]
#[test]
fn name_sort_uses_chinese_pinyin_order() {
    let names = ["\u{4e2d}\u{6587}", "\u{6587}\u{4ef6}", "\u{963f}\u{6770}", "\u{5317}\u{4eac}", "\u{5927}\u{8fde}", "\u{5e7f}\u{5dde}", "\u{4e0a}\u{6d77}", "\u{6df1}\u{5733}", "album", "Zebra"];
    let mut tab = Tab::drives();
    tab.entries = names
        .iter()
        .map(|name| FileEntry {
            name: (*name).to_string(),
            path: PathBuf::from(format!("C:\\{name}")),
            is_dir: false,
            size: 0,
            modified: 0,
        })
        .collect();
    tab.sort = SortColumn::Name;
    tab.ascending = true;
    tab.sort_entries();
    // Windows zh-CN collation: ASCII first, then Chinese by pinyin (a < b < d < g < s < s < w < z).
    assert_eq!(tab.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        vec!["album", "Zebra", "\u{963f}\u{6770}", "\u{5317}\u{4eac}", "\u{5927}\u{8fde}", "\u{5e7f}\u{5dde}", "\u{4e0a}\u{6d77}", "\u{6df1}\u{5733}", "\u{6587}\u{4ef6}", "\u{4e2d}\u{6587}"]);

    tab.ascending = false;
    tab.sort_entries();
    assert_eq!(tab.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        vec!["\u{4e2d}\u{6587}", "\u{6587}\u{4ef6}", "\u{6df1}\u{5733}", "\u{4e0a}\u{6d77}", "\u{5e7f}\u{5dde}", "\u{5927}\u{8fde}", "\u{5317}\u{4eac}", "\u{963f}\u{6770}", "Zebra", "album"]);
}

#[test]
fn size_and_modified_sort_start_descending() {
    let mut tab = Tab::new(std::env::temp_dir());
    tab.toggle_sort(SortColumn::Size);
    assert!(tab.sort == SortColumn::Size);
    assert!(!tab.ascending);
    tab.toggle_sort(SortColumn::Size);
    assert!(tab.ascending);
    tab.toggle_sort(SortColumn::Modified);
    assert!(tab.sort == SortColumn::Modified);
    assert!(!tab.ascending);
    tab.toggle_sort(SortColumn::Name);
    assert!(tab.sort == SortColumn::Name);
    assert!(tab.ascending);
}

#[test]
fn transfer_messages_cover_progress_and_result() {
    let job = TransferJob {
        id: 0,
        sources: vec![PathBuf::from("C:\\a.txt")],
        dest_dir: PathBuf::from("D:\\out"),
        is_move: false,
        overwrite: false,
        is_paste: false,
        describe: "\"a.txt\"".to_string(),
    };
    let progress = transfer_progress(&job);
    assert!(progress.contains("\"a.txt\""));
    assert!(progress.contains(&job.dest_dir.display().to_string()));

    let (done, alert) = transfer_result_message(&job, 1, &[]);
    assert!(!alert);
    assert!(done.contains("1 items"));
    let (failed, alert) = transfer_result_message(&job, 0, &["access denied".to_string()]);
    assert!(alert);
    assert!(failed.contains("access denied"));

    let mut paste = job.clone();
    paste.is_paste = true;
    assert_ne!(transfer_progress(&paste), progress);
    assert_ne!(transfer_result_message(&paste, 1, &[]).0, done);
    let mut move_job = job;
    move_job.is_move = true;
    assert_ne!(transfer_progress(&move_job), progress);
}

#[test]
fn directory_watch_only_tracks_real_directories() {
    assert!(watchable(TabSource::Directory));
    assert!(!watchable(TabSource::Drives));
    assert!(!watchable(TabSource::Network));
    assert!(!watchable(TabSource::Preview));
}

#[test]
fn directory_change_matches_only_the_reported_directory() {
    let mut changed = HashSet::new();
    changed.insert(PathBuf::from(r"C:\\Photos"));
    assert!(path_matches(Path::new(r"C:\\Photos"), &changed));
    assert!(!path_matches(Path::new(r"C:\\Photos\\2026"), &changed));
    assert!(!path_matches(Path::new(r"C:\\Music"), &changed));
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

/// Build a minimal sfnt `name` table: an en-US Family=Bold record plus a Chinese Family,
/// to verify that the English full name wins and Subfamily is appended to the display name.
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
        (3, 1, 0x0804, 1, 8, 38),                   // Microsoft YaHei (localized name, should be ignored)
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
    for text in ["Microsoft YaHei", "Bold", "\u{5fae}\u{8f6f}\u{96c5}\u{9ed1}"] {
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
    // Apart from the pinned default font, sort the rest by full name.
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

#[test]
fn favorite_reorder_moves_items_and_ignores_noops() {
    fn sample() -> Vec<(String, PathBuf)> {
        ["A", "B", "C", "D"]
            .iter()
            .map(|label| (label.to_string(), PathBuf::from(label)))
            .collect()
    }
    fn labels(items: &[(String, PathBuf)]) -> Vec<&str> {
        items.iter().map(|(label, _)| label.as_str()).collect()
    }

    let mut favorites = sample();
    assert!(FileExplorerApp::reorder_favorite(&mut favorites, 0, 3));
    assert_eq!(labels(&favorites), ["B", "C", "A", "D"]);

    let mut favorites = sample();
    assert!(FileExplorerApp::reorder_favorite(&mut favorites, 3, 0));
    assert_eq!(labels(&favorites), ["D", "A", "B", "C"]);

    let mut favorites = sample();
    assert!(FileExplorerApp::reorder_favorite(&mut favorites, 1, 4));
    assert_eq!(labels(&favorites), ["A", "C", "D", "B"]);

    for (from, insert_at) in [(1, 2), (0, 0), (4, 0), (0, 5)] {
        let mut favorites = sample();
        assert!(!FileExplorerApp::reorder_favorite(&mut favorites, from, insert_at));
        assert_eq!(labels(&favorites), ["A", "B", "C", "D"]);
    }
}

#[test]
fn format_template_substitutes_positional_placeholders() {
    assert_eq!(
        crate::format_template("{} items selected · total {}", &["3".to_owned(), "10".to_owned()]),
        "3 items selected · total 10"
    );
    // Extra placeholders with no args stay literal; extra args are ignored.
    assert_eq!(crate::format_template("{} and {}", &["a".to_owned()]), "a and {}");
    assert_eq!(crate::format_template("no args", &["x".to_owned()]), "no args");
}

#[test]
fn language_codes_are_parsed_with_aliases() {
    // Without init_languages() the table is empty; from_config still accepts built-in en/zh codes.
    assert_eq!(crate::Language::from_config("en").unwrap().code(), 0);
    assert_eq!(crate::Language::from_config("English").unwrap().code(), 0);
    assert_eq!(crate::Language::from_config("zh").unwrap().code(), 1);
    assert!(crate::Language::from_config("\u{4e2d}\u{6587}").is_none());
    assert!(crate::Language::from_config("klingon").is_none());
}

#[test]
fn language_resources_have_matching_keys() {
    let load = |name: &str| -> std::collections::HashMap<String, serde_json::Value> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("lang").join(name);
        let text = std::fs::read_to_string(path).unwrap();
        serde_json::from_str(&text).unwrap()
    };
    let en = load("en.json");
    let zh = load("zh.json");
    assert!(en.len() > 100, "en resource too small: {}", en.len());
    assert_eq!(en.keys().collect::<std::collections::HashSet<_>>(), zh.keys().collect::<std::collections::HashSet<_>>());
    assert_eq!(en.get("_language_name").unwrap().as_str(), Some("English"));
    assert_eq!(zh.get("_language_name").unwrap().as_str(), Some("\u{4e2d}\u{6587}"));
}

#[test]
fn theme_codes_are_parsed_with_aliases() {
    init_themes();
    assert_eq!(crate::Theme::from_config("rust").unwrap().code(), 0);
    assert!(crate::Theme::from_config("\u{94c1}\u{9508}").is_none());
    assert_eq!(crate::Theme::from_config("dark").unwrap().code(), 1);
    assert!(crate::Theme::from_config("\u{6df1}\u{8272}").is_none());
    assert_eq!(crate::Theme::from_config("light").unwrap().code(), 2);
    assert!(crate::Theme::from_config("\u{6d45}\u{8272}").is_none());
    assert_eq!(crate::Theme::from_config("ocean").unwrap().code(), 3);
    assert!(crate::Theme::from_config("unknown").is_none());
}

#[test]
fn theme_resources_have_all_key_colors() {
    let load = |name: &str| -> serde_json::Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("themes")
            .join(name);
        let text = std::fs::read_to_string(path).unwrap();
        serde_json::from_str(&text).unwrap()
    };
    let required = [
        "panel_fill",
        "window_fill",
        "extreme_bg",
        "faint_bg",
        "selection_bg",
        "accent",
        "hyperlink",
        "border",
        "hovered_bg",
        "active_bg",
    ];
    for name in ["rust.json", "light.json", "dark.json", "ocean.json"] {
        let value = load(name);
        let object = value.as_object().unwrap();
        assert!(object.contains_key("_theme_name"), "{} missing name", name);
        assert!(object.contains_key("base"), "{} missing base", name);
        let colors = object.get("colors").unwrap().as_object().unwrap();
        for key in required {
            let val = colors.get(key).unwrap_or_else(|| panic!("{} missing {}", name, key));
            assert!(val.as_str().unwrap_or("").starts_with('#'), "{} bad {}", name, key);
        }
    }
}

#[test]
fn config_usability_and_repair_helpers() {
    // A healthy config (even with only one recognized section) is left alone.
    assert!(config_text_is_usable("[Panes]\nLayout=horizontal\n"));
    assert!(config_text_is_usable("[Favorites]\n\n[Window]\n"));
    assert!(!config_text_is_usable("[\u{5206}\u{680f}]\n")); // Chinese section names are no longer accepted
    // Garbage / truncated writes / binary content are detected as damage.
    assert!(!config_text_is_usable(""));
    assert!(!config_text_is_usable("not an ini file at all"));
    assert!(!config_text_is_usable("[Unknown]\nx=1\n"));

    // Recognizable lines are salvaged from a damaged config.
    let damaged = "[System]\nLanguage=zh\nFontSize=20\n[Panes]\nLayout=vertical\nPane0=1|D:\\work\n[Theme]\nMode=ocean\n";
    let salvaged = salvage_config(damaged);
    assert_eq!(
        salvaged,
        vec![
            ("System", "Language".to_string(), "zh".to_string()),
            ("System", "FontSize".to_string(), "20".to_string()),
            ("Panes", "Layout".to_string(), "vertical".to_string()),
            ("Panes", "Pane0".to_string(), "1|D:\\work".to_string()),
            ("Theme", "Mode".to_string(), "ocean".to_string()),
        ]
    );

    // Rebuilt config starts from the template and keeps the user's values.
    let mut rebuilt = MINIMAL_CONFIG.to_string();
    for (section, key, value) in salvaged {
        set_config_value(&mut rebuilt, section, &key, &value);
    }
    assert!(rebuilt.contains("Language=zh\n"));
    assert!(rebuilt.contains("FontSize=20\n"));
    assert!(rebuilt.contains("Layout=vertical\n"));
    assert!(rebuilt.contains("Pane0=1|D:\\work\n"));
    assert!(rebuilt.contains("Mode=ocean\n"));
    assert!(rebuilt.contains("[Favorites]"));
    assert!(config_text_is_usable(&rebuilt));
}

#[test]
fn default_favorites_resolve_real_directories() {
    let favorites = default_favorites();
    assert!(!favorites.is_empty(), "default favorites must not be empty");
    let mut seen = HashSet::new();
    for (label, path) in favorites {
        assert!(!label.is_empty());
        assert!(path.is_absolute(), "favorite must be absolute: {}", path.display());
        assert!(path.is_dir(), "favorite must exist: {}", path.display());
        assert!(seen.insert(path), "duplicate default favorite");
    }

    #[cfg(windows)]
    {
        use windows_api::KnownFolder;
        for kind in [
            KnownFolder::Desktop,
            KnownFolder::Documents,
            KnownFolder::Downloads,
            KnownFolder::Pictures,
            KnownFolder::Music,
            KnownFolder::Videos,
        ] {
            if let Some(path) = windows_api::known_folder(kind) {
                assert!(
                    path.is_absolute(),
                    "known folder must be absolute: {}",
                    path.display()
                );
            }
        }
    }
}

#[test]
fn copy_conflict_detection_and_overwrite() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base = std::env::temp_dir().join(format!("rufdir_copy_conflict_{}_{}", std::process::id(), unique));
    let source_dir = base.join("source");
    let dest_dir = base.join("dest");
    fs::create_dir_all(&source_dir).unwrap();
    fs::create_dir_all(&dest_dir).unwrap();
    let source = source_dir.join("same.txt");
    let existing = dest_dir.join("same.txt");
    fs::write(&source, b"new content").unwrap();
    fs::write(&existing, b"old content").unwrap();

    assert_eq!(
        conflicting_names(&[source.clone()], &dest_dir, false),
        vec!["same.txt".to_string()]
    );
    // A move into the item's own parent is not a collision.
    assert!(conflicting_names(&[existing.clone()], &dest_dir, true).is_empty());

    // Rename mode: keep the existing item and create the "… - copy" variant.
    let renamed = unique_dest(&dest_dir, &source);
    let (done, failures) = transfer_paths(&[source.clone()], &dest_dir, false, false);
    assert_eq!(done, 1);
    assert!(failures.is_empty());
    assert_eq!(fs::read_to_string(&existing).unwrap(), "old content");
    assert_eq!(fs::read_to_string(&renamed).unwrap(), "new content");

    // Overwrite mode: replace the existing item at the exact target name.
    let (done, failures) = transfer_paths(&[source.clone()], &dest_dir, false, true);
    assert_eq!(done, 1);
    assert!(failures.is_empty());
    assert_eq!(fs::read_to_string(&existing).unwrap(), "new content");

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn paste_conflict_detection_reports_only_colliding_names() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base = std::env::temp_dir().join(format!(
        "rufdir_paste_conflict_{}_{}",
        std::process::id(),
        unique
    ));
    let source_dir = base.join("source");
    let dest_dir = base.join("dest");
    fs::create_dir_all(&source_dir).unwrap();
    fs::create_dir_all(&dest_dir).unwrap();
    let clash = source_dir.join("clash.txt");
    let clean = source_dir.join("clean.txt");
    fs::write(&clash, b"new").unwrap();
    fs::write(&clean, b"data").unwrap();
    fs::write(dest_dir.join("clash.txt"), b"old").unwrap();

    // The paste prompt must only list the name the user actually has to decide about.
    assert_eq!(
        conflicting_names(&[clash.clone(), clean], &dest_dir, false),
        vec!["clash.txt".to_string()]
    );
    // A cut paste reports colliding sources, but a source already in the target is a no-op.
    assert_eq!(
        conflicting_names(&[clash], &dest_dir, true),
        vec!["clash.txt".to_string()]
    );
    assert!(conflicting_names(&[dest_dir.join("clash.txt")], &dest_dir, true).is_empty());

    let _ = fs::remove_dir_all(&base);
}

mod address;
mod config;
mod delete;
mod favorites;
mod filter;
mod hidden;
mod history;
mod legacy;
mod preview;
mod tab_drag;
mod unc;

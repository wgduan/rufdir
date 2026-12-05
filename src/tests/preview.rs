//! Preview content loading and classification tests.

use crate::prelude::*;
use crate::*;

#[test]
fn preview_file_types_are_classified() {
    let path = |name: &str| PathBuf::from("C:\\files").join(name);
    assert!(preview::is_text_file(&path("notes.md")));
    assert!(preview::is_text_file(&path("main.RS")));
    assert!(!preview::is_text_file(&path("movie.mp4")));
    assert!(preview::is_image_file(&path("photo.JPG")));
    assert!(preview::is_image_file(&path("frame.webp")));
    assert!(preview::is_video_file(&path("movie.MP4")));
    assert!(preview::is_video_file(&path("clip.mkv")));
    assert!(!preview::is_video_file(&path("notes.md")));
    assert!(is_pdf_file(&path("manual.PDF")));
    assert!(is_office_file(&path("report.DOCX")));
    assert!(is_office_file(&path("sheet.xlsx")));
    assert!(is_office_file(&path("slides.pptx")));
}

#[test]
fn preview_tabs_are_transient() {
    let file = PathBuf::from("C:\\files\\notes.md");
    let tab = Tab::preview(file.clone());
    assert_eq!(tab.source, TabSource::Preview);
    assert_eq!(tab.path, file);
    assert!(tab.entries.is_empty());

    let mut pane = FilePane::new(file.parent().unwrap().to_path_buf());
    pane.tabs = vec![Tab::preview(file)];
    pane.active = 0;
    pane.close_tab(0);
    assert_eq!(pane.tabs.len(), 1);
    assert_ne!(pane.tabs[0].source, TabSource::Preview);
}

#[test]
fn preview_loads_plain_text() {
    let path = std::env::temp_dir().join("rufdir_preview_test.txt");
    fs::write(&path, b"hello preview").unwrap();
    assert!(matches!(
        preview::load(&path),
        PreviewData::Text { truncated: false, .. }
    ));
    let _ = fs::remove_file(path);
}

#[test]
fn unsupported_preview_carries_file_details() {
    let dir = std::env::temp_dir().join("rufdir_unsupported_test");
    let _ = fs::create_dir_all(&dir);
    let file = dir.join("sample.xyz");
    fs::write(&file, b"data").unwrap();
    match PreviewData::unsupported_for(&file) {
        PreviewData::Unsupported {
            name,
            is_dir,
            kind,
            size,
            ..
        } => {
            assert_eq!(name, "sample.xyz");
            assert!(!is_dir);
            assert!(kind.contains("XYZ"));
            assert_eq!(size, 4);
        }
        _ => panic!("expected unsupported preview"),
    }
    match PreviewData::unsupported_for(&dir) {
        PreviewData::Unsupported { is_dir, .. } => assert!(is_dir),
        _ => panic!("expected unsupported preview for folder"),
    }
    let _ = fs::remove_file(file);
    let _ = fs::remove_dir(dir);
}

#[cfg(windows)]
#[test]
fn binary_unknown_extension_falls_back_to_details_not_text() {
    // A DLL-like binary must never be decoded as text replacement characters. With no shell
    // thumbnail provider it should surface as Unsupported so the UI shows icon + file details.
    let path = std::env::temp_dir().join("rufdir_binary_test.dll");
    let mut payload = b"MZ".to_vec();
    payload.extend(std::iter::repeat(0u8).take(1024));
    fs::write(&path, &payload).unwrap();
    match preview::load(&path) {
        PreviewData::Unsupported { .. } => {}
        PreviewData::Text { .. } => panic!("binary payload must not be previewed as text"),
        other => panic!(
            "expected unsupported preview, got another variant: {}",
            other.status_key()
        ),
    }
    let _ = fs::remove_file(path);
}

#[test]
fn large_shell_icon_can_be_extracted() {
    // Manual smoke test: set RUFDIR_TEST_ICON to a folder or file path.
    // Shell icon extraction needs an interactive desktop; a headless test host may return None.
    let Ok(path) = std::env::var("RUFDIR_TEST_ICON") else {
        return;
    };
    if let Some((_, width, height)) = windows_icons::large_icon_rgba(std::path::Path::new(&path)) {
        assert!(width >= 32 && height >= 32, "icon too small: {}x{}", width, height);
    }
}

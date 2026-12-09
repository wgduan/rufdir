//! Hidden / system entry filtering in the file list.

use crate::prelude::*;
use crate::*;

#[cfg(windows)]
fn set_attributes(path: &Path, attributes: u32) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileAttributesW(path: *const u16, attributes: u32) -> i32;
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    assert_ne!(
        unsafe { SetFileAttributesW(wide.as_ptr(), attributes) },
        0,
        "set attributes"
    );
}

#[test]
#[cfg(windows)]
fn hidden_and_system_files_are_filtered_when_disabled() {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x02;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x04;
    let dir = std::env::temp_dir().join(format!("rufdir-hidden-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let visible = dir.join("visible.txt");
    let hidden = dir.join("desktop.ini");
    std::fs::write(&visible, b"visible").expect("write visible file");
    std::fs::write(&hidden, b"hidden").expect("write hidden file");
    set_attributes(&hidden, FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM);

    set_show_hidden_system(false);
    let tab = Tab::new(dir.clone());
    assert!(tab.entries.iter().any(|e| e.path == visible));
    assert!(!tab.entries.iter().any(|e| e.path == hidden));

    set_show_hidden_system(true);
    let tab = Tab::new(dir.clone());
    assert!(tab.entries.iter().any(|e| e.path == hidden));
    set_show_hidden_system(false);

    std::fs::remove_dir_all(&dir).expect("remove temp dir");
}

#[test]
#[cfg(windows)]
fn hidden_attribute_is_detected_on_both_files_and_directories() {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x02;
    let dir = std::env::temp_dir().join(format!("rufdir-hidden-attrs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let file = dir.join("file.txt");
    std::fs::write(&file, b"x").expect("write file");
    set_attributes(&file, FILE_ATTRIBUTE_HIDDEN);
    assert!(should_hide_entry(
        &std::fs::metadata(&file).expect("metadata")
    ));

    let hidden_dir = dir.join("hidden_dir");
    std::fs::create_dir(&hidden_dir).expect("create dir");
    set_attributes(&hidden_dir, FILE_ATTRIBUTE_HIDDEN);
    assert!(should_hide_entry(
        &std::fs::metadata(&hidden_dir).expect("metadata")
    ));

    assert!(!should_hide_entry(
        &std::fs::metadata(&dir).expect("metadata")
    ));
    std::fs::remove_dir_all(&dir).expect("remove temp dir");
}

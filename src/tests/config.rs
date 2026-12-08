//! Sidebar width configuration parsing.

use super::*;

#[test]
fn sidebar_width_is_read_from_its_section() {
    let text = "[Panes]\nLayout=horizontal\n\n[Sidebar]\nCollapsed=0\nWidth=312\n\n[System]\nFontSize=12\n";
    assert_eq!(parse_sidebar_width(text), Some(312.0));
}

#[test]
fn sidebar_width_is_ignored_outside_its_section() {
    let text = "[Panes]\nWidth=312\n\n[System]\nWidth=400\n";
    assert_eq!(parse_sidebar_width(text), None);
}

#[test]
fn sidebar_width_rejects_invalid_values() {
    let base = "[Sidebar]\nCollapsed=0\n";
    assert_eq!(parse_sidebar_width(&format!("{base}Width=nan\n")), None);
    assert_eq!(parse_sidebar_width(&format!("{base}Width=20\n")), None);
    assert_eq!(parse_sidebar_width(&format!("{base}Width=99999\n")), None);
    assert_eq!(parse_sidebar_width(base), None);
}

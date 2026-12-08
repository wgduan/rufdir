//! Tests for quick-filter keyboard navigation and filter lifetime.

use crate::prelude::*;
use crate::*;

fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn filter_navigation_keys_are_removed_from_egui_input() {
    for key in [
        egui::Key::ArrowUp,
        egui::Key::ArrowDown,
        egui::Key::PageUp,
        egui::Key::PageDown,
        egui::Key::Home,
        egui::Key::End,
        egui::Key::Enter,
    ] {
        assert!(is_filter_navigation_key(&key_event(
            key,
            egui::Modifiers::NONE
        )));
        assert!(is_filter_navigation_key(&key_event(
            key,
            egui::Modifiers::SHIFT
        )));
    }
    // Tab and letter keys still belong to egui / the TextEdit while filtering.
    assert!(!is_filter_navigation_key(&key_event(
        egui::Key::Tab,
        egui::Modifiers::NONE
    )));
    assert!(!is_filter_navigation_key(&key_event(
        egui::Key::A,
        egui::Modifiers::NONE
    )));
}

#[test]
fn filter_navigation_keys_ignore_modifiers_and_releases() {
    assert!(!is_filter_navigation_key(&key_event(
        egui::Key::ArrowDown,
        egui::Modifiers::CTRL
    )));
    assert!(!is_filter_navigation_key(&key_event(
        egui::Key::Enter,
        egui::Modifiers::ALT
    )));
    assert!(!is_filter_navigation_key(&egui::Event::Key {
        key: egui::Key::PageDown,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }));
}

#[test]
fn directory_change_invalidates_filter_but_same_directory_keeps_it() {
    let dir = PathBuf::from("C:\\work");
    let other = PathBuf::from("C:\\work\\docs");
    assert!(filter_dir_changed(None, &dir));
    assert!(!filter_dir_changed(Some(&dir), &dir));
    assert!(filter_dir_changed(Some(&dir), &other));
    assert!(!filter_dir_changed(Some(&other), &other));
}

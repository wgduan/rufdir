use super::*;
use crate::app::edge_nav::edge_selection;

fn set(items: &[usize]) -> BTreeSet<usize> {
    items.iter().copied().collect()
}

#[test]
fn tab_wraps_from_last_pane_to_first() {
    assert_eq!(next_pane_index(0, 3), 1);
    assert_eq!(next_pane_index(1, 3), 2);
    assert_eq!(next_pane_index(2, 3), 0);
    assert_eq!(next_pane_index(0, 1), 0);
}

#[test]
fn held_arrow_repeats_after_delay() {
    let now = Instant::now();
    let (delta, state) = arrow_repeat_step(None, true, false, true, false, now);
    let state = state.expect("pressing Up starts a repeat schedule");
    assert_eq!(delta, Some(-1));
    assert_eq!(state.next_at, now + ARROW_REPEAT_DELAY);

    let (delta, same) = arrow_repeat_step(Some(state), true, false, false, false, now);
    assert_eq!(delta, None);
    assert_eq!(same, Some(state));

    let due = now + ARROW_REPEAT_DELAY;
    let (delta, next) = arrow_repeat_step(Some(state), true, false, false, false, due);
    assert_eq!(delta, Some(-1));
    assert_eq!(next.unwrap().next_at, due + ARROW_REPEAT_INTERVAL);

    let (delta, cleared) = arrow_repeat_step(
        Some(state),
        false,
        false,
        false,
        false,
        due + ARROW_REPEAT_INTERVAL,
    );
    assert_eq!(delta, None);
    assert_eq!(cleared, None);
}

#[test]
fn preview_pauses_while_arrows_are_held() {
    assert_eq!(
        arrow_preview_state(true, false, false, false, false, false),
        (true, false)
    );
    assert_eq!(
        arrow_preview_state(true, false, false, false, false, true),
        (true, false)
    );
    assert_eq!(
        arrow_preview_state(false, false, false, false, false, true),
        (false, true)
    );
    assert_eq!(
        arrow_preview_state(false, false, false, false, false, false),
        (false, false)
    );
    // Dialogs and Ctrl/Alt combinations release the pause without a second resume.
    assert_eq!(
        arrow_preview_state(true, false, true, false, false, true),
        (false, true)
    );
    assert_eq!(
        arrow_preview_state(true, false, false, true, false, true),
        (false, true)
    );
}

#[test]
fn page_step_moves_by_visible_rows() {
    assert_eq!(page_step(12, 1), 12);
    assert_eq!(page_step(12, -1), -12);
    assert_eq!(page_step(0, 1), 1);
}

#[test]
fn enter_targets_first_selected_visible_row() {
    let visible = [1, 3, 5, 8];
    assert_eq!(first_selected_visible(&visible, &set(&[3, 8])), Some(3));
    // A selected row hidden by the filter must not be opened.
    assert_eq!(first_selected_visible(&visible, &set(&[2])), None);
    assert_eq!(first_selected_visible(&visible, &BTreeSet::new()), None);
}

#[test]
fn arrow_keys_move_one_visible_row() {
    let visible = [1, 3, 5, 8];
    let empty = BTreeSet::new();
    assert_eq!(
        keyboard_selection(&visible, &empty, None, 1, false),
        (set(&[1]), Some(1), 1)
    );
    assert_eq!(
        keyboard_selection(&visible, &empty, None, -1, false),
        (set(&[8]), Some(8), 8)
    );
    assert_eq!(
        keyboard_selection(&visible, &set(&[3]), Some(3), 1, false),
        (set(&[5]), Some(5), 5)
    );
    assert_eq!(
        keyboard_selection(&visible, &set(&[3]), Some(3), -1, false),
        (set(&[1]), Some(1), 1)
    );
    // Moving past the end stays on the last visible row.
    assert_eq!(
        keyboard_selection(&visible, &set(&[8]), Some(8), 1, false),
        (set(&[8]), Some(8), 8)
    );
}

#[test]
fn shift_arrows_extend_and_shrink_from_anchor() {
    let visible = [0, 1, 2, 3, 4];
    let (selection, anchor, focus) = keyboard_selection(&visible, &set(&[2]), Some(2), 1, true);
    assert_eq!(selection, set(&[2, 3]));
    assert_eq!(anchor, Some(2));
    assert_eq!(focus, 3);

    // Focus is the farthest selected row, so Shift+Up shrinks rather than jumping past the anchor.
    let (selection, anchor, focus) =
        keyboard_selection(&visible, &set(&[2, 3, 4]), Some(2), -1, true);
    assert_eq!(selection, set(&[2, 3]));
    assert_eq!(anchor, Some(2));
    assert_eq!(focus, 3);

    let (selection, _, focus) = keyboard_selection(&visible, &set(&[2, 3]), Some(2), -1, true);
    assert_eq!(selection, set(&[2]));
    assert_eq!(focus, 2);

    // A range made by Shift+Click keeps its original anchor: the far end is the focus,
    // so pressing the same direction extends the range one more row.
    let (selection, anchor, focus) =
        keyboard_selection(&visible, &set(&[1, 2, 3]), Some(3), -1, true);
    assert_eq!(selection, set(&[0, 1, 2, 3]));
    assert_eq!(anchor, Some(3));
    assert_eq!(focus, 0);
}

#[test]
fn home_end_jump_to_first_and_last_visible_row() {
    let visible = [1, 3, 5, 8];
    let empty = BTreeSet::new();
    // Home selects the first row, End the last, regardless of the current selection.
    assert_eq!(
        edge_selection(&visible, &set(&[5]), Some(5), true, false),
        (set(&[1]), Some(1), 1)
    );
    assert_eq!(
        edge_selection(&visible, &set(&[3]), Some(3), false, false),
        (set(&[8]), Some(8), 8)
    );
    assert_eq!(
        edge_selection(&visible, &empty, None, true, false),
        (set(&[1]), Some(1), 1)
    );
    assert_eq!(
        edge_selection(&visible, &empty, None, false, false),
        (set(&[8]), Some(8), 8)
    );
    // An empty list leaves the selection untouched.
    let none: [usize; 0] = [];
    assert_eq!(
        edge_selection(&none, &set(&[2]), None, true, false),
        (set(&[2]), None, 0)
    );
}

#[test]
fn shift_home_end_extend_range_from_anchor() {
    let visible = [0, 1, 2, 3, 4];
    // Shift+End from anchor 2 selects through the last row, keeping the anchor.
    let (selection, anchor, focus) = edge_selection(&visible, &set(&[2]), Some(2), false, true);
    assert_eq!(selection, set(&[2, 3, 4]));
    assert_eq!(anchor, Some(2));
    assert_eq!(focus, 4);

    // Shift+Home from the same anchor selects back to the first row.
    let (selection, anchor, focus) =
        edge_selection(&visible, &set(&[2, 3, 4]), Some(2), true, true);
    assert_eq!(selection, set(&[0, 1, 2]));
    assert_eq!(anchor, Some(2));
    assert_eq!(focus, 0);

    // Without an anchor, the last selected row becomes the new base of the range.
    let (selection, anchor, focus) = edge_selection(&visible, &set(&[1, 2]), None, false, true);
    assert_eq!(selection, set(&[2, 3, 4]));
    assert_eq!(anchor, Some(2));
    assert_eq!(focus, 4);
}

#[test]
fn file_navigation_keys_are_filtered_before_egui_focus() {
    let event = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    assert!(is_file_navigation_key(&event(
        egui::Key::ArrowUp,
        egui::Modifiers::NONE
    )));
    assert!(is_file_navigation_key(&event(
        egui::Key::ArrowDown,
        egui::Modifiers::SHIFT
    )));
    assert!(is_file_navigation_key(&event(
        egui::Key::PageUp,
        egui::Modifiers::NONE
    )));
    assert!(is_file_navigation_key(&event(
        egui::Key::PageDown,
        egui::Modifiers::SHIFT
    )));
    assert!(is_file_navigation_key(&event(
        egui::Key::Home,
        egui::Modifiers::NONE
    )));
    assert!(is_file_navigation_key(&event(
        egui::Key::End,
        egui::Modifiers::SHIFT
    )));
    assert!(is_file_navigation_key(&event(
        egui::Key::Tab,
        egui::Modifiers::NONE
    )));
    // Shift+Tab and Ctrl/Alt combinations still belong to egui / other shortcuts.
    assert!(!is_file_navigation_key(&event(
        egui::Key::Tab,
        egui::Modifiers::SHIFT
    )));
    assert!(!is_file_navigation_key(&event(
        egui::Key::ArrowUp,
        egui::Modifiers::CTRL
    )));
    assert!(!is_file_navigation_key(&egui::Event::Key {
        key: egui::Key::ArrowDown,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }));
}

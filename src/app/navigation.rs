//! Keyboard navigation of the file list: Up/Down move the focus, PageUp/PageDown move it by a
//! visible page, and Shift+arrow variants resize the range from the Shift+Click anchor.

use crate::prelude::*;
use crate::*;

/// Delay before a held arrow key starts repeating, matching Windows list controls.
pub(crate) const ARROW_REPEAT_DELAY: Duration = Duration::from_millis(300);
/// Interval between repeated selection moves once an arrow key is held down.
pub(crate) const ARROW_REPEAT_INTERVAL: Duration = Duration::from_millis(80);
/// Fallback page size before the first list has been drawn.
pub(crate) const DEFAULT_PAGE_ROWS: usize = 10;

/// State of the currently held Up/Down key. `delta` is -1 for Up and 1 for Down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ArrowRepeat {
    pub(crate) delta: isize,
    pub(crate) next_at: Instant,
}

/// Decide whether this frame should move the selection and what the next repeat state is.
/// A fresh key press moves immediately and schedules the first repeat after `ARROW_REPEAT_DELAY`;
/// later repeats follow `ARROW_REPEAT_INTERVAL`. Releasing the key clears the state.
pub(crate) fn arrow_repeat_step(
    state: Option<ArrowRepeat>,
    up_down: bool,
    down_down: bool,
    up_pressed: bool,
    down_pressed: bool,
    now: Instant,
) -> (Option<isize>, Option<ArrowRepeat>) {
    if up_pressed {
        return (
            Some(-1),
            Some(ArrowRepeat {
                delta: -1,
                next_at: now + ARROW_REPEAT_DELAY,
            }),
        );
    }
    if down_pressed {
        return (
            Some(1),
            Some(ArrowRepeat {
                delta: 1,
                next_at: now + ARROW_REPEAT_DELAY,
            }),
        );
    }
    let Some(state) = state else {
        return (None, None);
    };
    let held = if state.delta < 0 { up_down } else { down_down };
    if !held {
        return (None, None);
    }
    if now < state.next_at {
        return (None, Some(state));
    }
    (
        Some(state.delta),
        Some(ArrowRepeat {
            delta: state.delta,
            next_at: now + ARROW_REPEAT_INTERVAL,
        }),
    )
}

/// Next pane in left-to-right (or top-to-bottom) order, wrapping back to the first one.
pub(crate) fn next_pane_index(active: usize, len: usize) -> usize {
    if len <= 1 {
        0
    } else {
        (active + 1) % len
    }
}

/// Number of visible rows one PageUp/PageDown jumps, with a sane minimum for an undrawn list.
pub(crate) fn page_step(visible_rows: usize, direction: isize) -> isize {
    direction * visible_rows.max(1) as isize
}

/// Key events owned by file-list navigation. They must be removed before egui's focus pass,
/// otherwise the sidebar buttons and scroll areas also react to Up/Down/PageUp/PageDown/Tab.
pub(crate) fn is_file_navigation_key(event: &egui::Event) -> bool {
    match event {
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } if !modifiers.ctrl && !modifiers.alt => match key {
            egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::PageUp | egui::Key::PageDown => {
                true
            }
            egui::Key::Tab => !modifiers.shift,
            _ => false,
        },
        _ => false,
    }
}

/// Keep Tab from moving egui's widget focus when it is used for pane cycling.
pub(crate) fn consume_tab_focus(ctx: &egui::Context) {
    ctx.input_mut(|input| {
        input
            .events
            .retain(|event| !matches!(event, egui::Event::Key { key: egui::Key::Tab, .. }))
    });
    ctx.memory_mut(|mem| {
        if let Some(focused_id) = mem.focused() {
            mem.surrender_focus(focused_id);
        }
    });
}

/// Compute the next selection for one Up/Down key press.
///
/// `visible` holds the entry indices that are actually drawn (filtering hides the rest), in
/// display order. Returns the new selection, the new anchor, and the focused index (used to
/// scroll that row into view).
pub(crate) fn keyboard_selection(
    visible: &[usize],
    selected: &BTreeSet<usize>,
    anchor: Option<usize>,
    delta: isize,
    shift: bool,
) -> (BTreeSet<usize>, Option<usize>, usize) {
    if visible.is_empty() {
        return (selected.clone(), anchor, 0);
    }
    let position = |index: usize| visible.iter().position(|&item| item == index);
    let anchor_pos = anchor.and_then(position);
    // With a multi-item selection the keyboard focus is the selected row farthest from the
    // anchor, so a repeated Shift+Arrow in the opposite direction shrinks instead of growing.
    let focus_pos = selected
        .iter()
        .filter_map(|&index| position(index))
        .max_by_key(|&pos| match anchor_pos {
            Some(a) if pos >= a => pos - a,
            Some(a) => a - pos,
            None => pos,
        });

    if !shift {
        let target_pos = match focus_pos {
            Some(pos) => (pos as isize + delta).clamp(0, visible.len() as isize - 1) as usize,
            // Explorer convention: Down on an empty list selects the first item, Up the last one.
            None if delta > 0 => 0,
            None => visible.len() - 1,
        };
        let target = visible[target_pos];
        let mut next = BTreeSet::new();
        next.insert(target);
        return (next, Some(target), target);
    }

    let (base_pos, next_anchor) = match (anchor_pos, focus_pos) {
        // Keep the anchor of a range built by Shift+Click or earlier Shift+Arrow presses.
        (Some(a), Some(_)) => (a, anchor),
        (None, Some(f)) => (f, Some(visible[f])),
        (_, None) => (0, Some(visible[0])),
    };
    let focus = focus_pos.unwrap_or(base_pos);
    let target_pos = (focus as isize + delta).clamp(0, visible.len() as isize - 1) as usize;
    let (start, end) = if base_pos <= target_pos {
        (base_pos, target_pos)
    } else {
        (target_pos, base_pos)
    };
    let next: BTreeSet<usize> = visible[start..=end].iter().copied().collect();
    (next, next_anchor, visible[target_pos])
}

/// First selected row in display order, ignoring rows hidden by the quick filter.
pub(crate) fn first_selected_visible(
    visible: &[usize],
    selected: &BTreeSet<usize>,
) -> Option<usize> {
    visible
        .iter()
        .copied()
        .find(|index| selected.contains(index))
}

impl FileExplorerApp {
    /// Entry indices actually drawn in a pane, in display order. Filtering applies only to the
    /// active pane, matching the rule already used by Ctrl+A and copy/cut/delete.
    fn visible_entry_indices(&self, pane: usize) -> Vec<usize> {
        let filtering = self.filter_open && pane == self.active_pane;
        let query = if filtering {
            self.filter_query.to_lowercase()
        } else {
            String::new()
        };
        self.panes[pane]
            .active_tab()
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                !filtering || crate::filter_matches(&crate::filter_search_key(&entry.name), &query)
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Enter on the selected row has the same effect as double-clicking it: folders are entered,
    /// files are opened with the default Windows application.
    pub(crate) fn open_selected_item(&mut self) {
        let pane = self.active_pane;
        if self.panes[pane].active_tab().source == TabSource::Preview {
            return;
        }
        let visible = self.visible_entry_indices(pane);
        let target = {
            let tab = self.panes[pane].active_tab();
            first_selected_visible(&visible, &tab.selected)
                .and_then(|index| tab.entries.get(index))
                .map(|entry| (entry.path.clone(), entry.is_dir))
        };
        let Some((path, is_dir)) = target else {
            return;
        };
        if is_dir {
            if let Err(error) = self.panes[pane].active_mut().navigate(path) {
                self.set_alert(error.to_string());
            }
        } else {
            match windows_shell::open_with_default(&path) {
                Ok(()) => self.set_info(crate::tf!(
                    "Opened: {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )),
                Err(error) => self.set_alert(crate::tf!("Could not open file: {}", error)),
            }
        }
    }

    /// Move the selection in the active pane by one visible row. Filtered-out rows are skipped,
    /// matching the rule already used by Ctrl+A and copy/cut/delete.
    pub(crate) fn move_selection(&mut self, delta: isize, shift: bool) {
        let pane = self.active_pane;
        if self.panes[pane].active_tab().source == TabSource::Preview {
            return;
        }
        let visible = self.visible_entry_indices(pane);
        if visible.is_empty() {
            return;
        }
        let target = {
            let tab = self.panes[pane].active_mut();
            let (next_selected, next_anchor, focus) =
                keyboard_selection(&visible, &tab.selected, tab.selection_anchor, delta, shift);
            tab.selected = next_selected;
            tab.selection_anchor = next_anchor;
            focus
        };
        // The file list draws after shortcut handling; ask it to scroll this row into view.
        self.scroll_to_selected = Some((pane, target));
        // QuickLook follows the keyboard focus while the originating pane keeps the focus.
        self.sync_preview_with_selection(pane, target);
    }

    /// PageUp/PageDown jump by the number of rows currently visible in the active list.
    pub(crate) fn move_selection_page(&mut self, direction: isize, shift: bool) {
        let step = page_step(self.page_rows, direction);
        self.move_selection(step, shift);
    }

    /// Shared guard for keys that both file navigation and text widgets could claim.
    pub(crate) fn navigation_blocked(&self, filter_edit_focused: bool) -> bool {
        self.path_edit_focused
            || self.pending_permanent_delete.is_some()
            || self.pending_transfer.is_some()
            || self.pending_rename.is_some()
            || self.config_open
            || self.about_open
            || filter_edit_focused
    }

    /// Backspace: go to the parent directory of the active file list, just like the address bar's up button.
    pub(crate) fn go_up_active(&mut self) {
        let pane = self.active_pane;
        if self.panes[pane].active_tab().source == TabSource::Preview {
            return;
        }
        let mut error = None;
        {
            let tab = self.panes[pane].active_mut();
            if let Err(failure) = tab.go_up() {
                error = Some(failure.to_string());
            }
        }
        match error {
            Some(message) => self.set_alert(message),
            None => {
                self.filter_open = false;
                self.filter_query.clear();
                self.set_info(String::new());
            }
        }
    }

    /// Tab: focus the next pane, wrapping from the last one back to the first.
    /// If that pane is showing a preview, restore its file list first so Tab always lands on a usable list.
    pub(crate) fn focus_next_pane(&mut self) {
        let count = self.panes.len();
        if count <= 1 {
            return;
        }
        let target = next_pane_index(self.active_pane, count);
        if self.panes[target].active_tab().source == TabSource::Preview {
            let index = self.panes[target].active;
            self.panes[target].close_tab(index);
            self.preview_pane = None;
            self.preview_return_pane = None;
        }
        self.active_pane = target;
        self.set_info(String::new());
    }
}

#[cfg(test)]
mod tests {
    use super::{
        arrow_repeat_step, first_selected_visible, is_file_navigation_key, keyboard_selection,
        next_pane_index, page_step, ARROW_REPEAT_DELAY, ARROW_REPEAT_INTERVAL,
    };
    use crate::prelude::*;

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

        let (delta, cleared) =
            arrow_repeat_step(Some(state), false, false, false, false, due + ARROW_REPEAT_INTERVAL);
        assert_eq!(delta, None);
        assert_eq!(cleared, None);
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
}

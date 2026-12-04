//! Keyboard navigation of the file list: Up/Down move the focus, Shift+Up/Down resize the
//! range selection from the same anchor used by Shift+Click.

use crate::prelude::*;
use crate::*;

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
}

#[cfg(test)]
mod tests {
    use super::{first_selected_visible, keyboard_selection};
    use crate::prelude::*;

    fn set(items: &[usize]) -> BTreeSet<usize> {
        items.iter().copied().collect()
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
}

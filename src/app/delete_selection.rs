//! Selection recovery after deleting files: the next visible row takes over, or the previous
//! row when the deleted row was the last one. Paths are used instead of indices so the choice
//! survives the directory reload that follows the deletion.

use crate::prelude::*;
use crate::*;

/// Keyboard focus of a multi-selection, using the same rule as Shift+Arrow: the selected row
/// farthest from the anchor. This is the row whose neighbour should be selected after deletion.
fn focus_position(
    visible: &[usize],
    selected: &BTreeSet<usize>,
    anchor: Option<usize>,
) -> Option<usize> {
    let position = |index: usize| visible.iter().position(|&item| item == index);
    let anchor_pos = anchor.and_then(position);
    selected
        .iter()
        .filter_map(|&index| position(index))
        .max_by_key(|&pos| match anchor_pos {
            Some(a) if pos >= a => pos - a,
            Some(a) => a - pos,
            None => pos,
        })
}

/// Choose the first surviving visible entry at or after the focused row. If there is none, walk
/// backwards so deleting the last row makes the previous row current.
pub(crate) fn delete_target_path(
    entries: &[FileEntry],
    visible: &[usize],
    selected: &BTreeSet<usize>,
    anchor: Option<usize>,
    deleted: &[PathBuf],
) -> Option<PathBuf> {
    let start = focus_position(visible, selected, anchor)
        .and_then(|index| visible.iter().position(|&item| item == index))
        .unwrap_or(0);
    visible
        .iter()
        .skip(start)
        .chain(visible.iter().take(start).rev())
        .filter_map(|&index| entries.get(index))
        .find(|entry| !deleted.iter().any(|path| path == &entry.path))
        .map(|entry| entry.path.clone())
}

/// Apply a recovered path after the directory has been reloaded. Returns its new row index.
pub(crate) fn reselect_after_reload(tab: &mut Tab, target: Option<PathBuf>) -> Option<usize> {
    tab.selected.clear();
    tab.selection_anchor = None;
    let target = target?;
    let index = tab.entries.iter().position(|entry| entry.path == target)?;
    tab.selected.insert(index);
    tab.selection_anchor = Some(index);
    Some(index)
}

impl FileExplorerApp {
    /// Handle Delete / Shift+Delete for the active pane. `selected_paths` and `selected_summary`
    /// are captured by the shortcut handler, which already applies quick-filter visibility.
    pub(crate) fn handle_delete_key(
        &mut self,
        shift_held: bool,
        selected_paths: &[PathBuf],
        selected_summary: &str,
    ) {
        let pane = self.active_pane;
        if self.panes[pane].active_tab().source == TabSource::Drives {
            self.set_alert(crate::tr("Drives cannot be deleted").to_string());
            return;
        }
        if selected_paths.is_empty() {
            self.set_alert(crate::tr("Select files or folders to delete first").to_string());
            return;
        }
        let target = {
            let tab = self.panes[pane].active_tab();
            let visible = self.visible_entry_indices(pane);
            delete_target_path(
                &tab.entries,
                &visible,
                &tab.selected,
                tab.selection_anchor,
                selected_paths,
            )
        };
        if shift_held {
            let describe = if selected_paths.len() == 1 {
                crate::tf!("\"{}\"", crate::path_display_name(&selected_paths[0]))
            } else {
                crate::tf!("these {} items", selected_paths.len())
            };
            self.set_alert(crate::tf!("Confirm permanent deletion: {}", describe));
            self.pending_permanent_delete = Some(PendingDelete {
                paths: selected_paths.to_vec(),
                describe,
                pane,
                target,
            });
            return;
        }
        let result = windows_fileops::delete(selected_paths, true);
        let succeeded = result.is_ok();
        match result {
            Ok(()) => self.set_info(crate::tf!("Moved to Recycle Bin: {}", selected_summary)),
            Err(error) => self.set_alert(crate::tf!("Delete failed: {}", error)),
        }
        if succeeded {
            self.finish_delete(pane, selected_paths, target);
        }
    }

    /// Refresh the deleted directory and select the row captured before deletion.
    pub(crate) fn finish_delete(
        &mut self,
        pane: usize,
        deleted: &[PathBuf],
        target: Option<PathBuf>,
    ) {
        let index = {
            let tab = self.panes[pane].active_mut();
            let _ = tab.reload();
            let index = reselect_after_reload(tab, target);
            tab.capture_selection();
            index
        };
        crate::debug_log!(
            "delete selection: pane {} removed {} item(s), next row {:?}",
            pane,
            deleted.len(),
            index
        );
        if let Some(index) = index {
            self.scroll_to_selected = Some((pane, index));
            self.sync_preview_with_selection(pane, index);
        }
    }
}

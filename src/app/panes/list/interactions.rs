use crate::prelude::*;
use crate::*;
use super::super::FileListOutcome;

impl FileExplorerApp {
    pub(crate) fn apply_file_interactions(
        &mut self,
        pane_index: usize,
        ui: &mut egui::Ui,
        outcome: FileListOutcome,
    ) {
        let FileListOutcome {
            open_path,
            open_file,
            context_target,
            primary_index,
            secondary_index,
            clear_selection,
            activate,
            drag_start,
            drag_released,
            drop_zone,
            drop_targets,
            ctrl_click,
            shift_click,
        } = outcome;
        if activate {
            self.active_pane = pane_index;
        }
        // Refresh this pane's drop targets (so drags from other panes can hit them).
        if self.pane_drop_zones.len() <= pane_index {
            self.pane_drop_zones.resize_with(pane_index + 1, PaneDropZones::default);
        }
        self.pane_drop_zones[pane_index] = PaneDropZones {
            base: drop_zone,
            inner: drop_targets,
        };
        // Discard stale drop targets left by deleted panes, otherwise a vanished region could be hit by mistake.
        self.pane_drop_zones.truncate(self.panes.len());
        if let Some((paths, label)) = drag_start {
            self.drag_payload = Some(DragPayload {
                paths,
                label,
                pane: pane_index,
            });
        }
        if drag_released {
            // Release: take the drag payload and find a drop target (folder row / breadcrumb first, then whole pane).
            if let Some(payload) = self.drag_payload.take() {
                let release = ui.input(|input| input.pointer.interact_pos());
                let target = release.and_then(|pos| {
                    resolve_drop_target(
                        &self.pane_drop_zones,
                        pos,
                        payload.pane,
                        &payload,
                    )
                });
                match target {
                    Some(target) => {
                        let dest_dir = target.path;
                        let describe = if payload.paths.len() == 1 {
                            crate::tf!("\"{}\"", path_display_name(&payload.paths[0]))
                        } else {
                            crate::tf!("these {} items", payload.paths.len())
                        };
                        self.set_info(crate::tf!("Dropping into {}: choose copy or move", dest_dir.display()));
                        self.pending_transfer = Some(PendingTransfer {
                            sources: payload.paths,
                            dest_dir,
                            describe,
                            kind: TransferKind::Drop,
                        });
                    }
                    // Dropping on this pane's empty area or an invalid region: treat as cancel, no prompt.
                    None => {
                        self.set_info(crate::tr("Drag canceled").to_string());
                    }
                }
            }
        }
        if clear_selection {
            let tab = self.panes[pane_index].active_mut();
            tab.selected.clear();
            tab.selection_anchor = None;
        }
        if let Some(index) = primary_index {
            let tab = self.panes[pane_index].active_mut();
            if shift_click {
                // Shift+Click: range selection from the anchor to the current item.
                let anchor = tab.selection_anchor.unwrap_or(index);
                let (start, end) = if anchor <= index {
                    (anchor, index)
                } else {
                    (index, anchor)
                };
                tab.selected.clear();
                tab.selected.extend(start..=end);
            } else if ctrl_click {
                // Ctrl+Click: toggle the selected state of that item.
                if !tab.selected.remove(&index) {
                    tab.selected.insert(index);
                }
                tab.selection_anchor = Some(index);
            } else {
                // Ordinary click: select only this item.
                tab.selected.clear();
                tab.selected.insert(index);
                tab.selection_anchor = Some(index);
            }
        }
        if let Some(index) = secondary_index {
            // Right-clicking an unselected item first makes it the only selected one;
            // right-clicking an already selected item keeps the whole multi-selection.
            let tab = self.panes[pane_index].active_mut();
            if !tab.selected.contains(&index) {
                tab.selected.clear();
                tab.selected.insert(index);
                tab.selection_anchor = Some(index);
            }
        }
        // Up/Down already follows the selected row into an open preview. Do the same for mouse
        // selection. Skip double-click navigation: the indices belong to the old directory then.
        let preview_click = if open_path.is_none() && open_file.is_none() {
            let clicked = primary_index.or(secondary_index);
            let tab = self.panes[pane_index].active_tab();
            click_preview_focus(&tab.selected, tab.selection_anchor, clicked)
        } else {
            None
        };
        if let Some(path) = open_path {
            let result = self.panes[pane_index].active_mut().navigate(path);
            if let Err(error) = result {
                self.set_alert(error.to_string());
            }
        }
        if let Some(path) = open_file {
            match windows_shell::open_with_default(&path) {
                Ok(()) => {
                    self.set_info(crate::tf!("Opened: {}", path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()));
                }
                Err(error) => {
                    self.set_alert(crate::tf!("Could not open file: {}", error));
                }
            }
        }
        if let Some(index) = preview_click {
            self.sync_preview_with_selection(pane_index, index);
        }
        if let Some((path, pos, is_item)) = context_target {
            // Right-click on an item acts on the whole selection (same as Explorer).
            // Right-click on blank space uses the current folder's background menu instead.
            let targets: Vec<PathBuf> = if is_item {
                let tab = self.panes[pane_index].active_tab();
                let selected: Vec<PathBuf> = tab
                    .selected
                    .iter()
                    .filter_map(|&index| tab.entries.get(index))
                    .map(|entry| entry.path.clone())
                    .collect();
                if selected.iter().any(|item| item == &path) {
                    selected
                } else {
                    vec![path.clone()]
                }
            } else {
                Vec::new()
            };
            let menu_result = if is_item {
                windows_menu::show_multi(ui.ctx(), &targets, pos)
            } else {
                // Fall back to the folder item's menu if Shell cannot build a background menu.
                windows_menu::show_folder_background(ui.ctx(), &path, pos).or_else(|_| {
                    windows_menu::show_multi_with_new(ui.ctx(), &[path.clone()], pos)
                })
            };
            match menu_result {
                Ok(windows_menu::MenuResult::Executed) => {
                    self.set_info(if targets.len() > 1 {
                        crate::tf!("Menu command executed: {} items", targets.len())
                    } else {
                        crate::tf!("Menu command executed: {}", path.file_name().unwrap_or_default().to_string_lossy())
                    });
                    if let Err(error) = self.panes[pane_index].active_mut().reload() {
                        self.set_alert(error.to_string());
                    }
                }
                Ok(windows_menu::MenuResult::Rename(path)) => {
                    self.pending_rename = Some(PendingRename {
                        name: path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        path,
                        error: None,
                        pane: pane_index,
                        focus_pending: true,
                        cancel_requested: false,
                    });
                    // A rename dialog must not compete with the quick filter or other popups.
                    self.filter_open = false;
                    self.filter_query.clear();
                }
                Ok(windows_menu::MenuResult::Dismissed) => {}
                Err(error) => {
                    self.set_alert(crate::tf!("Context menu failed: {}", error));
                }
            }
        }
    }
}

/// Focus row to preview after a mouse selection change: prefer the clicked row, then the
/// surviving anchor, then the first remaining selected row.
fn click_preview_focus(
    selected: &BTreeSet<usize>,
    anchor: Option<usize>,
    clicked: Option<usize>,
) -> Option<usize> {
    clicked
        .filter(|index| selected.contains(index))
        .or_else(|| anchor.filter(|index| selected.contains(index)))
        .or_else(|| selected.iter().copied().next())
}

#[cfg(test)]
mod tests {
    use super::click_preview_focus;
    use std::collections::BTreeSet;

    #[test]
    fn mouse_preview_focus_prefers_clicked_selected_row() {
        let selected: BTreeSet<usize> = [1, 4, 7].into_iter().collect();
        assert_eq!(click_preview_focus(&selected, Some(4), Some(7)), Some(7));
        assert_eq!(click_preview_focus(&selected, Some(4), None), Some(4));
    }

    #[test]
    fn mouse_preview_focus_skips_deselected_click() {
        let selected: BTreeSet<usize> = [1].into_iter().collect();
        assert_eq!(click_preview_focus(&selected, Some(7), Some(7)), Some(1));
    }
}

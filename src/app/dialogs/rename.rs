use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// Finish an in-place rename. The editor itself is drawn over the selected row in
    /// `draw_file_rows`; this only handles Enter/Esc/the row's close button and validation.
    /// Validation keeps the editor open on error so the name can be corrected in place.
    pub(crate) fn draw_rename(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_rename.clone() else {
            return;
        };
        let (enter, escape) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Escape),
            )
        });
        // Clicking another file (or any widget outside the editor) must cancel the rename.
        // The id matches the inline field drawn in `draw_file_rows`.
        let field_id = egui::Id::new("rename_field");
        let focus_lost = ctx
            .memory(|memory| memory.had_focus_last_frame(field_id) && !memory.has_focus(field_id));
        if escape || pending.cancel_requested || crate::app::cancel_on_focus_loss(focus_lost, enter)
        {
            self.pending_rename = None;
            return;
        }
        if !enter {
            return;
        }

        let name = pending.name.clone();
        let trimmed = name.trim();
        let error = if trimmed.is_empty() {
            Some(crate::tr("Enter a name").to_string())
        } else if matches!(trimmed, "." | "..")
            || trimmed.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        {
            Some(crate::tr("Name contains invalid characters").to_string())
        } else if trimmed
            == pending
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .as_ref()
        {
            // Typed back the original name: nothing to do.
            None
        } else {
            let destination = pending
                .path
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .join(trimmed);
            if destination.exists() {
                Some(crate::tr("An item with that name already exists").to_string())
            } else {
                match fs::rename(&pending.path, &destination) {
                    Ok(()) => {
                        self.after_rename(&pending.path, &destination, pending.pane, trimmed);
                        None
                    }
                    Err(error) => Some(crate::tf!("Rename failed: {}", error)),
                }
            }
        };
        match error {
            Some(error) => {
                self.set_alert(error.clone());
                if let Some(state) = self.pending_rename.as_mut() {
                    state.name = name;
                    state.error = Some(error);
                    state.focus_pending = true;
                }
            }
            None => {
                self.pending_rename = None;
                self.set_info(crate::tf!("Renamed to {}", name));
            }
        }
    }

    /// Keep tabs, favorites and cut marks pointing at the renamed path, then refresh affected views.
    fn after_rename(&mut self, old: &Path, new: &Path, pane: usize, name: &str) {
        let replace = |path: &Path| -> PathBuf {
            if path == old {
                new.to_path_buf()
            } else if let Ok(relative) = path.strip_prefix(old) {
                new.join(relative)
            } else {
                path.to_path_buf()
            }
        };
        let old_parent = old.parent().unwrap_or_else(|| Path::new(""));
        for file_pane in &mut self.panes {
            for tab in &mut file_pane.tabs {
                if tab.source != TabSource::Directory {
                    continue;
                }
                // Refresh the folder that listed the renamed item (its parent), every tab that
                // had the renamed folder itself open, and every tab inside that folder.
                let shows_item = tab.path == old || tab.path.starts_with(old);
                let shows_parent = tab.path == old_parent;
                if !shows_item && !shows_parent {
                    continue;
                }
                if shows_item {
                    tab.path = replace(&tab.path);
                    tab.path_input = tab.path.to_string_lossy().into_owned();
                    tab.title = title_of(&tab.path);
                    for entry in &mut tab.history {
                        entry.replace_paths(old, new);
                    }
                }
                let _ = tab.reload();
            }
        }
        for (_, path) in &mut self.favorites {
            *path = replace(path);
        }
        let renamed_cuts: Vec<PathBuf> = self
            .cut_paths
            .iter()
            .map(|path| replace(path))
            .collect();
        self.cut_paths = renamed_cuts.into_iter().collect();
        // Restore the selection on the renamed item instead of leaving the list unselected.
        let tab = self.panes[pane].active_mut();
        let selected = tab
            .entries
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.name == name)
            .map(|(index, _)| index);
        tab.selected.clear();
        tab.selection_anchor = selected;
        if let Some(index) = selected {
            tab.selected.insert(index);
        }
        tab.capture_selection();
        self.persist_config();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn focus_loss_cancels_rename() {
        assert!(crate::app::cancel_on_focus_loss(true, false));
    }

    #[test]
    fn enter_is_not_treated_as_focus_loss() {
        // A single-line TextEdit surrenders focus on Enter while committing the name.
        assert!(!crate::app::cancel_on_focus_loss(true, true));
        assert!(!crate::app::cancel_on_focus_loss(false, false));
    }
}

//! Keep visible directory listings in sync with changes made outside Rufdir.

use crate::prelude::*;
use crate::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

const DEFER_RETRY: Duration = Duration::from_millis(200);

/// Only real directory tabs have a filesystem listing to watch. Drives, network shares and previews
/// are virtual views and are refreshed by their own paths.
pub(crate) fn watchable(source: TabSource) -> bool {
    source == TabSource::Directory
}

/// A notification applies only to a tab showing exactly that directory.
pub(crate) fn path_matches(tab_path: &Path, changed: &HashSet<PathBuf>) -> bool {
    changed.contains(tab_path)
}

impl FileExplorerApp {
    /// Start or stop watchers so each pane's active directory is observed exactly once.
    pub(crate) fn sync_directory_watches(&mut self, ctx: &egui::Context) {
        let mut wanted = HashSet::new();
        for pane in &self.panes {
            let tab = pane.active_tab();
            if watchable(tab.source) {
                wanted.insert(tab.path.clone());
            }
        }
        self.directory_watches
            .retain(|path, _| wanted.contains(path));
        for path in wanted {
            if self.directory_watches.contains_key(&path) {
                continue;
            }
            let watch = windows_watch::watch_directory(
                path.clone(),
                self.dir_change_tx.clone(),
                ctx.clone(),
            );
            if let Some(watch) = watch {
                crate::debug_log!("watching directory: {}", path.display());
                self.directory_watches.insert(path, watch);
            }
        }
    }

    /// Pick up external directory changes on the UI thread. Editing states defer the refresh so a
    /// rename or address-bar edit is not disturbed mid-typing.
    pub(crate) fn poll_directory_changes(&mut self, ctx: &egui::Context) {
        while let Ok(path) = self.dir_change_rx.try_recv() {
            self.pending_dir_changes.insert(path);
        }
        if self.pending_dir_changes.is_empty() {
            return;
        }
        if self.path_edit_focused || self.pending_rename.is_some() || self.favorite_rename.is_some()
        {
            ctx.request_repaint_after(DEFER_RETRY);
            return;
        }
        let changed = std::mem::take(&mut self.pending_dir_changes);
        let mut focused: Vec<(usize, usize)> = Vec::new();
        for (pane_index, pane) in self.panes.iter_mut().enumerate() {
            let path = pane.active_tab().path.clone();
            if !path_matches(&path, &changed) {
                continue;
            }
            let restored = {
                let tab = pane.active_mut();
                let snapshot = crate::tab_history::snapshot_selection(
                    &tab.entries,
                    &tab.selected,
                    tab.selection_anchor,
                );
                match tab.reload() {
                    Ok(()) => Some(crate::tab_history::restore_selection(
                        &tab.entries,
                        &snapshot,
                    )),
                    Err(error) => {
                        crate::error_log!("auto refresh failed: {}: {}", path.display(), error);
                        None
                    }
                }
            };
            if let Some((selected, anchor, focus)) = restored {
                let tab = pane.active_mut();
                tab.selected = selected;
                tab.selection_anchor = anchor;
                tab.capture_selection();
                if let Some(index) = focus {
                    focused.push((pane_index, index));
                }
            }
        }
        crate::debug_log!("auto refreshed {} director(ies)", changed.len());
        for (pane_index, index) in focused {
            self.sync_preview_with_selection(pane_index, index);
        }
        ctx.request_repaint();
    }
}

//! Directory history entries carry the selection that was active when the folder was left.
//! Paths are stored instead of row indices so sorting, renaming and deletions cannot make a
//! restored selection point at the wrong file.

use crate::prelude::*;
use crate::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SelectionSnapshot {
    pub(crate) selected: Vec<PathBuf>,
    pub(crate) anchor: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TabHistoryEntry {
    pub(crate) path: PathBuf,
    pub(crate) selection: SelectionSnapshot,
}

impl TabHistoryEntry {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            selection: SelectionSnapshot::default(),
        }
    }

    /// Keep stored paths valid after an item was renamed, including children of a renamed folder.
    pub(crate) fn replace_paths(&mut self, old: &Path, new: &Path) {
        let rewrite = |path: &Path| -> PathBuf {
            if path == old {
                new.to_path_buf()
            } else if let Ok(relative) = path.strip_prefix(old) {
                new.join(relative)
            } else {
                path.to_path_buf()
            }
        };
        self.path = rewrite(&self.path);
        self.selection.selected = self
            .selection
            .selected
            .iter()
            .map(|path| rewrite(path))
            .collect();
        self.selection.anchor = self.selection.anchor.as_ref().map(|path| rewrite(path));
    }
}

pub(crate) fn snapshot_selection(
    entries: &[FileEntry],
    selected: &BTreeSet<usize>,
    anchor: Option<usize>,
) -> SelectionSnapshot {
    let selected = selected
        .iter()
        .filter_map(|&index| entries.get(index).map(|entry| entry.path.clone()))
        .collect();
    let anchor = anchor.and_then(|index| entries.get(index).map(|entry| entry.path.clone()));
    SelectionSnapshot { selected, anchor }
}

/// Remap a saved selection onto the current listing. Returns `(selected, anchor, focus)`;
/// entries that no longer exist are silently dropped.
pub(crate) fn restore_selection(
    entries: &[FileEntry],
    snapshot: &SelectionSnapshot,
) -> (BTreeSet<usize>, Option<usize>, Option<usize>) {
    let selected: BTreeSet<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| snapshot.selected.contains(&entry.path))
        .map(|(index, _)| index)
        .collect();
    let mut anchor = snapshot
        .anchor
        .as_ref()
        .and_then(|path| entries.iter().position(|entry| &entry.path == path))
        .filter(|index| selected.contains(index));
    if anchor.is_none() {
        anchor = selected.iter().next().copied();
    }
    let focus = anchor.or_else(|| selected.iter().next().copied());
    (selected, anchor, focus)
}

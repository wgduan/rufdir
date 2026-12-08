//! Tabs: paths and back/forward history, directory loading and sorting, row layout cache.

use crate::prelude::*;
use crate::tab_history::{restore_selection, snapshot_selection, TabHistoryEntry};
use crate::*;

pub(crate) struct RowCache {
    pub(crate) revision: u64,
    pub(crate) pixels_per_point: f32,
    /// Font size is part of the cache key: Galleys must be re-laid out when the size changes.
    pub(crate) font_size: f32,
    pub(crate) rows: Vec<RowView>,
    pub(crate) name_width: f32,
    pub(crate) size_width: f32,
    pub(crate) time_width: f32,
}

/// Source of a tab's content. Normally a directory on disk; if at startup the saved path from config
/// no longer exists, the tab falls back to the virtual "drives list" view rather than showing an empty error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabSource {
    Directory,
    Drives,
    /// QuickLook-style preview of a single file (`path` is that file, not a directory).
    Preview,
}

pub(crate) struct Tab {
    pub(crate) title: String,
    /// Source of the current view; `path` is empty for `Drives`.
    pub(crate) source: TabSource,
    pub(crate) path: PathBuf,
    pub(crate) path_input: String,
    /// Whether the path bar is in input mode (false shows breadcrumbs).
    pub(crate) path_editing: bool,
    /// Request keyboard focus on the next frame after switching to input mode.
    pub(crate) path_edit_focus: bool,
    /// Visited directories with the selection that was active when each was left.
    pub(crate) history: Vec<TabHistoryEntry>,
    pub(crate) history_index: usize,
    pub(crate) entries: Vec<FileEntry>,
    /// Counter of entries changes, used to invalidate the layout cache.
    pub(crate) revision: u64,
    /// Layout result for each row of the file list, rebuilt only when directory content or scaling changes.
    pub(crate) row_cache: Option<RowCache>,
    pub(crate) sort: SortColumn,
    pub(crate) ascending: bool,
    /// Indices of selected entries (multi-select supported).
    pub(crate) selected: BTreeSet<usize>,
    /// Anchor for Shift-range selection (index of the last ordinary click/press).
    pub(crate) selection_anchor: Option<usize>,
}

impl Tab {
    pub(crate) fn new(path: PathBuf) -> Self {
        let mut tab = Self {
            title: title_of(&path),
            source: TabSource::Directory,
            path: path.clone(),
            path_input: path.to_string_lossy().into_owned(),
            path_editing: false,
            path_edit_focus: false,
            history: vec![TabHistoryEntry::new(path)],
            history_index: 0,
            entries: Vec::new(),
            revision: 0,
            row_cache: None,
            sort: SortColumn::Name,
            ascending: true,
            selected: BTreeSet::new(),
            selection_anchor: None,
        };
        let _ = tab.reload();
        tab
    }

    /// "Drives list" tab: content is the drive list, not bound to any directory.
    pub(crate) fn drives() -> Self {
        let mut tab = Self {
            title: crate::tr("Drives").to_string(),
            source: TabSource::Drives,
            path: PathBuf::new(),
            path_input: String::new(),
            path_editing: false,
            path_edit_focus: false,
            history: Vec::new(),
            history_index: 0,
            entries: Vec::new(),
            revision: 0,
            row_cache: None,
            sort: SortColumn::Name,
            ascending: true,
            selected: BTreeSet::new(),
            selection_anchor: None,
        };
        let _ = tab.reload();
        tab
    }

    /// Preview tab for one file. It has no directory listing, so `reload` is a no-op for this source.
    pub(crate) fn preview(path: PathBuf) -> Self {
        Self {
            title: format!("{} - {}", crate::tr("Preview"), title_of(&path)),
            source: TabSource::Preview,
            path_input: path.to_string_lossy().into_owned(),
            path: path.clone(),
            path_editing: false,
            path_edit_focus: false,
            history: vec![TabHistoryEntry::new(path)],
            history_index: 0,
            entries: Vec::new(),
            revision: 0,
            row_cache: None,
            sort: SortColumn::Name,
            ascending: true,
            selected: BTreeSet::new(),
            selection_anchor: None,
        }
    }

    pub(crate) fn apply_path(&mut self, path: PathBuf) -> io::Result<()> {
        self.source = TabSource::Directory;
        self.path = path.clone();
        self.path_input = path.to_string_lossy().into_owned();
        // Return to breadcrumb display after navigating.
        self.path_editing = false;
        self.path_edit_focus = false;
        self.title = title_of(&path);
        self.selected.clear();
        self.selection_anchor = None;
        self.reload()
    }

    /// Store the current selection in the active history entry so returning later can restore it.
    pub(crate) fn capture_selection(&mut self) {
        let snapshot = snapshot_selection(&self.entries, &self.selected, self.selection_anchor);
        if let Some(entry) = self.history.get_mut(self.history_index) {
            entry.selection = snapshot;
        }
    }

    /// Navigate to a history entry and remap its saved selection onto the fresh listing.
    fn apply_history_entry(&mut self, entry: &TabHistoryEntry) -> io::Result<Option<usize>> {
        self.apply_path(entry.path.clone())?;
        let (selected, anchor, focus) = restore_selection(&self.entries, &entry.selection);
        self.selected = selected;
        self.selection_anchor = anchor;
        if let Some(index) = focus {
            crate::debug_log!(
                "history selection restored: {} row {}",
                entry.path.display(),
                index
            );
        }
        Ok(focus)
    }

    pub(crate) fn reload(&mut self) -> io::Result<()> {
        // A preview tab shows one file; it has no directory listing to refresh.
        if self.source == TabSource::Preview {
            return Ok(());
        }
        // Drives list: enumerate drives from the system, present them as ordinary entries, double-click enters the drive.
        if self.source == TabSource::Drives {
            self.entries = refresh_drives()
                .into_iter()
                .map(|drive| FileEntry {
                    name: drive.name.clone(),
                    path: PathBuf::from(&drive.name),
                    is_dir: true,
                    size: drive.total,
                    modified: 0,
                })
                .collect();
            self.sort_entries();
            return Ok(());
        }
        let mut entries = Vec::new();
        for item in fs::read_dir(&self.path)? {
            let item = match item {
                Ok(item) => item,
                Err(_) => continue,
            };
            let metadata = match item.metadata() {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            let is_dir = metadata.is_dir();
            // Whether hidden / system entries are shown is decided by [System] config (hidden by default);
            // ordinary files are unaffected.
            if is_dir && !show_hidden_system() && should_hide_directory(&metadata) {
                continue;
            }
            entries.push(FileEntry {
                name: item.file_name().to_string_lossy().into_owned(),
                path: item.path(),
                is_dir,
                size: if metadata.is_dir() { 0 } else { metadata.len() },
                modified: system_time_secs(metadata.modified().ok()),
            });
        }
        self.entries = entries;
        self.sort_entries();
        Ok(())
    }

    pub(crate) fn navigate(&mut self, path: PathBuf) -> io::Result<Option<usize>> {
        if !path.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                crate::tf!("Not a valid folder: {}", path.display()),
            ));
        }
        if self
            .history
            .get(self.history_index)
            .map(|entry| &entry.path)
            == Some(&path)
        {
            return Ok(None);
        }
        self.capture_selection();
        self.history.truncate(self.history_index + 1);
        let entry = TabHistoryEntry::new(path);
        self.history.push(entry.clone());
        self.history_index = self.history.len() - 1;
        self.apply_history_entry(&entry)
    }

    /// Address bar submission: a folder opens directly; a file opens its parent folder
    /// and selects that file. Returns the selected row index so the list can reveal it.
    pub(crate) fn navigate_address(&mut self, path: PathBuf) -> io::Result<Option<usize>> {
        crate::debug_log!("address submit: {}", path.display());
        if !path.is_file() {
            self.navigate(path)?;
            return Ok(None);
        }
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(PathBuf::from);
        let Some(parent) = parent else {
            self.navigate(path)?;
            return Ok(None);
        };
        self.navigate(parent)?;
        self.selected.clear();
        self.selection_anchor = None;
        let file_name = path.file_name();
        let index = self
            .entries
            .iter()
            .position(|entry| entry.path.file_name() == file_name);
        if let Some(index) = index {
            self.selected.insert(index);
            self.selection_anchor = Some(index);
        }
        self.capture_selection();
        crate::debug_log!("address selected row: {:?}", index);
        Ok(index)
    }

    pub(crate) fn back(&mut self) -> io::Result<Option<usize>> {
        if self.history_index == 0 {
            return Ok(None);
        }
        self.capture_selection();
        self.history_index -= 1;
        let entry = self.history[self.history_index].clone();
        crate::debug_log!("history back: {}", entry.path.display());
        self.apply_history_entry(&entry)
    }

    pub(crate) fn forward(&mut self) -> io::Result<Option<usize>> {
        if self.history_index + 1 >= self.history.len() {
            return Ok(None);
        }
        self.capture_selection();
        self.history_index += 1;
        let entry = self.history[self.history_index].clone();
        crate::debug_log!("history forward: {}", entry.path.display());
        self.apply_history_entry(&entry)
    }

    pub(crate) fn go_up(&mut self) -> io::Result<Option<usize>> {
        // Drives and preview tabs have no parent level.
        if self.source != TabSource::Directory {
            return Ok(None);
        }
        let Some(parent) = self.path.parent().map(Path::to_path_buf) else {
            return Ok(None);
        };
        if parent.as_os_str().is_empty() || parent == self.path {
            return Ok(None);
        }
        // Going up after entering a folder should reuse the parent's history entry, so the
        // selection from before entering the child comes back instead of being cleared.
        if self.history_index > 0 && self.history[self.history_index - 1].path == parent {
            return self.back();
        }
        self.navigate(parent)
    }

    pub(crate) fn toggle_sort(&mut self, column: SortColumn) {
        if self.sort == column {
            self.ascending = !self.ascending;
        } else {
            self.sort = column;
            self.ascending = true;
        }
        self.sort_entries();
    }

    pub(crate) fn sort_entries(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        // Sorting changes indices: remember selected items by path first, then remap to new indices after sorting,
        // so the multi-selection does not point at the wrong entries.
        let selected_paths: HashSet<PathBuf> = self
            .selected
            .iter()
            .filter_map(|&index| self.entries.get(index))
            .map(|entry| entry.path.clone())
            .collect();
        let anchor_path = self
            .selection_anchor
            .and_then(|index| self.entries.get(index))
            .map(|entry| entry.path.clone());
        // Compute collation keys once per sort: Windows zh-CN keys put Chinese names in pinyin order.
        let name_keys: HashMap<String, Vec<u8>> = if self.sort == SortColumn::Name {
            self.entries
                .iter()
                .map(|entry| (entry.name.clone(), windows_api::name_sort_key(&entry.name)))
                .collect()
        } else {
            HashMap::new()
        };
        self.entries.sort_by(|left, right| {
            if left.is_dir != right.is_dir {
                return right.is_dir.cmp(&left.is_dir);
            }
            let ordering = match self.sort {
                SortColumn::Name => name_keys[&left.name]
                    .cmp(&name_keys[&right.name])
                    .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase())),
                SortColumn::Size => left.size.cmp(&right.size),
                SortColumn::Modified => left.modified.cmp(&right.modified),
            };
            if self.ascending {
                ordering
            } else {
                ordering.reverse()
            }
        });
        self.selected = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| selected_paths.contains(&entry.path))
            .map(|(index, _)| index)
            .collect();
        self.selection_anchor = anchor_path
            .as_ref()
            .and_then(|path| self.entries.iter().position(|entry| &entry.path == path))
            .filter(|index| self.selected.contains(index))
            .or_else(|| self.selected.iter().next().copied());
    }

    /// Layout cache: reuse the previous frame's Galleys when directory content and scale are unchanged.
    pub(crate) fn ensure_row_cache(&mut self, ui: &egui::Ui) {
        let pixels_per_point = ui.ctx().pixels_per_point();
        let font_size = egui::TextStyle::Button.resolve(ui.style()).size;
        if let Some(cache) = &self.row_cache {
            if cache.revision == self.revision
                && (cache.pixels_per_point - pixels_per_point).abs() < f32::EPSILON
                && (cache.font_size - font_size).abs() < f32::EPSILON
            {
                return;
            }
        }
        // Prepare the text first to avoid the ui.fonts closure conflicting with &mut self.
        let labels: Vec<(String, String, String)> = self
            .entries
            .iter()
            .map(|entry| {
                let size_label = if entry.is_dir {
                    crate::tr("Folder").to_string()
                } else {
                    format_bytes(entry.size)
                };
                (entry.name.clone(), size_label, format_time(entry.modified))
            })
            .collect();
        let font_id = egui::TextStyle::Button.resolve(ui.style());
        let (rows, header_widths) = ui.fonts(|fonts| {
            let rows = labels
                .iter()
                .map(|(name, size, time)| RowView {
                    search_key: crate::filter_search_key(name),
                    name: fonts.layout_no_wrap(
                        name.clone(),
                        font_id.clone(),
                        egui::Color32::WHITE,
                    ),
                    size: fonts.layout_no_wrap(
                        size.clone(),
                        font_id.clone(),
                        egui::Color32::WHITE,
                    ),
                    time: fonts.layout_no_wrap(
                        time.clone(),
                        font_id.clone(),
                        egui::Color32::WHITE,
                    ),
                })
                .collect::<Vec<_>>();
            // Header labels share the data rows' column offsets, so reserve enough width for them too.
            // Measure with the widest sort-arrow suffix; the row cache is rebuilt on language/font changes.
            let header_widths = [
                crate::tr("Name"),
                crate::tr("Size"),
                crate::tr("Modified"),
            ]
            .map(|label| {
                fonts
                    .layout_no_wrap(
                        format!("{} ↓", label),
                        font_id.clone(),
                        egui::Color32::WHITE,
                    )
                    .rect
                    .width()
            });
            (rows, header_widths)
        });
        let name_width = (rows
            .iter()
            .map(|row| row.name.rect.width())
            .fold(0.0, f32::max)
            + 32.0)
            // Name text starts 24 px into the column (4 px inset + 20 px icon slot).
            .max(header_widths[0] + 24.0 + 8.0);
        let size_width = (rows
            .iter()
            .map(|row| row.size.rect.width())
            .fold(0.0, f32::max)
            + 16.0)
            .max(header_widths[1] + 16.0);
        let time_width = (rows
            .iter()
            .map(|row| row.time.rect.width())
            .fold(0.0, f32::max)
            + 16.0)
            .max(header_widths[2] + 16.0);
        self.row_cache = Some(RowCache {
            revision: self.revision,
            pixels_per_point,
            font_size,
            rows,
            name_width,
            size_width,
            time_width,
        });
    }

    pub(crate) fn sort_label(&self, column: SortColumn, label: &str) -> String {
        if self.sort != column {
            return label.to_string();
        }
        if self.ascending {
            format!("{} ↑", label)
        } else {
            format!("{} ↓", label)
        }
    }
}

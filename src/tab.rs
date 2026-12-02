//! 标签页：路径与前进后退历史、目录加载与排序、行排版缓存。

use crate::prelude::*;
use crate::*;

pub(crate) struct RowCache {
    pub(crate) revision: u64,
    pub(crate) pixels_per_point: f32,
    /// 字号也纳入缓存键：字号变化时 Galley 必须重新排版。
    pub(crate) font_size: f32,
    pub(crate) rows: Vec<RowView>,
    pub(crate) name_width: f32,
    pub(crate) size_width: f32,
    pub(crate) time_width: f32,
}

/// 一个标签的内容来源。平时是磁盘上的目录；当启动时发现配置里保存的路径
/// 已经不存在，标签会退回「驱动器列表」这个虚拟视图，而不是显示一个空错误。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabSource {
    Directory,
    Drives,
}

pub(crate) struct Tab {
    pub(crate) title: String,
    /// 当前视图的来源；`Drives` 时 `path` 为空。
    pub(crate) source: TabSource,
    pub(crate) path: PathBuf,
    pub(crate) path_input: String,
    /// 路径栏是否处于输入框模式（false 时显示面包屑）。
    pub(crate) path_editing: bool,
    /// 切换到输入框模式的下一帧请求键盘焦点。
    pub(crate) path_edit_focus: bool,
    pub(crate) history: Vec<PathBuf>,
    pub(crate) history_index: usize,
    pub(crate) entries: Vec<FileEntry>,
    /// entries 变化计数，用于让排版缓存失效。
    pub(crate) revision: u64,
    /// 文件列表每行的排版结果，仅在目录内容/缩放变化时重建。
    pub(crate) row_cache: Option<RowCache>,
    pub(crate) sort: SortColumn,
    pub(crate) ascending: bool,
    /// 选中的条目下标（支持多选）。
    pub(crate) selected: BTreeSet<usize>,
    /// Shift 范围选择的锚点（最近一次普通点击/按下的条目下标）。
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
            history: vec![path],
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

    /// 「驱动器列表」标签：内容是驱动器清单，不绑定任何目录。
    pub(crate) fn drives() -> Self {
        let mut tab = Self {
            title: crate::tr("Drives", "驱动器").to_string(),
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

    pub(crate) fn apply_path(&mut self, path: PathBuf) -> io::Result<()> {
        self.source = TabSource::Directory;
        self.path = path.clone();
        self.path_input = path.to_string_lossy().into_owned();
        // 跳转后回到面包屑显示。
        self.path_editing = false;
        self.path_edit_focus = false;
        self.title = title_of(&path);
        self.selected.clear();
        self.selection_anchor = None;
        self.reload()
    }

    pub(crate) fn reload(&mut self) -> io::Result<()> {
        // 驱动器列表：从系统枚举驱动器，按普通条目呈现，双击即进入对应盘符。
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
            // 是否展示隐藏 / 系统目录由 [System] 里的配置决定（默认不展示）；
            // 普通文件不受影响。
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

    pub(crate) fn navigate(&mut self, path: PathBuf) -> io::Result<()> {
        if !path.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                crate::tf!("Not a valid folder: {}", "不是有效文件夹：{}", path.display()),
            ));
        }
        if self.history.get(self.history_index) == Some(&path) {
            return Ok(());
        }
        self.history.truncate(self.history_index + 1);
        self.history.push(path.clone());
        self.history_index = self.history.len() - 1;
        self.apply_path(path)
    }

    pub(crate) fn back(&mut self) -> io::Result<()> {
        if self.history_index == 0 {
            return Ok(());
        }
        self.history_index -= 1;
        let path = self.history[self.history_index].clone();
        self.apply_path(path)
    }

    pub(crate) fn forward(&mut self) -> io::Result<()> {
        if self.history_index + 1 >= self.history.len() {
            return Ok(());
        }
        self.history_index += 1;
        let path = self.history[self.history_index].clone();
        self.apply_path(path)
    }

    pub(crate) fn go_up(&mut self) -> io::Result<()> {
        // 驱动器列表没有上一级。
        if self.source == TabSource::Drives {
            return Ok(());
        }
        let parent = self.path.parent().map(|path| path.to_path_buf());
        if let Some(parent) = parent {
            if !parent.as_os_str().is_empty() && parent != self.path {
                return self.navigate(parent);
            }
        }
        Ok(())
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
        // 排序会改变下标：先按路径记下已选中项，排序后重新映射为新的下标，
        // 避免多选集合指向错误的条目。
        let selected_paths: HashSet<PathBuf> = self
            .selected
            .iter()
            .filter_map(|&index| self.entries.get(index))
            .map(|entry| entry.path.clone())
            .collect();
        self.entries.sort_by(|left, right| {
            if left.is_dir != right.is_dir {
                return right.is_dir.cmp(&left.is_dir);
            }
            let ordering = match self.sort {
                SortColumn::Name => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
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
        let anchor_valid = self
            .selection_anchor
            .map_or(false, |anchor| self.selected.contains(&anchor));
        if !anchor_valid {
            self.selection_anchor = self.selected.iter().next().copied();
        }
    }

    /// 排版缓存：目录内容或缩放比例没变时，直接复用上一帧的 Galley。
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
        // 先把文本准备好，避免 ui.fonts 的闭包与 &mut self 冲突。
        let labels: Vec<(String, String, String)> = self
            .entries
            .iter()
            .map(|entry| {
                let size_label = if entry.is_dir {
                    crate::tr("Folder", "文件夹").to_string()
                } else {
                    format_bytes(entry.size)
                };
                (entry.name.clone(), size_label, format_time(entry.modified))
            })
            .collect();
        let font_id = egui::TextStyle::Button.resolve(ui.style());
        let rows = ui.fonts(|fonts| {
            labels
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
                .collect::<Vec<_>>()
        });
        let name_width = rows
            .iter()
            .map(|row| row.name.rect.width())
            .fold(0.0, f32::max)
            + 32.0;
        let size_width = rows
            .iter()
            .map(|row| row.size.rect.width())
            .fold(0.0, f32::max)
            + 16.0;
        let time_width = rows
            .iter()
            .map(|row| row.time.rect.width())
            .fold(0.0, f32::max)
            + 16.0;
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

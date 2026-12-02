//! 数据模型：分栏布局、驱动器、目录项、排序、拖拽落点与面包屑菜单状态。

use crate::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaneLayout {
    Horizontal,
    Vertical,
}

#[derive(Clone)]
pub(crate) struct DriveInfo {
    pub(crate) name: String,
    pub(crate) total: u64,
    pub(crate) free: u64,
    pub(crate) kind: &'static str,
}

pub(crate) struct FileEntry {
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    pub(crate) is_dir: bool,
    pub(crate) size: u64,
    pub(crate) modified: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortColumn {
    Name,
    Size,
    Modified,
}

/// 一行的三段排版结果。Galley 可跨帧复用，绘制时用 override 颜色覆盖，
/// 避免每帧为每个单元格重新排版（在大目录下这曾是最大的临时内存开销）。
pub(crate) struct RowView {
    pub(crate) name: Arc<egui::Galley>,
    pub(crate) size: Arc<egui::Galley>,
    pub(crate) time: Arc<egui::Galley>,
    /// 快速过滤的检索键（原名 + 拼音首字母），随排版缓存一起生成。
    pub(crate) search_key: String,
}

pub(crate) enum IconResult {
    Ready {
        key: String,
        rgba: Vec<u8>,
        width: usize,
        height: usize,
    },
    Failed(String),
}

/// 拖拽落下后待用户确认的操作：源路径、目标目录、提示用的描述。
#[derive(Clone)]
pub(crate) struct PendingTransfer {
    pub(crate) sources: Vec<PathBuf>,
    pub(crate) dest_dir: PathBuf,
    /// 提示文字里的「“a.txt”」或「这 3 个项目」。
    pub(crate) describe: String,
}

/// 正在进行的拖拽：要搬走的路径，以及跟着光标走的悬浮标签文字。
#[derive(Clone)]
pub(crate) struct DragPayload {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) label: String,
    /// 拖拽从哪一栏开始，用来区分「拖回本栏空白处 = 取消」和「拖进本栏的子文件夹」。
    pub(crate) pane: usize,
}

/// 一栏里可以作为拖拽落点的区域。整栏是宽泛的默认落点（放到当前目录），
/// 文件夹行与地址栏的面包屑级别则更精确（放到那个子目录），命中时优先。
#[derive(Default)]
pub(crate) struct PaneDropZones {
    pub(crate) base: Option<(egui::Rect, PathBuf)>,
    pub(crate) inner: Vec<(egui::Rect, PathBuf)>,
}

/// 落点解析结果：目标目录、需要高亮的矩形、以及是否属于行/面包屑这类精确落点。
pub(crate) struct DropTarget {
    pub(crate) path: PathBuf,
    pub(crate) rect: egui::Rect,
    pub(crate) inner: bool,
}

/// 在松手位置找目标目录：文件夹行 / 面包屑级别优先于整栏；同栏内的精确落点
/// 也算有效（把文件拖进本栏的子文件夹），只有同栏空白处才是取消。
pub(crate) fn resolve_drop_target(
    zones: &[PaneDropZones],
    pos: egui::Pos2,
    source_pane: usize,
    payload: &DragPayload,
) -> Option<DropTarget> {
    for (index, zone) in zones.iter().enumerate() {
        let base_path = zone.base.as_ref().map(|(_, path)| path.as_path());
        // 倒序：后画的（更靠下的行）优先命中。
        for (rect, path) in zone.inner.iter().rev() {
            if !rect.contains(pos) {
                continue;
            }
            // 拖到自己身上、或拖进自己的子目录里都没有意义（transfer_paths 也会拒绝）。
            if payload.paths.iter().any(|source| path.starts_with(source)) {
                continue;
            }
            // 一栏的当前目录不用行/面包屑表达：那是"空白处"，同栏时按取消处理。
            if index == source_pane && Some(path.as_path()) == base_path {
                continue;
            }
            return Some(DropTarget {
                path: path.clone(),
                rect: *rect,
                inner: true,
            });
        }
        if index == source_pane {
            continue;
        }
        if let Some((rect, path)) = &zone.base {
            if rect.contains(pos) {
                return Some(DropTarget {
                    path: path.clone(),
                    rect: *rect,
                    inner: false,
                });
            }
        }
    }
    None
}

/// 面包屑 "…" 被点击后弹出的层级列表。
pub(crate) struct CrumbMenu {
    pub(crate) pane: usize,
    /// "…" 所占的矩形，点击它本身不算点击外部。
    pub(crate) anchor: egui::Rect,
    /// 弹出菜单左上角位置。
    pub(crate) pos: egui::Pos2,
    /// 被折叠的层级（由浅到深）。
    pub(crate) items: Vec<(String, PathBuf)>,
}

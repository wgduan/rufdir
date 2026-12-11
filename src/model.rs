//! Data models: pane layout, drives, directory entries, sorting, drop targets and breadcrumb menu state.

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

/// Layout result of a row's three segments. Galleys can be reused across frames with override colors at draw time,
/// avoiding re-laying out every cell every frame (this used to be the largest temporary allocation in big directories).
pub(crate) struct RowView {
    pub(crate) name: Arc<egui::Galley>,
    pub(crate) size: Arc<egui::Galley>,
    pub(crate) time: Arc<egui::Galley>,
    /// Search key for quick filtering (original name + pinyin initials), generated together with the layout cache.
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

/// Where a transfer awaiting confirmation came from. Drag/drop asks Copy vs Move;
/// paste already knows the operation from the clipboard drop effect, so it only asks
/// what to do with colliding names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransferKind {
    Drop,
    PasteCopy,
    PasteMove,
}

/// Operation awaiting confirmation after a drop or a conflicting paste: source paths,
/// target directory, a description for the hint and the operation it originated from.
/// Permanent deletion awaiting confirmation. Pane and target selection are captured when the
/// dialog opens, so a later pane switch or selection change cannot misdirect the recovery.
#[derive(Clone)]
pub(crate) struct PendingDelete {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) describe: String,
    pub(crate) pane: usize,
    /// Row to select after the files are gone: the next surviving item, or the previous one
    /// when the deleted row was last.
    pub(crate) target: Option<PathBuf>,
}

#[derive(Clone)]
pub(crate) struct PendingTransfer {
    pub(crate) sources: Vec<PathBuf>,
    pub(crate) dest_dir: PathBuf,
    /// The "a.txt" or "these 3 items" part of a hint text.
    pub(crate) describe: String,
    pub(crate) kind: TransferKind,
}

/// Inline rename request from the file/folder context menu.
#[derive(Clone)]
pub(crate) struct PendingRename {
    /// Full path of the item to rename.
    pub(crate) path: PathBuf,
    /// Editable name (initially the file/folder name, extension included).
    pub(crate) name: String,
    /// Error from the last attempt, shown in the dialog without closing it.
    pub(crate) error: Option<String>,
    /// Which pane's selection the item belongs to, used to restore the selection after renaming.
    pub(crate) pane: usize,
    /// Request keyboard focus on the text field on the next frame.
    pub(crate) focus_pending: bool,
    /// Set by the inline editor's close button; consumed by `draw_rename` on the same frame.
    pub(crate) cancel_requested: bool,
}

/// Inline rename of a favorite's display label, drawn over the original sidebar row.
#[derive(Clone)]
pub(crate) struct FavoriteRename {
    /// Path of the favorite being renamed; used to find the row again if the list changes.
    pub(crate) path: PathBuf,
    /// Editable display label.
    pub(crate) name: String,
    /// Index captured when editing started, used only as a fallback lookup.
    pub(crate) index: usize,
    /// Request keyboard focus and select the whole label on the next frame.
    pub(crate) focus_pending: bool,
    /// Set by the editor's cancel button; consumed on the same frame.
    pub(crate) cancel_requested: bool,
}

/// A copy / move batch handed to the background worker. Everything the UI needs to finish the
/// operation (clipboard cleanup, status text, pane refresh) travels with the result.
#[derive(Clone)]
pub(crate) struct TransferJob {
    pub(crate) id: usize,
    pub(crate) sources: Vec<PathBuf>,
    pub(crate) dest_dir: PathBuf,
    pub(crate) is_move: bool,
    pub(crate) overwrite: bool,
    /// Paste (including cut-paste) vs drag-and-drop: affects clipboard cleanup and wording.
    pub(crate) is_paste: bool,
    /// Short description of the selection, shown while the job runs.
    pub(crate) describe: String,
}

/// Result sent back from the background worker when a job completes.
pub(crate) struct TransferOutcome {
    pub(crate) job: TransferJob,
    pub(crate) done: usize,
    pub(crate) failures: Vec<String>,
}

/// Bottom status-bar line while copying / just after finishing. A finished summary is kept
/// visible for a few seconds, then the bar returns to its usual warnings-only behaviour.
pub(crate) struct TransferStatus {
    pub(crate) message: String,
    pub(crate) visible_until: Option<Instant>,
}

/// Drag in progress: paths to move and the floating label text following the cursor.
#[derive(Clone)]
pub(crate) struct DragPayload {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) label: String,
    /// Which pane the drag started from, to distinguish "drop on this pane's empty area = cancel" from "drop into a subfolder of this pane".
    pub(crate) pane: usize,
}

/// Region in a pane that can act as a drop target. The whole pane is a broad default target (drop into the current directory),
/// while folder rows and breadcrumb levels are more precise (drop into that subdirectory) and take priority when hit.
#[derive(Default)]
pub(crate) struct PaneDropZones {
    pub(crate) base: Option<(egui::Rect, PathBuf)>,
    pub(crate) inner: Vec<(egui::Rect, PathBuf)>,
}

/// Drop resolution result: target directory, rectangle to highlight, and whether it is a precise row/breadcrumb target.
pub(crate) struct DropTarget {
    pub(crate) path: PathBuf,
    pub(crate) rect: egui::Rect,
    pub(crate) inner: bool,
}

/// Find the target directory at the release position: folder rows / breadcrumb levels outrank the whole pane; a precise target
/// in the same pane is also valid (dropping into a subfolder of the current pane); only the same pane's empty area means cancel.
pub(crate) fn resolve_drop_target(
    zones: &[PaneDropZones],
    pos: egui::Pos2,
    source_pane: usize,
    payload: &DragPayload,
) -> Option<DropTarget> {
    for (index, zone) in zones.iter().enumerate() {
        let base_path = zone.base.as_ref().map(|(_, path)| path.as_path());
        // Reverse order: later-drawn (lower) rows win the hit test.
        for (rect, path) in zone.inner.iter().rev() {
            if !rect.contains(pos) {
                continue;
            }
            // Dropping onto itself or into its own subdirectory is meaningless (transfer_paths rejects it too).
            if payload.paths.iter().any(|source| path.starts_with(source)) {
                continue;
            }
            // A pane's current directory is not expressed by a row/breadcrumb: that is "empty space", treated as cancel in the same pane.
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

/// Tab drag in progress: source pane and tab index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TabDrag {
    pub(crate) pane: usize,
    pub(crate) index: usize,
}

/// Rectangle that accepts a dropped tab. `insert` is the slot before a tab; the whole-pane
/// and empty-strip zones use `tail` so the tab always lands at the end.
#[derive(Clone, Copy)]
pub(crate) struct TabDropZone {
    pub(crate) rect: egui::Rect,
    pub(crate) pane: usize,
    pub(crate) insert: usize,
    pub(crate) tail: bool,
}

/// Resolved insertion slot for a tab drop, including the line drawn to preview it.
#[derive(Clone, Copy)]
pub(crate) struct TabDropTarget {
    pub(crate) pane: usize,
    pub(crate) insert: usize,
    pub(crate) line_x: f32,
    pub(crate) y_range: egui::Rangef,
}

/// Hit-test tab drop zones. Later zones (tab buttons, then the empty strip tail) win
/// over the whole-pane fallback so precise targets take priority.
pub(crate) fn resolve_tab_drop(zones: &[TabDropZone], pos: egui::Pos2) -> Option<TabDropTarget> {
    zones
        .iter()
        .rev()
        .find(|zone| zone.rect.contains(pos))
        .map(|zone| {
            let before = zone.tail || pos.x < zone.rect.center().x;
            TabDropTarget {
                pane: zone.pane,
                insert: if before { zone.insert } else { zone.insert + 1 },
                line_x: if before {
                    zone.rect.left()
                } else {
                    zone.rect.right()
                },
                y_range: zone.rect.y_range(),
            }
        })
}

/// Level list popped up after clicking the breadcrumb "...".
pub(crate) struct CrumbMenu {
    pub(crate) pane: usize,
    /// Rectangle occupied by "..."; clicking it does not count as clicking outside.
    pub(crate) anchor: egui::Rect,
    /// Top-left position of the popup menu.
    pub(crate) pos: egui::Pos2,
    /// Collapsed levels (shallow to deep).
    pub(crate) items: Vec<(String, PathBuf)>,
}

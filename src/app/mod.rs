//! Application core: state, lifecycle and top-level layout of `FileExplorerApp`.

mod delete_selection;
mod dialogs;
mod dir_watch;
mod dragdrop;
mod edge_nav;
mod favorite_rename;
mod icons;
mod init;
mod lifecycle;
mod navigation;
mod panes;
mod preview;
mod quick_filter;
mod seek;
mod settings;
mod shortcuts;
mod sidebar;
mod state;
mod tab_drag;
mod transfer;
mod video;

#[cfg(test)]
pub(crate) use delete_selection::{delete_target_path, reselect_after_reload};
#[cfg(test)]
pub(crate) use dir_watch::{path_matches, watchable};
#[cfg(test)]
pub(crate) use navigation::is_filter_navigation_key;
#[cfg(test)]
pub(crate) use preview::active_preview_tab;
#[cfg(test)]
pub(crate) use state::favorite_entry_for;
pub(crate) use preview::preview_visible;
#[cfg(test)]
pub(crate) use quick_filter::filter_dir_changed;
pub(crate) use sidebar::{clamp_sidebar_width, SIDEBAR_DEFAULT_WIDTH};
#[cfg(test)]
pub(crate) use tab_drag::move_tab_in_panes;

use crate::prelude::*;
use crate::*;
use std::sync::atomic::AtomicU64;

/// Last user input timestamp (Unix milliseconds). A background thread trims the process working
/// set only after the user has been idle for a few seconds, so Task Manager's memory figure drops
/// while nobody is interacting, without causing page-fault stutter during active use.
pub(crate) static LAST_INPUT_MS: AtomicU64 = AtomicU64::new(0);

/// A rename editor is canceled when its text field loses focus (e.g. the user clicks another
/// item), except on Enter: `TextEdit` surrenders focus itself as part of committing the name.
pub(crate) fn cancel_on_focus_loss(focus_lost: bool, enter_pressed: bool) -> bool {
    focus_lost && !enter_pressed
}

pub(crate) struct FileExplorerApp {
    pub(crate) panes: Vec<FilePane>,
    pub(crate) layout: PaneLayout,
    pub(crate) drives: Vec<DriveInfo>,
    /// Drive refresh runs on a background thread: `GetDiskFreeSpaceExW` can block for seconds on a
    /// slow / disconnected drive, and doing it on the UI thread freezes the window (including close).
    /// The UI only sends requests and non-blockingly picks up the latest result.
    pub(crate) drive_req_tx: Sender<()>,
    pub(crate) drive_result_rx: Receiver<Vec<DriveInfo>>,
    pub(crate) drive_refresh_pending: bool,
    pub(crate) favorites: Vec<(String, PathBuf)>,
    pub(crate) active_pane: usize,
    /// Message for the most recent operation. The bottom status bar shows only warnings / errors;
    /// ordinary results are still recorded here but no longer disturb the user.
    pub(crate) status: String,
    /// Whether `status` is a warning / error; when false, the bottom status bar content is not drawn.
    pub(crate) status_alert: bool,
    pub(crate) last_drive_refresh: Instant,
    /// Background watchers for the active directory in each pane, and the paths they report.
    /// Notifications are coalesced and applied on the UI thread, so Explorer's changes refresh
    /// the list without a manual F5.
    pub(crate) dir_change_tx: Sender<PathBuf>,
    pub(crate) dir_change_rx: Receiver<PathBuf>,
    pub(crate) directory_watches: HashMap<PathBuf, windows_watch::DirectoryWatch>,
    pub(crate) pending_dir_changes: HashSet<PathBuf>,
    pub(crate) icons: HashMap<String, egui::TextureHandle>,
    pub(crate) icon_request_tx: Sender<(String, PathBuf, bool)>,
    pub(crate) icon_result_rx: Receiver<IconResult>,
    pub(crate) pending_icons: HashSet<String>,
    pub(crate) loaded_real_icons: HashSet<String>,
    /// Paths whose large preview icon has been requested (once per path, even on failure).
    pub(crate) preview_icon_requests: HashSet<PathBuf>,
    pub(crate) icons_initialized: bool,
    /// Whether the address bar input has focus (while focused, file shortcuts yield to text editing).
    pub(crate) path_edit_focused: bool,
    /// Widget Id and rectangle of the address bar, used to tell whether a click landed inside it.
    pub(crate) path_edit_id: Option<egui::Id>,
    pub(crate) path_edit_rect: Option<egui::Rect>,
    /// Permanent deletion awaiting confirmation, including the row to select afterwards.
    pub(crate) pending_permanent_delete: Option<PendingDelete>,
    /// A batch of paths and the target directory awaiting the user's Copy / Move / Cancel choice after a drop.
    pub(crate) pending_transfer: Option<PendingTransfer>,
    /// Background copy/move worker: jobs go in, outcomes come back without blocking the UI thread.
    pub(crate) transfer_req_tx: Sender<TransferJob>,
    pub(crate) transfer_result_rx: Receiver<TransferOutcome>,
    /// Submitted jobs not yet reported; drives the "Copying…" status line.
    pub(crate) active_transfers: Vec<TransferJob>,
    /// Transient bottom-bar line for an in-flight or just-finished transfer.
    pub(crate) transfer_status: Option<TransferStatus>,
    /// Rename dialog opened from the file/folder context menu (single item only).
    pub(crate) pending_rename: Option<PendingRename>,
    /// Inline rename of a favorite's display label in the sidebar.
    pub(crate) favorite_rename: Option<FavoriteRename>,
    /// Entries currently being dragged (source paths and floating label text), cleared on release.
    pub(crate) drag_payload: Option<DragPayload>,
    /// Native OLE drag handed off to Windows when an in-app drag crosses the window boundary;
    /// the channel reports whether the drop copied or moved the files.
    pub(crate) native_drag_rx: Option<Receiver<windows_dragdrop::NativeDragOutcome>>,
    /// Files from our own OLE drag dropped back onto Rufdir: winit reports them as DroppedFile but
    /// performs no transfer, so resolve a pane target once the drag result arrives.
    pub(crate) native_drop_on_self: Option<(Vec<PathBuf>, egui::Pos2)>,
    /// Index of the favorite item being dragged for reordering; valid only while the pointer is down.
    pub(crate) favorite_drag_from: Option<usize>,
    /// Tab being dragged between (or within) panes.
    pub(crate) tab_drag: Option<TabDrag>,
    /// Tab drop zones collected from every pane, refreshed while panes are drawn.
    pub(crate) tab_drop_zones: Vec<TabDropZone>,
    /// Drop targets for each pane (whole-pane area + precise folder-row/breadcrumb targets),
    /// refreshed each frame in `draw_pane`; the value read may be from the previous frame, which is fine because pane layout is stable.
    pub(crate) pane_drop_zones: Vec<PaneDropZones>,
    /// The level list expanded from the breadcrumb "...".
    pub(crate) crumb_menu: Option<CrumbMenu>,
    /// Items marked as cut by this app, shown ghosted in the list (Windows ghosted effect).
    pub(crate) cut_paths: HashSet<PathBuf>,
    /// Current color theme (Light / Dark / Rust), Rust by default.
    pub(crate) theme: Theme,
    /// Theme already confirmed and sent to egui; None means not yet forced on the first frame, to avoid window init overriding it.
    /// Cannot compare only dark_mode, because both Dark and Rust are dark themes.
    pub(crate) applied_theme: Option<Theme>,
    /// Whether the sidebar is collapsed into a vertical icon-only rail. When collapsed, drives and favorites
    /// each become a single button that opens a list menu.
    pub(crate) sidebar_collapsed: bool,
    /// Width of the expanded sidebar, adjusted by dragging the divider and restored from config.
    pub(crate) sidebar_width: f32,
    /// Texture cache for toolbar icons: name -> (generated pixel size, texture). Regenerated when DPI changes.
    pub(crate) ui_icons: HashMap<String, (u32, egui::TextureHandle)>,
    /// Texture cache for favorite directory icons: path -> system icon texture (`None` means unavailable;
    /// drawing falls back to the built-in folder icon and does not retry).
    pub(crate) shell_icons: HashMap<String, Option<egui::TextureHandle>>,
    /// Whether each shortcut was down on the previous frame, used to detect the "just pressed" rising edge.
    pub(crate) prev_delete_down: bool,
    pub(crate) prev_ctrl_c_down: bool,
    pub(crate) prev_ctrl_v_down: bool,
    pub(crate) prev_ctrl_x_down: bool,
    pub(crate) prev_ctrl_a_down: bool,
    pub(crate) prev_esc_down: bool,
    /// Previous-frame state of F2, used to detect the "just pressed" edge for renaming.
    pub(crate) prev_f2_down: bool,
    /// Quick filter: whether the input box in the active pane's status bar is open, its text, pending focus request,
    /// input rectangle (to keep focus on click), and previous-frame down state of the 36 letter/digit keys.
    pub(crate) filter_open: bool,
    pub(crate) filter_query: String,
    /// Directory the filter was opened in; a navigation away clears the filter automatically.
    pub(crate) filter_dir: Option<PathBuf>,
    pub(crate) filter_focus_pending: bool,
    pub(crate) filter_edit_rect: Option<egui::Rect>,
    pub(crate) prev_alnum: [bool; 36],
    /// QuickLook-style preview: requests go to a worker thread because Shell thumbnail decoding can block;
    /// results are cached by path and turned into textures lazily in the preview pane.
    pub(crate) preview_req_tx: Sender<PathBuf>,
    pub(crate) preview_result_rx: Receiver<(PathBuf, PreviewData)>,
    pub(crate) previews: HashMap<PathBuf, PreviewData>,
    pub(crate) preview_pending: HashSet<PathBuf>,
    pub(crate) preview_textures: HashMap<PathBuf, egui::TextureHandle>,
    /// Pane to return to when the current preview tab is closed.
    pub(crate) preview_return_pane: Option<usize>,
    /// Pane currently showing the preview tab; the originating file pane stays active.
    pub(crate) preview_pane: Option<usize>,
    /// While Up/Down is held, preview loading is paused to avoid one load per repeated row.
    pub(crate) preview_arrow_held: bool,
    pub(crate) prev_space_down: bool,
    /// Rising-edge state of Up/Down, used for keyboard navigation of the active file list.
    pub(crate) prev_up_down: bool,
    pub(crate) prev_down_down: bool,
    pub(crate) prev_return_down: bool,
    pub(crate) prev_backspace_down: bool,
    pub(crate) prev_tab_down: bool,
    pub(crate) prev_page_up_down: bool,
    pub(crate) prev_page_down_down: bool,
    /// Previous-frame state of Home/End, used to jump to the first/last visible row.
    pub(crate) edge_nav: edge_nav::EdgeNavState,
    /// Auto-repeat schedule while an arrow key is held down.
    pub(crate) arrow_repeat: Option<navigation::ArrowRepeat>,
    /// Previous-frame state and repeat schedule for Left/Right media seeking.
    pub(crate) prev_left_down: bool,
    pub(crate) prev_right_down: bool,
    pub(crate) seek_repeat: Option<seek::SeekRepeat>,
    /// (pane, entry index) to scroll into view on the next draw after a keyboard selection change.
    pub(crate) scroll_to_selected: Option<(usize, usize)>,
    /// Number of rows currently visible in the active file list, used by PageUp/PageDown.
    pub(crate) page_rows: usize,
    /// Hide the stationary mouse's row hover highlight after keyboard navigation until the pointer moves again.
    pub(crate) file_hover_suppressed: bool,
    /// Native video preview: top-level HWND, active Media Foundation engine and its file path.
    pub(crate) host_hwnd: Option<isize>,
    pub(crate) video_player: Option<crate::platform::windows_video::VideoPlayer>,
    pub(crate) video_path: Option<PathBuf>,
    /// Preview volume for the current video only, seeded from the system mix when it opens.
    /// 0.0 means muted; the last non-zero level is kept for the mute button to restore.
    pub(crate) video_volume: f32,
    /// Volume to restore when the mute button is clicked while the preview is muted.
    pub(crate) video_volume_before_mute: f32,
    /// Window position (outer top-left) and inner size, updated from the viewport each frame and written to config on exit.
    /// Keep the normal size from before maximizing, so unmaximizing on the next launch restores it.
    pub(crate) window_pos: Option<egui::Pos2>,
    pub(crate) window_inner_size: Option<egui::Vec2>,
    pub(crate) window_maximized: bool,
    /// Whether the About window is open.
    pub(crate) about_open: bool,
    /// Whether the system settings window is open.
    pub(crate) config_open: bool,
    /// Draft values in the system settings window: no effect until Apply / Save is clicked.
    pub(crate) config_draft: SystemConfig,
    /// Currently effective system settings (Apply changes these but does not write to disk).
    pub(crate) config_current: SystemConfig,
    /// System settings written to the config file: read at startup and written back on exit,
    /// so "applied but not saved" is not accidentally persisted on exit.
    pub(crate) config_saved: SystemConfig,
}

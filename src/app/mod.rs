//! Application core: state, lifecycle and top-level layout of `FileExplorerApp`.

mod dialogs;
mod dragdrop;
mod panes;
mod settings;
mod shortcuts;
mod sidebar;

use crate::prelude::*;
use crate::*;
use std::sync::atomic::AtomicU64;

/// Last user input timestamp (Unix milliseconds). A background thread trims the process working
/// set only after the user has been idle for a few seconds, so Task Manager's memory figure drops
/// while nobody is interacting, without causing page-fault stutter during active use.
pub(crate) static LAST_INPUT_MS: AtomicU64 = AtomicU64::new(0);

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
    pub(crate) icons: HashMap<String, egui::TextureHandle>,
    pub(crate) icon_request_tx: Sender<(String, PathBuf)>,
    pub(crate) icon_result_rx: Receiver<IconResult>,
    pub(crate) pending_icons: HashSet<String>,
    pub(crate) loaded_real_icons: HashSet<String>,
    pub(crate) icons_initialized: bool,
    /// Whether the address bar input has focus (while focused, file shortcuts yield to text editing).
    pub(crate) path_edit_focused: bool,
    /// Widget Id and rectangle of the address bar, used to tell whether a click landed inside it.
    pub(crate) path_edit_id: Option<egui::Id>,
    pub(crate) path_edit_rect: Option<egui::Rect>,
    /// Pending permanent deletion (list of paths, description).
    pub(crate) pending_permanent_delete: Option<(Vec<PathBuf>, String)>,
    /// A batch of paths and the target directory awaiting the user's Copy / Move / Cancel choice after a drop.
    pub(crate) pending_transfer: Option<PendingTransfer>,
    /// Rename dialog opened from the file/folder context menu (single item only).
    pub(crate) pending_rename: Option<PendingRename>,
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
    pub(crate) filter_focus_pending: bool,
    pub(crate) filter_edit_rect: Option<egui::Rect>,
    pub(crate) prev_alnum: [bool; 36],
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

impl eframe::App for FileExplorerApp {
    /// Before closing, write favorites, each pane's paths and window position/size back to the config file.
    /// Note: this is not reached when killed by Task Manager (nothing can be done about a forced kill).
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = write_config(
            &self.favorites,
            self.layout,
            &self.panes,
            self.active_pane,
            self.sidebar_collapsed,
            self.theme,
            self.window_state(),
            self.config_saved.clone(),
        );
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let input_now = ctx.input(|input| {
            !input.events.is_empty() || !input.pointer.is_still() || input.pointer.any_down()
        });
        if input_now {
            LAST_INPUT_MS.store(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
                Ordering::Relaxed,
            );
        }
        self.track_window(ctx);
        // Compare the full theme id: both Dark and Rust have dark_mode = true, so comparing only light/dark misses the switch.
        if self.applied_theme != Some(self.theme) {
            ctx.set_visuals(self.theme.visuals());
            self.applied_theme = Some(self.theme);
        }
        self.poll_icons(ctx);
        self.poll_drive_refresh();
        self.handle_external_drops(ctx);
        self.poll_native_drag(ctx);
        self.handle_shortcuts(ctx);
        if self.last_drive_refresh.elapsed() > Duration::from_secs(30) {
            self.request_drive_refresh();
            self.last_drive_refresh = Instant::now();
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                // No selected highlight: like "Add pane", only the icon itself; the background appears on hover.
                if svg_icon_button(ui, &mut self.ui_icons, "sidebar", false)
                    .on_hover_text(if self.sidebar_collapsed {
                        crate::tr("Expand sidebar")
                    } else {
                        crate::tr("Collapse sidebar")
                    })
                    .clicked()
                {
                    self.sidebar_collapsed = !self.sidebar_collapsed;
                    // Persist immediately: the collapsed state is a "set it once and keep it" preference,
                    // no need to wait for the next clean close (and it survives a forced kill).
                    self.persist_config();
                }
                ui.separator();
                if svg_icon_button(ui, &mut self.ui_icons, "add-panel", false)
                    .on_hover_text(crate::tr("Add pane"))
                    .clicked()
                {
                    self.add_pane();
                }
                if svg_icon_button(ui, &mut self.ui_icons, "remove-panel", false)
                    .on_hover_text(crate::tr("Remove current pane (at least one must remain)"))
                    .clicked()
                {
                    self.remove_pane();
                }
                ui.separator();
                // The two layout buttons also have no selected highlight, matching the look of "Add pane".
                if svg_icon_button(ui, &mut self.ui_icons, "left-right", false)
                    .on_hover_text(crate::tr("Arrange side by side"))
                    .clicked()
                {
                    self.layout = PaneLayout::Horizontal;
                }
                if svg_icon_button(ui, &mut self.ui_icons, "up-down", false)
                    .on_hover_text(crate::tr("Arrange top and bottom"))
                    .clicked()
                {
                    self.layout = PaneLayout::Vertical;
                }
                ui.separator();
                // Theme: click the button to open a menu (Light / Dark / Rust); a menu item switches directly.
                // The active theme is shown as "… (current)" and stays clickable.
                let theme_id = ui.make_persistent_id("theme_popup");
                let theme_open = ui.memory(|memory| memory.is_popup_open(theme_id));
                let theme_button = svg_icon_button(ui, &mut self.ui_icons, "bw", theme_open)
                    .on_hover_text(crate::tf!("Theme (current: {})", self.theme.label()));
                if theme_button.clicked() {
                    ui.memory_mut(|memory| memory.toggle_popup(theme_id));
                }
                let current_theme = self.theme;
                let mut picked_theme: Option<Theme> = None;
                egui::popup_below_widget(
                    ui,
                    theme_id,
                    &theme_button,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(110.0);
                        // Options come from the theme files discovered at startup: dropping a new
                        // themes/<code>.json beside the exe adds it here automatically.
                        for (code, _name) in theme_choices() {
                            let Some(theme) = Theme::from_config(code) else {
                                continue;
                            };
                            // The active theme stays clickable (clicking just keeps it), with "current" appended to the text.
                            let text = if theme == current_theme {
                                crate::tf!("{} (current)", theme.label())
                            } else {
                                theme.label()
                            };
                            if ui.button(text).clicked() {
                                picked_theme = Some(theme);
                            }
                        }
                    },
                );
                if let Some(theme) = picked_theme {
                    self.theme = theme;
                    // Persist immediately so even a forced kill next time remembers the chosen theme.
                    self.persist_config();
                }
                // The two rightmost toolbar buttons: About (far right) and system settings (immediately left of it).
                // Under right_to_left layout, earlier buttons appear on the right, so draw About first.
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if svg_icon_button(ui, &mut self.ui_icons, "about", false)
                        .on_hover_text(crate::tr("About"))
                        .clicked()
                    {
                        self.about_open = true;
                        // Both windows are centered and mutually exclusive so they cannot cover each other.
                        self.config_open = false;
                        // The centered dialog and the filter input are mutually exclusive to avoid conflicting Esc semantics.
                        self.filter_open = false;
                        self.filter_query.clear();
                    }
                    if svg_icon_button(ui, &mut self.ui_icons, "setting", false)
                        .on_hover_text(crate::tr("System Settings"))
                        .clicked()
                    {
                        self.config_open = true;
                        self.about_open = false;
                        self.filter_open = false;
                        self.filter_query.clear();
                        // Each open starts from the currently effective values as the draft.
                        self.config_draft = self.config_current.clone();
                    }
                });
            });
            ui.separator();

            // The bottom status bar shows only warnings / errors (`status_alert`); ordinary results are not displayed.
            // Still reserve the bottom space before drawing panes; otherwise panes fill "remaining height" and push the feedback out of view.
            egui::TopBottomPanel::bottom("status_bar")
                .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(6.0, 3.0)))
                .show_inside(ui, |ui| {
                    if self.status_alert && !self.status.is_empty() {
                        ui.colored_label(egui::Color32::from_rgb(235, 145, 80), &self.status);
                    }
                });

            let available = ui.available_rect_before_wrap();
            ui.with_layout(Layout::left_to_right(egui::Align::TOP), |ui| {
                // Collapsed state keeps only one icon button's width; the sidebar becomes a vertical tool bar.
                // The width is exactly the button side length so the separator on the right of the sidebar lines up with the one
                // to the right of the "Sidebar toggle" in the top toolbar: both are "one side-wide widget + one
                // item_spacing + one separator", so with the same width and start they coincide.
                let sidebar_width = if self.sidebar_collapsed {
                    icon_button_side(ui).min(available.width() * 0.32)
                } else {
                    230.0f32.min(available.width() * 0.32)
                };
                ui.allocate_ui_with_layout(
                    Vec2::new(sidebar_width, available.height()),
                    Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        if self.sidebar_collapsed {
                            self.draw_sidebar_rail(ui);
                        } else {
                            self.draw_sidebar(ui);
                        }
                    },
                );
                let sep = ui.separator();
                // Padding on both sides of the pane area must be symmetric: there is item_spacing to the right of the separator,
                // while between the pane area and the window edge there is only panel padding; filling directly would leave extra
                // blank space on the left, making the left pane look wider and the separator shifted right. Narrow the pane area by the difference.
                let panes = ui.available_rect_before_wrap();
                let left_gap = (panes.left() - sep.rect.center().x).max(0.0);
                let right_gap = (ui.ctx().screen_rect().right() - panes.right()).max(0.0);
                let content_width =
                    (panes.width() - (left_gap - right_gap).max(0.0)).max(1.0);
                let content_height = available.height();
                match self.layout {
                    PaneLayout::Horizontal => {
                        self.draw_panes_horizontal(ui, content_width, content_height)
                    }
                    PaneLayout::Vertical => {
                        self.draw_panes_vertical(ui, content_width, content_height)
                    }
                }
            });
        });

        // A drag that started in a pane may cross the window boundary this frame. Those pointer events
        // no longer reach egui, so hand off to an OLE drag while the mouse button is still held.
        self.maybe_handoff_native_drag(ctx);
        self.draw_crumb_menu(ctx);
        self.draw_delete_confirm(ctx);
        self.draw_drag_feedback(ctx);
        self.draw_transfer_confirm(ctx);
        self.draw_rename(ctx);
        self.draw_system_config(ctx);
        self.draw_about(ctx);
    }
}

impl FileExplorerApp {
    pub(crate) fn new(saved_window: Option<WindowState>, theme: Theme, system: SystemConfig) -> Self {
        let (icon_request_tx, icon_request_rx) = mpsc::channel::<(String, PathBuf)>();
        let (icon_result_tx, icon_result_rx) = mpsc::channel::<IconResult>();
        std::thread::spawn(move || {
            for (key, path) in icon_request_rx {
                match windows_icons::icon_rgba(&path) {
                    Some((rgba, width, height)) => {
                        let _ = icon_result_tx.send(IconResult::Ready {
                            key,
                            rgba,
                            width,
                            height,
                        });
                    }
                    None => {
                        let _ = icon_result_tx.send(IconResult::Failed(key));
                    }
                }
            }
        });
        // Drive enumeration queries every volume for free/total space via GetDiskFreeSpaceExW,
        // which can block for seconds on a slow or disconnected drive. Run it off the UI thread.
        let (drive_req_tx, drive_req_rx) = mpsc::channel::<()>();
        let (drive_result_tx, drive_result_rx) = mpsc::channel::<Vec<DriveInfo>>();
        std::thread::spawn(move || {
            for () in drive_req_rx {
                let _ = drive_result_tx.send(refresh_drives());
            }
        });
        // Idle memory trim: egui/OpenGL keeps ~120 MB of mostly cold pages resident when the
        // window is untouched. EmptyWorkingSet releases them without affecting committed bytes;
        // only do it after a few seconds without input so active browsing never stutters.
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_secs(5));
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            if now_ms.saturating_sub(LAST_INPUT_MS.load(Ordering::Relaxed)) > 5_000 {
                crate::windows_api::trim_working_set();
            }
        });
        // Restore each pane's paths from config first; only when there is no `[Panes]` section (first run / old version)
        // fall back to the default "two panes + current directory" layout.
        let saved = load_saved_layout();
        let (panes, layout, active_pane) = match &saved {
            Some(saved) => {
                let panes = restore_panes(saved);
                let active_pane = saved.active_pane.min(panes.len() - 1);
                (panes, saved.layout, active_pane)
            }
            // When the config has no paths at all (first run, or an empty `[Panes]` section),
            // both panes show the "drives list" instead of the directory containing the exe.
            None => (
                vec![FilePane::drives(), FilePane::drives()],
                PaneLayout::Horizontal,
                0,
            ),
        };
        let mut app = Self {
            panes,
            layout,
            // Filled by the background refresh thread shortly after startup.
            drives: Vec::new(),
            drive_req_tx,
            drive_result_rx,
            drive_refresh_pending: false,
            favorites: match load_favorites() {
                // If favorites are explicitly listed in config, use them; an empty section (or no config)
                // means first run / factory template, so fill in the local system folders automatically.
                // persist_config at the end of new() writes the result back to the config file.
                Some(list) if !list.is_empty() => list
                    .into_iter()
                    .map(|(label, path)| (favorite_label_for(&label, system.language), path))
                    .collect(),
                _ => default_favorites(),
            },
            active_pane,
            status: String::new(),
            status_alert: false,
            last_drive_refresh: Instant::now(),
            icons: HashMap::new(),
            icon_request_tx,
            icon_result_rx,
            pending_icons: HashSet::new(),
            loaded_real_icons: HashSet::new(),
            icons_initialized: false,
            path_edit_focused: false,
            path_edit_id: None,
            path_edit_rect: None,
            filter_open: false,
            filter_query: String::new(),
            filter_focus_pending: false,
            filter_edit_rect: None,
            prev_alnum: [false; 36],
            pending_permanent_delete: None,
            pending_transfer: None,
            pending_rename: None,
            drag_payload: None,
            native_drag_rx: None,
            native_drop_on_self: None,
            favorite_drag_from: None,
            pane_drop_zones: Vec::new(),
            crumb_menu: None,
            cut_paths: HashSet::new(),
            theme,
            applied_theme: None,
            // If the sidebar was collapsed at last exit (or last toggle), start collapsed;
            // if the Sidebar section or Collapsed key is missing, default to expanded and show drives and favorites directly.
            sidebar_collapsed: load_sidebar_collapsed().unwrap_or(false),
            ui_icons: HashMap::new(),
            shell_icons: HashMap::new(),
            prev_delete_down: false,
            prev_ctrl_c_down: false,
            prev_ctrl_v_down: false,
            prev_ctrl_x_down: false,
            prev_ctrl_a_down: false,
            prev_esc_down: false,
            prev_f2_down: false,
            // Remember the geometry from config first: the first frame has not reported the real window size,
            // and the startup persist_config uses it to write the original values back without wiping [Window].
            window_pos: saved_window.map(|state| state.pos),
            window_inner_size: saved_window.map(|state| state.inner_size),
            window_maximized: saved_window.map(|state| state.maximized).unwrap_or(false),
            about_open: false,
            config_open: false,
            config_draft: system.clone(),
            config_current: system.clone(),
            config_saved: system,
        };
        // Persist once at startup: makes later manual editing easy and lets old configs with only `[Favorites]`
        // gain a `[Panes]` section.
        app.persist_config();
        // A damaged config was rebuilt from the default template; surface one warning instead of
        // silently dropping the user's settings (the original was backed up in the exe folder).
        if crate::config_was_rebuilt() {
            app.set_alert(crate::tr("Configuration file was damaged and rebuilt from defaults; the original was kept as config.corrupt.*.ini").to_string());
        }
        // Kick off the first drive enumeration in the background (the thread was spawned above).
        app.request_drive_refresh();
        app
    }

    /// Record an ordinary operation result: not shown in the bottom status bar, and clears the previous warning / error.
    pub(crate) fn set_info(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_alert = false;
    }

    /// Record a warning / error: shown in orange in the bottom status bar.
    pub(crate) fn set_alert(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_alert = true;
    }

    pub(crate) fn navigate_active(&mut self, path: PathBuf) {
        let mut message = None;
        {
            let pane = &mut self.panes[self.active_pane];
            if let Err(error) = pane.active_mut().navigate(path) {
                message = Some(error.to_string());
            }
        }
        match message {
            Some(error) => self.set_alert(error),
            None => self.set_info(String::new()),
        }
    }

    pub(crate) fn add_pane(&mut self) {
        // When the current pane is the drives list, the new pane also uses the drives list (a new directory from an empty path would fail).
        if self.panes[self.active_pane].active_tab().source == TabSource::Drives {
            self.panes.push(FilePane::drives());
        } else {
            let path = self.panes[self.active_pane].active_tab().path.clone();
            self.panes.push(FilePane::new(path));
        }
        self.active_pane = self.panes.len() - 1;
        self.set_info(crate::tf!("Pane {} added", self.active_pane + 1));
    }

    pub(crate) fn remove_pane(&mut self) {
        if self.panes.len() <= 1 {
            self.set_alert(crate::tr("At least one pane must remain").to_string());
            return;
        }
        let index = self.active_pane;
        self.panes.remove(index);
        self.active_pane = self.active_pane.min(self.panes.len() - 1);
        self.set_info(crate::tf!("Pane removed; {} panes remain", self.panes.len()));
    }

    /// Add a directory to favorites (used by the tab context menu "Add to favorites").
    pub(crate) fn add_favorite_path(&mut self, path: PathBuf) {
        let name = title_of(&path);
        if name.is_empty() || path.parent().is_none() {
            self.set_alert(crate::tr("The root directory cannot be added to favorites").to_string());
            return;
        }
        if self.favorites.iter().any(|(_, favorite)| *favorite == path) {
            self.set_alert(crate::tr("This folder is already in favorites").to_string());
            return;
        }
        self.favorites.push((name, path));
        self.set_info(crate::tr("Added to favorites").to_string());
        self.persist_config();
    }

    /// Remove a directory from favorites (used by the favorite item context menu "Remove").
    pub(crate) fn remove_favorite_path(&mut self, path: &Path) {
        let before = self.favorites.len();
        self.favorites.retain(|(_, favorite)| favorite != path);
        if self.favorites.len() != before {
            self.set_info(crate::tf!("Removed from favorites: {}", path.file_name().unwrap_or_default().to_string_lossy()));
            self.persist_config();
        }
    }

    /// Move a favorite to a new position. `insert_at` is the target slot in the original list,
    /// i.e. the item currently at that index ends up after the moved one. No-op returns false.
    pub(crate) fn reorder_favorite(
        favorites: &mut Vec<(String, PathBuf)>,
        from: usize,
        insert_at: usize,
    ) -> bool {
        if from >= favorites.len()
            || insert_at > favorites.len()
            || from == insert_at
            || from + 1 == insert_at
        {
            return false;
        }
        let item = favorites.remove(from);
        let target = if from < insert_at {
            insert_at - 1
        } else {
            insert_at
        };
        favorites.insert(target, item);
        true
    }

    /// Current window geometry for writing config; returns `None` until the position is available.
    pub(crate) fn window_state(&self) -> Option<WindowState> {
        Some(WindowState {
            pos: self.window_pos?,
            inner_size: self.window_inner_size?,
            maximized: self.window_maximized,
        })
    }

    /// Record window position and size every frame. Skip when minimized (some platforms report 0);
    /// when maximized, record only "maximized" and keep the previous normal size so unmaximizing restores it.
    ///
    /// Take the size from `screen_rect()` (egui's own content rect) rather than `viewport.inner_rect`:
    /// the latter sometimes returns sentinel values like 65535 in egui 0.29 on Windows, which would ruin the config.
    /// Also sanity-check all values and keep the last good ones if anything looks wrong.
    pub(crate) fn track_window(&mut self, ctx: &egui::Context) {
        let (outer, maximized, minimized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.outer_rect,
                viewport.maximized.unwrap_or(false),
                viewport.minimized.unwrap_or(false),
            )
        });
        if minimized {
            return;
        }
        if maximized {
            self.window_maximized = true;
            return;
        }
        self.window_maximized = false;
        if let Some(outer) = outer {
            let pos = outer.min;
            if pos.x.is_finite() && pos.y.is_finite() && pos.x.abs() < 20000.0 && pos.y.abs() < 20000.0
            {
                self.window_pos = Some(pos);
            }
        }
        let size = ctx.screen_rect().size();
        if (200.0..=20000.0).contains(&size.x) && (150.0..=20000.0).contains(&size.y) {
            self.window_inner_size = Some(size);
        }
    }

    /// Ask the background thread to enumerate drives. Coalesce requests while one is in flight so a
    /// slow drive cannot pile up work; never call `refresh_drives()` on the UI thread.
    pub(crate) fn request_drive_refresh(&mut self) {
        if !self.drive_refresh_pending && self.drive_req_tx.send(()).is_ok() {
            self.drive_refresh_pending = true;
        }
    }

    /// Pick up a finished drive enumeration without blocking. Called every frame.
    pub(crate) fn poll_drive_refresh(&mut self) {
        if self.drive_refresh_pending {
            if let Ok(drives) = self.drive_result_rx.try_recv() {
                self.drives = drives;
                self.drive_refresh_pending = false;
            }
        }
    }

    /// Write current favorites and pane paths back to config; on failure append a hint to the status bar without interrupting the operation.
    pub(crate) fn persist_config(&mut self) {
        if let Err(error) = write_config(
            &self.favorites,
            self.layout,
            &self.panes,
            self.active_pane,
            self.sidebar_collapsed,
            self.theme,
            self.window_state(),
            self.config_saved.clone(),
        ) {
            let message = crate::tf!("{} (failed to save settings: {})", self.status, error);
            self.set_alert(message);
        }
    }

}

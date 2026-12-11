use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    pub(crate) fn new(
        saved_window: Option<WindowState>,
        theme: Theme,
        system: SystemConfig,
    ) -> Self {
        let (icon_request_tx, icon_request_rx) = mpsc::channel::<(String, PathBuf, bool)>();
        let (icon_result_tx, icon_result_rx) = mpsc::channel::<IconResult>();
        std::thread::spawn(move || {
            for (key, path, large) in icon_request_rx {
                let extracted = if large {
                    windows_icons::large_icon_rgba(&path)
                } else {
                    windows_icons::icon_rgba(&path)
                };
                match extracted {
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
        let (dir_change_tx, dir_change_rx) = mpsc::channel::<PathBuf>();
        std::thread::spawn(move || {
            for () in drive_req_rx {
                let _ = drive_result_tx.send(refresh_drives());
            }
        });
        // Preview content is loaded off the UI thread: Shell thumbnails for large images/videos
        // can block for a while, so opening a preview must not freeze navigation.
        let (preview_req_tx, preview_req_rx) = mpsc::channel::<PathBuf>();
        let (preview_result_tx, preview_result_rx) = mpsc::channel::<(PathBuf, PreviewData)>();
        std::thread::spawn(move || {
            for path in preview_req_rx {
                let data = crate::preview::load(&path);
                let _ = preview_result_tx.send((path, data));
            }
        });
        // Copy / move runs on a single background worker: large files must not freeze the UI.
        // One worker also serializes batches so two drops cannot race into the same destination.
        let (transfer_req_tx, transfer_req_rx) = mpsc::channel::<TransferJob>();
        let (transfer_result_tx, transfer_result_rx) = mpsc::channel::<TransferOutcome>();
        std::thread::spawn(move || {
            for job in transfer_req_rx {
                let (done, failures) =
                    transfer_paths(&job.sources, &job.dest_dir, job.is_move, job.overwrite);
                let _ = transfer_result_tx.send(TransferOutcome {
                    job,
                    done,
                    failures,
                });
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
            dir_change_tx,
            dir_change_rx,
            directory_watches: HashMap::new(),
            pending_dir_changes: HashSet::new(),
            icons: HashMap::new(),
            icon_request_tx,
            icon_result_rx,
            pending_icons: HashSet::new(),
            loaded_real_icons: HashSet::new(),
            preview_icon_requests: HashSet::new(),
            icons_initialized: false,
            path_edit_focused: false,
            path_edit_id: None,
            path_edit_rect: None,
            filter_open: false,
            filter_query: String::new(),
            filter_dir: None,
            filter_focus_pending: false,
            filter_edit_rect: None,
            prev_alnum: [false; 36],
            preview_req_tx,
            preview_result_rx,
            previews: HashMap::new(),
            preview_pending: HashSet::new(),
            preview_textures: HashMap::new(),
            preview_return_pane: None,
            preview_pane: None,
            preview_arrow_held: false,
            prev_space_down: false,
            prev_up_down: false,
            prev_down_down: false,
            prev_return_down: false,
            prev_backspace_down: false,
            prev_tab_down: false,
            prev_page_up_down: false,
            prev_page_down_down: false,
            edge_nav: super::edge_nav::EdgeNavState::default(),
            arrow_repeat: None,
            prev_left_down: false,
            prev_right_down: false,
            seek_repeat: None,
            scroll_to_selected: None,
            page_rows: crate::app::navigation::DEFAULT_PAGE_ROWS,
            file_hover_suppressed: false,
            host_hwnd: None,
            video_player: None,
            video_path: None,
            video_volume: crate::platform::windows_video::system_volume(),
            video_volume_before_mute: crate::platform::windows_video::system_volume(),
            pending_permanent_delete: None,
            pending_transfer: None,
            transfer_req_tx,
            transfer_result_rx,
            active_transfers: Vec::new(),
            transfer_status: None,
            pending_rename: None,
            favorite_rename: None,
            drag_payload: None,
            native_drag_rx: None,
            native_drop_on_self: None,
            favorite_drag_from: None,
            tab_drag: None,
            tab_drop_zones: Vec::new(),
            pane_drop_zones: Vec::new(),
            crumb_menu: None,
            cut_paths: HashSet::new(),
            theme,
            applied_theme: None,
            // If the sidebar was collapsed at last exit (or last toggle), start collapsed;
            // if the Sidebar section or Collapsed key is missing, default to expanded and show drives and favorites directly.
            sidebar_collapsed: load_sidebar_collapsed().unwrap_or(false),
            sidebar_width: load_sidebar_width().unwrap_or(SIDEBAR_DEFAULT_WIDTH),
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
}

use crate::prelude::*;
use crate::*;

impl eframe::App for FileExplorerApp {
    /// Before closing, write favorites, each pane's paths and window position/size back to the config file.
    /// Note: this is not reached when killed by Task Manager (nothing can be done about a forced kill).
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::debug_log!("exit: closing video and saving settings");
        self.close_video();
        if let Err(error) = write_config(
            &self.favorites,
            self.layout,
            &self.panes,
            self.active_pane,
            self.sidebar_collapsed,
            self.sidebar_width,
            self.theme,
            self.window_state(),
            self.config_saved.clone(),
        ) {
            crate::error_log!("exit: could not save settings: {}", error);
        }
    }

    /// Hide the stationary mouse's hover highlight after keyboard navigation, and remove keys
    /// owned by file-list navigation or media seeking before egui's focus pass. Otherwise Arrow
    /// Up/Down, PageUp/PageDown and Tab also move focus through sidebar buttons.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // Pointer movement always re-enables hover; a key press in the same frame wins because it
        // is handled after this reset.
        if crate::app::state::pointer_moved(raw_input) {
            self.file_hover_suppressed = false;
        }
        if !raw_input.focused {
            return;
        }
        let filter_edit_focused = ctx.memory(|mem| mem.focused() == Some(filter_edit_id()));
        let filter_navigation = self.filter_navigation_allowed(filter_edit_focused);
        if self.navigation_blocked(filter_edit_focused) && !filter_navigation {
            return;
        }
        if crate::app::state::key_pressed(raw_input) {
            self.file_hover_suppressed = true;
        }
        let media_seeking = self.video_player.is_some();
        raw_input.events.retain(|event| {
            if filter_navigation {
                // Keep the TextEdit from moving its caret / committing on these keys; the
                // shortcut poller still sees the physical key and moves the file-list selection.
                !crate::app::navigation::is_filter_navigation_key(event)
                    && !(media_seeking && crate::app::seek::is_media_seek_key(event))
            } else {
                !crate::app::navigation::is_file_navigation_key(event)
                    && !(media_seeking && crate::app::seek::is_media_seek_key(event))
            }
        });
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.capture_host_window(frame);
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
        self.poll_previews(ctx);
        self.poll_drive_refresh();
        self.sync_directory_watches(ctx);
        self.poll_directory_changes(ctx);
        self.poll_transfers(ctx);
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
                    crate::debug_log!("sidebar collapsed={}", self.sidebar_collapsed);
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
                // Same action as Space; stays pressed while the preview tab is visible.
                let preview_open = preview_visible(&self.panes);
                if svg_icon_button(ui, &mut self.ui_icons, "preview", preview_open)
                    .on_hover_text(crate::tr("Preview"))
                    .clicked()
                {
                    self.toggle_preview();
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
                    crate::debug_log!("theme switched to {}", theme.config_value());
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

            // The bottom status bar normally shows only warnings / errors (`status_alert`);
            // a background transfer temporarily takes it over for progress and its summary.
            // Still reserve the bottom space before drawing panes; otherwise panes fill "remaining height" and push the feedback out of view.
            egui::TopBottomPanel::bottom("status_bar")
                .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(6.0, 3.0)))
                .show_inside(ui, |ui| {
                    let transfer_line = self.transfer_status.as_ref().and_then(|status| {
                        status
                            .visible_until
                            .map_or(true, |until| Instant::now() < until)
                            .then(|| status.message.clone())
                    });
                    if let Some(message) = transfer_line {
                        ui.label(message);
                    } else if self.status_alert && !self.status.is_empty() {
                        ui.colored_label(egui::Color32::from_rgb(235, 145, 80), &self.status);
                    }
                });

            let available = ui.available_rect_before_wrap();
            ui.with_layout(Layout::left_to_right(egui::Align::TOP), |ui| {
                // Collapsed state keeps only one icon button's width; the sidebar becomes a vertical tool bar.
                // The width is exactly the button side length so the divider lines up with the separator to the
                // right of the "Sidebar toggle" in the top toolbar. When expanded, the divider drag sets the width.
                let sidebar_width = if self.sidebar_collapsed {
                    icon_button_side(ui).min(available.width() * 0.32)
                } else {
                    clamp_sidebar_width(self.sidebar_width, available.width())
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
                // A draggable 6 px strip replaces the plain separator; egui's default Separator also
                // occupies 6 px, so the pane area keeps exactly the same left inset as before.
                let sep = ui.allocate_response(
                    Vec2::new(6.0, available.height()),
                    if self.sidebar_collapsed {
                        egui::Sense::hover()
                    } else {
                        egui::Sense::drag()
                    },
                );
                let resizable = !self.sidebar_collapsed;
                let active = resizable && (sep.hovered() || sep.dragged());
                if active {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                if resizable && sep.dragged() {
                    self.sidebar_width = clamp_sidebar_width(
                        self.sidebar_width + sep.drag_delta().x,
                        available.width(),
                    );
                }
                let stroke = if active {
                    ui.visuals().widgets.hovered.bg_stroke
                } else {
                    ui.visuals().widgets.noninteractive.bg_stroke
                };
                let x = ui.painter().round_to_pixel_center(sep.rect.center().x);
                ui.painter().vline(x, sep.rect.y_range(), stroke);
                // Padding on both sides of the pane area must be symmetric: there is item_spacing to the right of the separator,
                // while between the pane area and the window edge there is only panel padding; filling directly would leave extra
                // blank space on the left, making the left pane look wider and the separator shifted right. Narrow the pane area by the difference.
                let panes = ui.available_rect_before_wrap();
                let left_gap = (panes.left() - sep.rect.center().x).max(0.0);
                let right_gap = (ui.ctx().screen_rect().right() - panes.right()).max(0.0);
                let content_width = (panes.width() - (left_gap - right_gap).max(0.0)).max(1.0);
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

        // Resolve tab reorders / cross-pane moves after every pane has refreshed its drop zones.
        self.finish_tab_drag(ctx);
        // A drag that started in a pane may cross the window boundary this frame. Those pointer events
        // no longer reach egui, so hand off to an OLE drag while the mouse button is still held.
        self.maybe_handoff_native_drag(ctx);
        self.draw_crumb_menu(ctx);
        self.draw_delete_confirm(ctx);
        self.draw_drag_feedback(ctx);
        self.draw_transfer_confirm(ctx);
        self.draw_rename(ctx);
        self.finish_favorite_rename(ctx);
        self.draw_system_config(ctx);
        self.draw_about(ctx);
    }
}

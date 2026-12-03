//! Dialogs: delete confirmation, drag feedback, copy/move confirmation, About and system settings.

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// Confirmation dialog for permanent deletion (matching Windows' "Are you sure you want to permanently delete?" prompt).
    pub(crate) fn draw_delete_confirm(&mut self, ctx: &egui::Context) {
        let Some((paths, describe)) = self.pending_permanent_delete.clone() else {
            return;
        };
        let keyboard = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Y),
                input.key_pressed(egui::Key::N) || input.key_pressed(egui::Key::Escape),
            )
        });
        let mut confirmed = keyboard.0;
        let mut cancelled = keyboard.1;
        egui::Window::new(configured_window_title(
            "Confirm deletion",
            "确认删除",
            self.config_current.font_size,
        ))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(crate::tf!("Permanently delete {}?", describe));
                ui.add_space(4.0);
                ui.label(crate::tr("This will not move the item to the Recycle Bin and cannot be undone."));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(crate::tr("Yes (Y)")).clicked() {
                        confirmed = true;
                    }
                    if ui.button(crate::tr("No (N)")).clicked() {
                        cancelled = true;
                    }
                });
            });
        if confirmed {
            let result = windows_fileops::delete(&paths, false);
            match result {
                Ok(()) => self.set_info(crate::tf!("Permanently deleted: {}", describe)),
                Err(error) => self.set_alert(crate::tf!("Delete failed: {}", error)),
            };
            self.pending_permanent_delete = None;
            let tab = self.panes[self.active_pane].active_mut();
            tab.selected.clear();
            tab.selection_anchor = None;
            let _ = tab.reload();
        } else if cancelled {
            self.pending_permanent_delete = None;
            self.set_info(crate::tr("Deletion canceled").to_string());
        }
    }

    /// During a drag, highlight the pane under the cursor and show a small label following the cursor,
    /// making it clear "releasing now will drop into this pane".
    pub(crate) fn draw_drag_feedback(&mut self, ctx: &egui::Context) {
        // If the drop event does not land on a row (e.g. outside the window), clear the floating label as a fallback.
        if self.drag_payload.is_some() && !ctx.input(|input| input.pointer.primary_down()) {
            self.drag_payload = None;
        }
        let pointer = ctx.input(|input| input.pointer.interact_pos());
        let visuals = ctx.style().visuals.clone();
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drag_feedback"));
        let painter = ctx.layer_painter(layer);
        // Only outline drop targets while actually dragging; the hint must disappear after release.
        let target = match (&self.drag_payload, pointer) {
            (Some(payload), Some(pos)) => resolve_drop_target(
                &self.pane_drop_zones,
                pos,
                payload.pane,
                payload,
            ),
            _ => None,
        };
        if let Some(target) = &target {
            painter.rect_stroke(
                target.rect.shrink(1.0),
                2.0,
                egui::Stroke::new(2.0_f32, visuals.selection.bg_fill),
            );
            // Precise targets such as rows/breadcrumbs get an extra faint overlay to distinguish them from "whole pane".
            if target.inner {
                painter.rect_filled(target.rect.shrink(1.0), 2.0, visuals.selection.bg_fill.gamma_multiply(0.22));
            }
        }
        let Some(payload) = &self.drag_payload else {
            return;
        };
        let Some(pos) = pointer else { return };
        // Append the target directory name to the label for precise targets, so the destination is clear before releasing.
        let label = match &target {
            Some(target) if target.inner => format!(
                "{} → {}",
                payload.label,
                path_display_name(&target.path)
            ),
            _ => payload.label.clone(),
        };
        let font = egui::FontId::proportional(13.0);
        let color = visuals.strong_text_color();
        let galley = painter.layout_no_wrap(label, font, color);
        let rect = egui::Rect::from_min_size(
            pos + Vec2::new(14.0, 12.0),
            galley.size() + Vec2::new(12.0, 8.0),
        );
        painter.rect_filled(rect, 4.0, visuals.window_fill());
        painter.rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, visuals.window_stroke().color));
        painter.galley(rect.min + Vec2::new(6.0, 4.0), galley, color);
    }

    /// Confirmation dialog after a drop, or after a paste that found colliding names.
    /// Enter triggers the safe default (Rename for copies, Move for cut pastes), Esc cancels.
    pub(crate) fn draw_transfer_confirm(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_transfer.clone() else {
            return;
        };
        let (enter, escape) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Escape),
            )
        });
        let is_paste = pending.kind != TransferKind::Drop;
        let paste_move = pending.kind == TransferKind::PasteMove;
        // Collisions only change the Copy choice: offer Overwrite / Rename instead of silently
        // auto-renaming. Rename stays the default (Enter), so a stray Enter can never overwrite.
        let conflicts = conflicting_names(&pending.sources, &pending.dest_dir, paste_move);
        let has_conflict = !conflicts.is_empty();
        // (is_move, overwrite): Copy / Rename = (false, false), Move = (true, false),
        // Overwrite = (false, true). None = not decided yet.
        let default_action = if paste_move { (true, false) } else { (false, false) };
        let mut action: Option<(bool, bool)> = if enter { Some(default_action) } else { None };
        let mut cancelled = escape;
        let title = if is_paste {
            configured_window_title("Paste", "粘贴", self.config_current.font_size)
        } else {
            configured_window_title("Drag and drop", "拖拽操作", self.config_current.font_size)
        };
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                if is_paste {
                    let question = if paste_move {
                        crate::tf!("Move {} into the folder below?", pending.describe)
                    } else {
                        crate::tf!("Paste {} into the folder below?", pending.describe)
                    };
                    ui.label(question);
                } else {
                    ui.label(crate::tf!("Move or copy {} into the folder below?", pending.describe));
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(crate::tf!("Destination: {}", pending.dest_dir.display()))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
                if has_conflict {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(crate::tf!(
                            "Name conflict: {}",
                            conflicts.join(", ")
                        ))
                        .color(ui.visuals().warn_fg_color),
                    );
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    // Default button: filled with the selection color, triggered by Enter.
                    let fill = ui.visuals().selection.bg_fill;
                    let text_color = ui.visuals().selection.stroke.color;
                    let default_button = |ui: &mut egui::Ui, label: &str| -> bool {
                        ui.add(
                            egui::Button::new(egui::RichText::new(label).color(text_color))
                                .fill(fill),
                        )
                        .on_hover_text(crate::tr("Enter"))
                        .clicked()
                    };
                    if has_conflict {
                        if paste_move {
                            // Moving cannot overwrite (`transfer_paths` ignores it for moves),
                            // so renaming is the only safe default here.
                            if default_button(ui, crate::tr("Move")) {
                                action = Some((true, false));
                            }
                        } else {
                            // Renaming keeps the old "… - copy" behaviour and is the safe default.
                            if default_button(ui, crate::tr("Rename")) {
                                action = Some((false, false));
                            }
                            if ui.button(crate::tr("Overwrite")).clicked() {
                                action = Some((false, true));
                            }
                        }
                        if pending.kind == TransferKind::Drop
                            && ui.button(crate::tr("Move")).clicked()
                        {
                            action = Some((true, false));
                        }
                    } else {
                        let (label, choice) = match pending.kind {
                            TransferKind::Drop => (crate::tr("Copy"), (false, false)),
                            TransferKind::PasteCopy => (crate::tr("Paste"), (false, false)),
                            TransferKind::PasteMove => (crate::tr("Move"), (true, false)),
                        };
                        if default_button(ui, label) {
                            action = Some(choice);
                        }
                        if pending.kind == TransferKind::Drop
                            && ui.button(crate::tr("Move")).clicked()
                        {
                            action = Some((true, false));
                        }
                    }
                    if ui.button(crate::tr("Cancel")).clicked() {
                        cancelled = true;
                    }
                });
            });
        if let Some((is_move, overwrite)) = action {
            let (done, failures) =
                transfer_paths(&pending.sources, &pending.dest_dir, is_move, overwrite);
            let verb = if is_move {
                crate::tr("Move")
            } else if is_paste {
                crate::tr("Paste")
            } else {
                crate::tr("Copy")
            };
            let mut message = if is_paste {
                crate::tf!("{} {} items", verb, done)
            } else {
                crate::tf!("{} {} items to {}", verb, done, pending.dest_dir.display())
            };
            if !failures.is_empty() {
                message.push_str(&crate::tf!(", {} failed ({})", failures.len(),
                    failures[0]));
            }
            if failures.is_empty() {
                self.set_info(message);
            } else {
                self.set_alert(message);
            }
            if is_paste {
                // Same as the direct-paste path: drop the local cut mark, and release the
                // system clipboard only after a move succeeded.
                self.cut_paths.clear();
                if is_move && failures.is_empty() {
                    windows_fileops::clear_clipboard();
                }
            }
            // Always refresh the target directory; when moving, refresh the source directory too.
            let mut affected: Vec<PathBuf> = vec![pending.dest_dir.clone()];
            if is_move {
                affected.extend(
                    pending
                        .sources
                        .iter()
                        .filter_map(|path| path.parent().map(Path::to_path_buf)),
                );
            }
            for pane in &mut self.panes {
                let path = pane.active_tab().path.clone();
                if affected.contains(&path) {
                    let _ = pane.active_mut().reload();
                }
            }
            self.pending_transfer = None;
        } else if cancelled {
            self.pending_transfer = None;
            if is_paste {
                self.set_info(crate::tr("Paste canceled").to_string());
            } else {
                self.set_info(crate::tr("Drag canceled").to_string());
            }
        }
    }

    /// Finish an in-place rename. The editor itself is drawn over the selected row in
    /// `draw_file_rows`; this only handles Enter/Esc/the row's close button and validation.
    /// Validation keeps the editor open on error so the name can be corrected in place.
    pub(crate) fn draw_rename(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_rename.clone() else {
            return;
        };
        let (enter, escape) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Escape),
            )
        });
        if escape || pending.cancel_requested {
            self.pending_rename = None;
            return;
        }
        if !enter {
            return;
        }

        let name = pending.name.clone();
        let trimmed = name.trim();
        let error = if trimmed.is_empty() {
            Some(crate::tr("Enter a name").to_string())
        } else if matches!(trimmed, "." | "..")
            || trimmed.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        {
            Some(crate::tr("Name contains invalid characters").to_string())
        } else if trimmed
            == pending
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .as_ref()
        {
            // Typed back the original name: nothing to do.
            None
        } else {
            let destination = pending
                .path
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .join(trimmed);
            if destination.exists() {
                Some(crate::tr("An item with that name already exists").to_string())
            } else {
                match fs::rename(&pending.path, &destination) {
                    Ok(()) => {
                        self.after_rename(&pending.path, &destination, pending.pane, trimmed);
                        None
                    }
                    Err(error) => Some(crate::tf!("Rename failed: {}", error)),
                }
            }
        };
        match error {
            Some(error) => {
                self.set_alert(error.clone());
                if let Some(state) = self.pending_rename.as_mut() {
                    state.name = name;
                    state.error = Some(error);
                    state.focus_pending = true;
                }
            }
            None => {
                self.pending_rename = None;
                self.set_info(crate::tf!("Renamed to {}", name));
            }
        }
    }

    /// Keep tabs, favorites and cut marks pointing at the renamed path, then refresh affected views.
    fn after_rename(&mut self, old: &Path, new: &Path, pane: usize, name: &str) {
        let replace = |path: &Path| -> PathBuf {
            if path == old {
                new.to_path_buf()
            } else if let Ok(relative) = path.strip_prefix(old) {
                new.join(relative)
            } else {
                path.to_path_buf()
            }
        };
        let old_parent = old.parent().unwrap_or_else(|| Path::new(""));
        for file_pane in &mut self.panes {
            for tab in &mut file_pane.tabs {
                if tab.source != TabSource::Directory {
                    continue;
                }
                // Refresh the folder that listed the renamed item (its parent), every tab that
                // had the renamed folder itself open, and every tab inside that folder.
                let shows_item = tab.path == old || tab.path.starts_with(old);
                let shows_parent = tab.path == old_parent;
                if !shows_item && !shows_parent {
                    continue;
                }
                if shows_item {
                    tab.path = replace(&tab.path);
                    tab.path_input = tab.path.to_string_lossy().into_owned();
                    tab.title = title_of(&tab.path);
                    for entry in &mut tab.history {
                        *entry = replace(entry);
                    }
                }
                let _ = tab.reload();
            }
        }
        for (_, path) in &mut self.favorites {
            *path = replace(path);
        }
        let renamed_cuts: Vec<PathBuf> = self
            .cut_paths
            .iter()
            .map(|path| replace(path))
            .collect();
        self.cut_paths = renamed_cuts.into_iter().collect();
        // Restore the selection on the renamed item instead of leaving the list unselected.
        let tab = self.panes[pane].active_mut();
        let selected = tab
            .entries
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.name == name)
            .map(|(index, _)| index);
        tab.selected.clear();
        tab.selection_anchor = selected;
        if let Some(index) = selected {
            tab.selected.insert(index);
        }
        self.persist_config();
    }

    /// About window: shows version, build info, tech stack and license.
    /// Close via the title bar X / Esc / the Close button; the two centered windows are mutually exclusive.
    pub(crate) fn draw_about(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let mut close = escape;
        // Use a local copy for Window::open to avoid borrowing self mutably for both `&mut self.about_open`
        // and `&mut self.ui_icons` inside the closure; sync back to the fields at the end.
        let mut open = true;
        let _ = egui::Window::new(configured_window_title(
            "About Rufdir",
            "关于 Rufdir",
            self.config_current.font_size,
        ))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size([420.0, 372.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    svg_icon_still(ui, &mut self.ui_icons, "about", 48.0);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("Rufdir").size(24.0).strong());
                        ui.label(
                            egui::RichText::new(format!(
                                "{} {}",
                                crate::tr("Version"),
                                env!("RUFDIR_VERSION")
                            ))
                            .color(ui.visuals().weak_text_color()),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.label(crate::tr("A fast dual-pane file manager for Windows, with multi-tab browsing, drag-and-drop transfers and fully persisted UI state."));
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                egui::Grid::new("about_info_grid")
                    .num_columns(2)
                    .spacing([16.0, 5.0])
                    .show(ui, |ui| {
                        let rows: [(&str, String); 7] = [
                            (crate::tr("Version"), env!("RUFDIR_VERSION").to_string()),
                            (crate::tr("Build date"), "2026-12-02".to_string()),
                            (crate::tr("Platform"), "Windows (x64)".to_string()),
                            (crate::tr("Built with"), "Rust · eframe / egui 0.29.1".to_string()),
                            (
                                crate::tr("UI font"),
                                format!(
                                    "{} · {} px",
                                    font_display_name(&self.config_current.font),
                                    self.config_current.font_size
                                ),
                            ),
                            (crate::tr("License"), "MIT".to_string()),
                            (crate::tr("Copyright"), "© 2026 David Duan".to_string()),
                        ];
                        for (key, value) in rows {
                            ui.label(egui::RichText::new(key).strong());
                            ui.label(value);
                            ui.end_row();
                        }
                    });
                // Bottom button bar: bottom_up keeps the Close button flush with the window bottom.
                ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(crate::tr("Close")).clicked() {
                            close = true;
                        }
                    });
                });
            });
        if close || !open {
            self.about_open = false;
        }
    }

    /// System settings window: draft values -> Apply takes effect immediately without writing to disk / Save applies and writes
    /// / Cancel rolls back to the saved settings. Three buttons at the bottom right.
    pub(crate) fn draw_system_config(&mut self, ctx: &egui::Context) {
        if !self.config_open {
            return;
        }
        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let mut apply = false;
        let mut save = false;
        let mut cancel = escape;
        // Window size follows only the "effective font size", completely decoupled from the draft: dragging the slider and
        // changing the size back and forth leaves the window unchanged; only Apply / Save / Cancel actually change the UI
        // font size, and then the window scales by the same ratio, avoiding clipped content at large sizes.
        let scale = (f32::from(self.config_current.font_size) / f32::from(FONT_SIZE_DEFAULT))
            .clamp(0.9, 2.0);
        egui::Window::new(configured_window_title(
            "System Settings",
            "系统配置",
            self.config_current.font_size,
        ))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            // Explicit fixed size: when the window height is unconstrained, cross-axis centering would stretch the window to
            // nearly full screen height and put the buttons in the middle instead of the bottom right.
            // Do not show the title bar X: closing always goes through Cancel or Esc, keeping one semantic path.
            .fixed_size([460.0 * scale, 400.0 * scale])
            .show(ctx, |ui| {
                // Pin the button bar to the bottom, outside the content scroll: Apply / Save / Cancel stay visible and clickable
                // at any font size and content height.
                // The panel remembers its last height; include the effective font size in its Id so it recalculates
                // for the new glyphs, avoiding a large blank area at the bottom when going from 32px back to 16px.
                let footer_id = egui::Id::new("system_config_footer")
                    .with(self.config_current.font_size);
                egui::TopBottomPanel::bottom(footer_id)
                    .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(0.0, 6.0)))
                    .show_inside(ui, |ui| {
                        // Under right_to_left layout, earlier buttons are placed on the right, so the visual order is still
                        // "Apply / Save / Cancel".
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(crate::tr("Cancel")).clicked() {
                                cancel = true;
                            }
                            if ui.button(crate::tr("Save")).clicked() {
                                save = true;
                            }
                            if ui.button(crate::tr("Apply")).clicked() {
                                apply = true;
                            }
                        });
                    });
                // The upper part scrolls: after applying a larger font size in the window, content that exceeds the fixed
                // size will not clip widgets or cover the buttons. At normal sizes the content fits and
                // no scrollbar appears.
                egui::CentralPanel::default()
                    .frame(egui::Frame::none())
                    .show_inside(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // Control order: Language -> Font / Font size -> Show hidden / system files.
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(crate::tr("Language"))
                                            .strong(),
                                    );
                                    // Options come from the language files discovered at startup:
                                    // dropping a new lang/<code>.json beside the exe adds it here automatically.
                                    egui::ComboBox::from_id_salt("system_language")
                                        .selected_text(self.config_draft.language.label())
                                        .width(140.0)
                                        .show_ui(ui, |ui| {
                                            for (code, label) in language_choices() {
                                                let language = Language::from_config(code)
                                                    .unwrap_or_else(Language::default);
                                                ui.selectable_value(
                                                    &mut self.config_draft.language,
                                                    language,
                                                    label.clone(),
                                                );
                                            }
                                        });
                                });
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(crate::tr("Takes effect on the whole interface after Apply or Save."))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(10.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(crate::tr("Appearance"))
                                        .strong(),
                                );
                                ui.add_space(6.0);
                                let selected_font = font_display_name(&self.config_draft.font);
                                ui.horizontal(|ui| {
                                    ui.label(crate::tr("Font"));
                                    // Options come from a full scan of the system font directory, usually hundreds of entries,
                                    // so the popup list has its own scroll area; full names from the font files are shown.
                                    egui::ComboBox::from_id_salt("system_font")
                                        .selected_text(selected_font)
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            egui::ScrollArea::vertical()
                                                .max_height(260.0)
                                                .auto_shrink([false, false])
                                                .show(ui, |ui| {
                                                    for font in system_fonts() {
                                                        ui.selectable_value(
                                                            &mut self.config_draft.font,
                                                            font.id.clone(),
                                                            font.label.as_str(),
                                                        );
                                                    }
                                                });
                                        });
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(crate::tr("Font size"));
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.config_draft.font_size,
                                            FONT_SIZE_MIN..=FONT_SIZE_MAX,
                                        )
                                        .suffix(" px"),
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(crate::tr("Shows each font's full name from its name table, sorted alphabetically; fonts without a readable name fall back to the file name. Default: Microsoft YaHei on Chinese Windows, Segoe UI otherwise. Takes effect after Apply or Save."))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(12.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(crate::tr("File list"))
                                        .strong(),
                                );
                                ui.add_space(6.0);
                                ui.checkbox(
                                    &mut self.config_draft.show_hidden_system,
                                    crate::tr("Show hidden / system files"),
                                );
                                ui.label(
                                    egui::RichText::new(crate::tr("When enabled, directories with Hidden or System attributes are shown in the file list; when disabled they are filtered out."))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                            });
                    });
            });
        if apply {
            self.apply_system_config(ctx, false);
        } else if save {
            self.apply_system_config(ctx, true);
            self.config_open = false;
        } else if cancel {
            self.cancel_system_config(ctx);
            self.config_open = false;
        }
    }

}

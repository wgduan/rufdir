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
}

impl FileExplorerApp {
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
}

//! Global keyboard shortcuts.

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// Global keyboard actions (same as Windows Explorer):
    /// Delete moves to the Recycle Bin, Shift+Delete deletes permanently,
    /// Ctrl+C copies the selection to the clipboard, Ctrl+V pastes clipboard files into the current folder.
    ///
    /// On Windows, egui treats Shift+Delete as "Cut" (Event::Cut) and swallows the
    /// Delete key event; Ctrl+C / Ctrl+V are also turned into internal events, and modifier state
    /// in Key events is unreliable. So we do not rely on egui events here; we poll the Windows
    /// physical keyboard state directly and detect keys with falling/rising edges.
    pub(crate) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        const VK_SHIFT: i32 = 0x10;
        const VK_CONTROL: i32 = 0x11;
        const VK_DELETE: i32 = 0x2E;
        const VK_C: i32 = 0x43;
        const VK_V: i32 = 0x56;
        const VK_X: i32 = 0x58;
        const VK_A: i32 = 0x41;
        const VK_ESCAPE: i32 = 0x1B;
        const VK_SPACE: i32 = 0x20;
        const VK_F2: i32 = 0x71;
        const VK_MENU: i32 = 0x12; // Alt
        const VK_UP: i32 = 0x26;
        const VK_DOWN: i32 = 0x28;
        const VK_RETURN: i32 = 0x0D;
        const VK_BACK: i32 = 0x08;
        const VK_TAB: i32 = 0x09;
        const VK_PRIOR: i32 = 0x21; // PageUp
        const VK_NEXT: i32 = 0x22; // PageDown

        // Polling needs continuous repaints (eframe repaints only on events by default).
        // 30ms is long enough to cover real key press durations without keeping the CPU busy when idle.
        // No need to detect file shortcuts when the window is unfocused; stop polling to let the program go fully idle;
        // winit automatically triggers a repaint when focus returns.
        if ctx.input(|input| input.focused) || self.video_player.is_some() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }

        // Same as Windows: clicking outside the address bar removes its focus,
        // otherwise egui keeps the text field focused and file shortcuts are blocked forever.
        let (primary_clicked, pointer_pos) = ctx.input(|input| {
            (
                input.pointer.primary_clicked(),
                input.pointer.interact_pos(),
            )
        });
        if primary_clicked {
            // Both the address bar and the quick-filter input may keep egui focus; clicking elsewhere yields.
            let inside_edit = pointer_pos.map_or(false, |pos| {
                self.path_edit_rect
                    .map_or(false, |rect| rect.contains(pos))
                    || self
                        .filter_edit_rect
                        .map_or(false, |rect| rect.contains(pos))
            });
            if !inside_edit {
                ctx.memory_mut(|mem| {
                    if let Some(focused_id) = mem.focused() {
                        mem.surrender_focus(focused_id);
                    }
                });
            }
        }

        // GetAsyncKeyState is global state and must be ignored when the window has no keyboard focus,
        // otherwise pressing shortcuts in another app could delete files in this one by mistake.
        let window_focused = ctx.input(|input| input.focused)
            || crate::platform::windows_video::owns_foreground(self.host_hwnd.unwrap_or(0));
        let down = |vk: i32| window_focused && windows_api::key_down(vk);
        let (egui_shift, cut_event) = ctx.input(|input| {
            (
                input.modifiers.shift,
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Cut)),
            )
        });
        // On Windows, egui treats Shift+Delete as "Cut" and generates Event::Cut,
        // so it is also a reliable signal for Shift+Delete; the three sources are OR'ed. Ctrl+X also
        // generates Event::Cut and must be excluded to avoid being mistaken for Shift+Delete.
        let ctrl_down = down(VK_CONTROL);
        let shift_held = down(VK_SHIFT) || egui_shift || (cut_event && !ctrl_down);
        let delete_down = down(VK_DELETE);
        let ctrl_c_down = ctrl_down && down(VK_C);
        let ctrl_v_down = ctrl_down && down(VK_V);
        let ctrl_x_down = ctrl_down && down(VK_X);
        let ctrl_a_down = ctrl_down && down(VK_A);
        let esc_down = down(VK_ESCAPE);
        let space_down = down(VK_SPACE);
        let f2_down = down(VK_F2);
        let up_down = down(VK_UP);
        let down_down = down(VK_DOWN);
        let return_down = down(VK_RETURN);
        let backspace_down = down(VK_BACK);
        let tab_down = down(VK_TAB);
        let page_up_down = down(VK_PRIOR);
        let page_down_down = down(VK_NEXT);

        let delete_pressed = delete_down && !self.prev_delete_down;
        let copy_pressed = ctrl_c_down && !self.prev_ctrl_c_down;
        let paste_pressed = ctrl_v_down && !self.prev_ctrl_v_down;
        let cut_pressed = ctrl_x_down && !self.prev_ctrl_x_down;
        let select_all_pressed = ctrl_a_down && !self.prev_ctrl_a_down;
        let esc_pressed = esc_down && !self.prev_esc_down;
        let space_pressed = space_down && !self.prev_space_down;
        let f2_pressed = f2_down && !self.prev_f2_down;
        let up_pressed = up_down && !self.prev_up_down;
        let down_pressed = down_down && !self.prev_down_down;
        let return_pressed = return_down && !self.prev_return_down;
        let backspace_pressed = backspace_down && !self.prev_backspace_down;
        let tab_pressed = tab_down && !self.prev_tab_down;
        let page_up_pressed = page_up_down && !self.prev_page_up_down;
        let page_down_pressed = page_down_down && !self.prev_page_down_down;
        self.prev_f2_down = f2_down;
        self.prev_up_down = up_down;
        self.prev_down_down = down_down;
        self.prev_return_down = return_down;
        self.prev_backspace_down = backspace_down;
        self.prev_tab_down = tab_down;
        self.prev_page_up_down = page_up_down;
        self.prev_page_down_down = page_down_down;
        self.prev_delete_down = delete_down;
        self.prev_ctrl_c_down = ctrl_c_down;
        self.prev_ctrl_v_down = ctrl_v_down;
        self.prev_ctrl_x_down = ctrl_x_down;
        self.prev_ctrl_a_down = ctrl_a_down;
        self.prev_esc_down = esc_down;
        self.prev_space_down = space_down;

        // Quick filter: only detect the "just pressed" rising edge of letter / digit keys,
        // polled with GetAsyncKeyState like the other shortcuts.
        let alt_down = down(VK_MENU);
        // While the filter input is focused, file shortcuts yield to text editing (Ctrl+A / Ctrl/C etc.).
        let filter_edit_focused = ctx.memory(|mem| mem.focused() == Some(filter_edit_id()));
        // Text inputs and dialogs own navigation keys; drop any pending arrow repeat there.
        let navigation_blocked = self.navigation_blocked(filter_edit_focused);
        if navigation_blocked {
            self.arrow_repeat = None;
        }
        // Pause QuickLook while Up/Down is held; the release frame loads the final selection once.
        let (arrow_held, resume_preview) = crate::app::navigation::arrow_preview_state(
            up_down,
            down_down,
            navigation_blocked,
            ctrl_down,
            alt_down,
            self.preview_arrow_held,
        );
        self.preview_arrow_held = arrow_held;
        if resume_preview {
            self.sync_preview_with_focus();
        }
        // Tab is repurposed for pane cycling, so keep egui from moving widget focus with the same key.
        if tab_pressed && !navigation_blocked && !ctrl_down && !alt_down && !shift_held {
            crate::app::navigation::consume_tab_focus(ctx);
        }
        let typed = self.poll_filter_keys(&down, shift_held);

        // Esc first closes the filter box and consumes this frame's Esc, so it does not also cancel cut / close a dialog.
        if esc_pressed && self.filter_open {
            self.filter_open = false;
            self.filter_query.clear();
            return;
        }

        // The focus flag is set while drawing (after this), so read the tab's immediate state instead.
        let address_editing = self.panes.iter().any(|pane| pane.active_tab().path_editing);

        // When the address bar starts editing, exit filtering so the two inputs do not steal each other's characters.
        if (self.path_edit_focused || address_editing) && self.filter_open {
            self.filter_open = false;
            self.filter_query.clear();
        }

        // No new filter input while a dialog / confirmation / drag is active.
        let filter_blocked = self.path_edit_focused
            || address_editing
            || self.pending_permanent_delete.is_some()
            || self.pending_transfer.is_some()
            || self.pending_rename.is_some()
            || self.config_open
            || self.about_open
            || self.drag_payload.is_some()
            || self.native_drag_rx.is_some();
        if !filter_blocked && !alt_down && !ctrl_down {
            if let Some(character) = typed {
                if !self.filter_open {
                    self.filter_open = true;
                    self.filter_query.clear();
                    self.filter_query.push(character);
                    self.filter_focus_pending = true;
                } else if !filter_edit_focused {
                    // When the input loses focus (e.g. after clicking the file list), keep appending characters and refocus it.
                    self.filter_query.push(character);
                    self.filter_focus_pending = true;
                }
                // When the input is already focused, let TextEdit handle it to avoid duplicate characters.
            }
        }

        // While the address bar is editing, a confirmation dialog is open, or system settings / About is open,
        // shortcuts do not trigger file operations.
        if navigation_blocked {
            return;
        }

        // QuickLook-style preview: Esc closes it, Space toggles it in the other pane.
        if esc_pressed && self.close_active_preview() {
            return;
        }
        if space_pressed && !ctrl_down && !alt_down && !shift_held && !self.filter_open {
            self.toggle_preview();
            return;
        }

        // During a drag: Esc aborts the drag (no confirmation after release),
        // and all other file shortcuts are ignored to avoid accidental deletes or pastes while dragging files.
        if self.drag_payload.is_some() || self.native_drag_rx.is_some() {
            if esc_pressed {
                self.drag_payload = None;
                self.set_info(crate::tr("Drag canceled (Esc)").to_string());
            }
            return;
        }

        // Enter opens the selected row just like a double-click; the edit/dialog cases above yield first.
        if return_pressed && !ctrl_down && !alt_down && !shift_held {
            self.open_selected_item();
            return;
        }

        // Backspace goes one level up in the active file list, like the address bar's up button.
        if backspace_pressed && !ctrl_down && !alt_down && !shift_held {
            self.go_up_active();
            self.arrow_repeat = None;
            return;
        }

        // Tab moves to the next pane and wraps from the last one back to the first.
        if tab_pressed && !ctrl_down && !alt_down && !shift_held {
            self.focus_next_pane();
            self.arrow_repeat = None;
            return;
        }

        // PageUp/PageDown jump one visible page; Shift extends or shrinks the range selection.
        if !ctrl_down && !alt_down && (page_up_pressed || page_down_pressed) {
            self.move_selection_page(if page_up_pressed { -1 } else { 1 }, shift_held);
            self.arrow_repeat = None;
            return;
        }

        // Up/Down move through the active file list; holding the key repeats after a short delay.
        // With Shift they resize the range selection from the current anchor. Ctrl/Alt combinations are left to other shortcuts.
        if ctrl_down || alt_down {
            self.arrow_repeat = None;
        } else {
            let (delta, repeat) = crate::app::navigation::arrow_repeat_step(
                self.arrow_repeat,
                up_down,
                down_down,
                up_pressed,
                down_pressed,
                Instant::now(),
            );
            self.arrow_repeat = repeat;
            if let Some(delta) = delta {
                self.move_selection(delta, shift_held);
                return;
            }
        }

        // F2 renames the single selected file/folder (same as Explorer); drives cannot be renamed.
        if f2_pressed {
            let pane = self.active_pane;
            let tab = self.panes[pane].active_tab();
            let target = if tab.selected.len() == 1 {
                tab.selected
                    .iter()
                    .next()
                    .and_then(|&index| tab.entries.get(index))
                    .filter(|entry| entry.path.parent().is_some())
                    .map(|entry| (entry.path.clone(), entry.name.clone()))
            } else {
                None
            };
            if let Some((path, name)) = target {
                self.pending_rename = Some(PendingRename {
                    path,
                    name,
                    error: None,
                    pane,
                    focus_pending: true,
                    cancel_requested: false,
                });
                self.filter_open = false;
                self.filter_query.clear();
            } else {
                self.set_alert(
                    crate::tr("Select one file or folder to rename")
                        .to_string(),
                );
            }
        }

        if select_all_pressed {
            // Ctrl+A selects only currently visible items, otherwise filtering would also select hidden files.
            let filtering = self.filter_open;
            let query = if filtering {
                self.filter_query.to_lowercase()
            } else {
                String::new()
            };
            let tab = self.panes[self.active_pane].active_mut();
            let count = tab.entries.len();
            tab.selected.clear();
            for (index, entry) in tab.entries.iter().enumerate() {
                if !filtering
                    || crate::filter_matches(&crate::filter_search_key(&entry.name), &query)
                {
                    tab.selected.insert(index);
                }
            }
            let selected_count = tab.selected.len();
            tab.selection_anchor = if count > 0 { Some(0) } else { None };
            self.set_info(crate::tf!("{} items selected", selected_count));
        }

        // All selected items in the current pane (multi-select): (path, name), ordered by index.
        let selected: Vec<(PathBuf, String)> = {
            // Selected items hidden by the filter do not take part in copy / cut / delete / open,
            // avoiding "only 3 visible but 30 operated on" surprises.
            let filtering = self.filter_open;
            let query = if filtering {
                self.filter_query.to_lowercase()
            } else {
                String::new()
            };
            let tab = self.panes[self.active_pane].active_tab();
            tab.selected
                .iter()
                .filter_map(|&index| tab.entries.get(index))
                .filter(|entry| {
                    !filtering
                        || crate::filter_matches(&crate::filter_search_key(&entry.name), &query)
                })
                .map(|entry| (entry.path.clone(), entry.name.clone()))
                .collect()
        };
        let selected_paths: Vec<PathBuf> =
            selected.iter().map(|(path, _)| path.clone()).collect();
        let selected_summary = selection_summary(&selected);

        // Same as Windows: Esc cancels the cut mark and releases the clipboard.
        if esc_pressed && !self.cut_paths.is_empty() {
            self.cut_paths.clear();
            windows_fileops::clear_clipboard();
            self.set_info(crate::tr("Cut canceled").to_string());
        }

        if cut_pressed {
            if selected_paths.is_empty() {
                self.set_alert(crate::tr("Select files or folders to cut first").to_string());
            } else {
                match windows_fileops::copy_to_clipboard(&selected_paths, true) {
                    Ok(()) => {
                        self.cut_paths.clear();
                        self.cut_paths.extend(selected_paths.iter().cloned());
                        self.set_info(crate::tf!("Cut: {}", selected_summary));
                    }
                    Err(error) => self.set_alert(crate::tf!("Cut failed: {}", error)),
                }
            }
        }
        if copy_pressed {
            // A new copy operation overwrites the cut mark.
            self.cut_paths.clear();
            if selected_paths.is_empty() {
                self.set_alert(crate::tr("Select files or folders to copy first").to_string());
            } else {
                match windows_fileops::copy_to_clipboard(&selected_paths, false) {
                    Ok(()) => self.set_info(crate::tf!("Copied: {}", selected_summary)),
                    Err(error) => self.set_alert(crate::tf!("Copy failed: {}", error)),
                }
            }
        }
        if paste_pressed && self.panes[self.active_pane].active_tab().source == TabSource::Drives {
            self.set_alert(crate::tr("Cannot paste into the drive list; open a drive first").to_string());
        } else if paste_pressed {
            let files = windows_fileops::clipboard_files();
            // When the clipboard declares MOVE, perform a cut move (the source is removed),
            // so files cut with Ctrl+X in Explorer are also moved when pasted here.
            let is_move = windows_fileops::clipboard_is_move();
            if files.is_empty() {
                self.set_alert(crate::tr("No files to paste in the clipboard").to_string());
                self.cut_paths.clear();
            } else {
                let dest_dir = self.panes[self.active_pane].active_tab().path.clone();
                // Only interrupt with a dialog when a name actually collides: an ordinary paste
                // stays a single keystroke, just like Explorer. The drop confirmation is reused
                // so Rename / Overwrite behave identically for both gestures.
                let conflicts = conflicting_names(&files, &dest_dir, is_move);
                if !conflicts.is_empty() {
                    let describe = if files.len() == 1 {
                        crate::tf!("\"{}\"", path_display_name(&files[0]))
                    } else {
                        crate::tf!("these {} items", files.len())
                    };
                    self.set_info(crate::tf!(
                        "Pasting into {}: resolve name conflicts",
                        dest_dir.display()
                    ));
                    self.pending_transfer = Some(PendingTransfer {
                        sources: files,
                        dest_dir,
                        describe,
                        // A cut paste has no Overwrite mode: `transfer_paths` only honours
                        // overwrite for copies, so it offers Rename / Cancel instead.
                        kind: if is_move {
                            TransferKind::PasteMove
                        } else {
                            TransferKind::PasteCopy
                        },
                    });
                    self.filter_open = false;
                    self.filter_query.clear();
                    // Keep the cut mark and clipboard until a choice is made, so Cancel is harmless.
                    return;
                }
                let (done, failures) = transfer_paths(&files, &dest_dir, is_move, false);
                let verb = if is_move { crate::tr("Move") } else { crate::tr("Paste") };
                let mut message = crate::tf!("{} {} items", verb, done);
                if !failures.is_empty() {
                    message.push_str(&crate::tf!(", {} failed", failures.len()));
                }
                if is_move && failures.is_empty() {
                    // Same as Windows: one cut can be pasted only once; the clipboard is cleared afterwards.
                    windows_fileops::clear_clipboard();
                }
                if failures.is_empty() {
                    self.set_info(message);
                } else {
                    self.set_alert(message);
                }
                self.cut_paths.clear();
                // Refresh panes whose content changed: always the target directory, and the source too when cutting.
                let mut affected: Vec<PathBuf> = if is_move {
                    files
                        .iter()
                        .filter_map(|path| path.parent().map(Path::to_path_buf))
                        .collect()
                } else {
                    Vec::new()
                };
                affected.push(dest_dir);
                for pane in &mut self.panes {
                    let path = pane.active_tab().path.clone();
                    if affected.contains(&path) {
                        let _ = pane.active_mut().reload();
                    }
                }
            }
        }
        if delete_pressed && self.panes[self.active_pane].active_tab().source == TabSource::Drives {
            // "Items" in the drives list are drive letters and must not go through delete logic.
            self.set_alert(crate::tr("Drives cannot be deleted").to_string());
        } else if delete_pressed {
            if selected_paths.is_empty() {
                self.set_alert(crate::tr("Select files or folders to delete first").to_string());
            } else if shift_held {
                // Same as Windows: permanent deletion needs confirmation. Use our own confirmation dialog,
                // not a system Shell dialog, so there is always visible feedback.
                let describe = if selected.len() == 1 {
                    crate::tf!("\"{}\"", selected[0].1)
                } else {
                    crate::tf!("these {} items", selected.len())
                };
                self.set_alert(crate::tf!("Confirm permanent deletion: {}", describe));
                self.pending_permanent_delete = Some((selected_paths.clone(), describe));
            } else {
                let result = windows_fileops::delete(&selected_paths, true);
                match result {
                    Ok(()) => self.set_info(crate::tf!("Moved to Recycle Bin: {}", selected_summary)),
                    Err(error) => self.set_alert(crate::tf!("Delete failed: {}", error)),
                };
                let tab = self.panes[self.active_pane].active_mut();
                tab.selected.clear();
                tab.selection_anchor = None;
                let _ = tab.reload();
            }
        }
    }

}

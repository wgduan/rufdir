//! Windows shell drag-and-drop integration: external drops into a pane, and handing an in-app
//! drag over to a native OLE drag when the pointer leaves the window.

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// Physical cursor converted to egui points of the main viewport.
    fn cursor_points(ctx: &egui::Context) -> Option<egui::Pos2> {
        let (x, y) = windows_api::cursor_position()?;
        let inner = ctx.input(|input| input.viewport().inner_rect)?;
        let scale = ctx.input(|input| input.pixels_per_point());
        Some(egui::pos2(x / scale - inner.min.x, y / scale - inner.min.y))
    }

    /// Accept files dropped from Explorer / the desktop: resolve the pane (or folder row) under the
    /// cursor and reuse the same Copy / Move confirmation as in-app drags.
    pub(crate) fn handle_external_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx
            .input(|input| input.raw.dropped_files.iter().filter_map(|file| file.path.clone()).collect());
        let native_drag_active = self.native_drag_rx.is_some();
        if dropped.is_empty()
            || self.pending_transfer.is_some()
            || self.pending_rename.is_some()
            || self.pending_permanent_delete.is_some()
            || self.config_open
            || self.about_open
        {
            return;
        }

        // winit only reports the dropped paths, not the drop point; read the physical cursor now.
        let pos = Self::cursor_points(ctx).or_else(|| ctx.input(|input| input.pointer.interact_pos()));
        // Our own OLE drag dropping back onto Rufdir: remember it and let `poll_native_drag`
        // open the transfer dialog after the drag finishes (the target did not copy anything).
        if native_drag_active {
            if let Some(pos) = pos {
                self.native_drop_on_self = Some((dropped, pos));
            }
            return;
        }
        let payload = DragPayload {
            paths: dropped.clone(),
            label: String::new(),
            // No source pane: every pane, including the current one, is a valid target.
            pane: usize::MAX,
        };
        let target = pos.and_then(|pos| {
            resolve_drop_target(&self.pane_drop_zones, pos, usize::MAX, &payload)
        });
        let Some(target) = target else {
            self.set_alert(crate::tr("Drop onto a file list to copy or move", "请拖到文件列表中以复制或移动").to_string());
            return;
        };
        let describe = if dropped.len() == 1 {
            format!("“{}”", path_display_name(&dropped[0]))
        } else {
            crate::tf!("these {} items", "这 {} 个项目", dropped.len())
        };
        self.set_info(crate::tf!("Dropping into {}: choose copy or move", "拖拽到 {}：请选择复制还是移动", target.path.display()));
        self.pending_transfer = Some(PendingTransfer {
            sources: dropped,
            dest_dir: target.path,
            describe,
        });
    }

    /// When an in-app drag leaves the window while the button is still held, hand it to the OS as a
    /// native OLE drag so Explorer / the desktop become valid drop targets.
    pub(crate) fn maybe_handoff_native_drag(&mut self, ctx: &egui::Context) {
        if self.native_drag_rx.is_some() || self.drag_payload.is_none() {
            return;
        }
        if !windows_api::mouse_left_down() {
            return;
        }
        // A foreign window may overlap Rufdir, so the cursor can still be inside our rectangle
        // while Explorer is already receiving the mouse. Check the actual window under the cursor
        // first; fall back to the rectangle test for a drag that leaves the window into empty space.
        let outside = windows_api::cursor_over_foreign_window()
            || match Self::cursor_points(ctx) {
                Some(pos) => !ctx.screen_rect().contains(pos),
                None => false,
            };
        if !outside {
            return;
        }
        let payload = self.drag_payload.take().expect("checked above");
        self.native_drag_rx = Some(windows_dragdrop::start_native_drag(payload.paths));
        self.set_info(crate::tr("Dragging files to the system file manager", "正在向系统文件管理器拖放文件").to_string());
    }

    /// Pick up the result of a native drag. On MOVE the source files were already copied by the
    /// drop target, so this app deletes the originals (standard OLE move semantics).
    pub(crate) fn poll_native_drag(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.native_drag_rx else {
            return;
        };
        let outcome = match rx.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.native_drag_rx = None;
                return;
            }
        };
        self.native_drag_rx = None;
        // The button was released outside the window, so winit never delivers MouseInput(Released)
        // to egui. Synthesize one to avoid a permanently "held" primary button after the drag.
        let release_pos = ctx
            .input(|input| input.pointer.latest_pos())
            .unwrap_or_else(|| ctx.screen_rect().center());
        ctx.input_mut(|input| {
            input.events.push(egui::Event::PointerButton {
                pos: release_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
        });

        if let Some((paths, pos)) = self.native_drop_on_self.take() {
            let payload = DragPayload {
                paths: paths.clone(),
                label: String::new(),
                pane: usize::MAX,
            };
            if let Some(target) =
                resolve_drop_target(&self.pane_drop_zones, pos, usize::MAX, &payload)
            {
                let describe = if paths.len() == 1 {
                    format!("“{}”", path_display_name(&paths[0]))
                } else {
                    crate::tf!("these {} items", "这 {} 个项目", paths.len())
                };
                self.set_info(crate::tf!("Dropping into {}: choose copy or move", "拖拽到 {}：请选择复制还是移动", target.path.display()));
                self.pending_transfer = Some(PendingTransfer {
                    sources: paths,
                    dest_dir: target.path,
                    describe,
                });
            }
            return;
        }

        if let Some(error) = outcome.error {
            self.set_alert(crate::tf!("Drag and drop failed: {}", "拖放失败：{}", error));
            return;
        }
        if outcome.effect == windows_dragdrop::DROPEFFECT_NONE {
            self.set_info(crate::tr("Drag canceled", "已取消拖拽").to_string());
            return;
        }
        let is_move = outcome.effect == windows_dragdrop::DROPEFFECT_MOVE;
        if is_move {
            if let Err(error) = windows_fileops::delete(&outcome.paths, false) {
                self.set_alert(crate::tf!("Files were copied but the originals could not be removed: {}", "文件已复制，但无法删除原文件：{}", error));
            } else {
                let mut affected: Vec<PathBuf> = outcome
                    .paths
                    .iter()
                    .filter_map(|path| path.parent().map(Path::to_path_buf))
                    .collect();
                affected.sort();
                affected.dedup();
                for pane in &mut self.panes {
                    if affected.contains(&pane.active_tab().path) {
                        let _ = pane.active_mut().reload();
                    }
                }
            }
        }
        let verb = if is_move {
            crate::tr("Moved", "已移动")
        } else {
            crate::tr("Copied", "已复制")
        };
        self.set_info(crate::tf!(
            "{} {} items to the system file manager",
            "已{} {} 个文件到系统文件管理器",
            verb,
            outcome.paths.len()
        ));
    }
}

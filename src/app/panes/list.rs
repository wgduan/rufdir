//! File list: sort header, icon requests, bottom status bar, row drawing and interaction handling.

use super::FileListOutcome;
use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// Draw the sort header. The caller invokes this inside the pane's horizontal scroll area so the
    /// header columns scroll in sync with the file rows; it sits outside the vertical scroll area so
    /// the header stays pinned when scrolling down. Returns the clicked column (sorting is applied by
    /// the caller after the scroll closures end, to avoid borrowing `self` mutably inside them).
    pub(crate) fn draw_sort_header(
        &self,
        pane_index: usize,
        ui: &mut egui::Ui,
    ) -> Option<SortColumn> {
        let mut sort_column = None;
        let header_height = ui.text_style_height(&egui::TextStyle::Button) + 6.0;
        let (name_width, size_width, labels) = {
            let tab = self.panes[pane_index].active_tab();
            let cache = tab.row_cache.as_ref().expect("row cache");
            (
                cache.name_width,
                cache.size_width,
                [
                    tab.sort_label(SortColumn::Name, crate::tr("Name", "名称")),
                    tab.sort_label(SortColumn::Size, crate::tr("Size", "大小")),
                    tab.sort_label(SortColumn::Modified, crate::tr("Modified", "修改时间")),
                ],
            )
        };

        // Draw header labels at the same offsets as the file-row cells: the name column starts
        // after the row's 4 px inset and 20 px icon slot, size/time at the cached column offsets.
        // Using interact + painter instead of Button removes the button background and border.
        let left = ui.available_rect_before_wrap().left();
        let top = ui.cursor().min.y;
        let offsets = [24.0, name_width, name_width + size_width];
        let font = egui::TextStyle::Button.resolve(ui.style());
        for (index, (column, label)) in [SortColumn::Name, SortColumn::Size, SortColumn::Modified]
            .into_iter()
            .zip(labels)
            .enumerate()
        {
            let x = left + offsets[index];
            let width = if index + 1 < offsets.len() {
                offsets[index + 1] - offsets[index]
            } else {
                (ui.available_width() - offsets[index]).max(60.0)
            };
            let rect = egui::Rect::from_min_size(
                egui::pos2(x, top),
                egui::vec2(width.max(20.0), header_height),
            );
            let response = ui.interact(
                rect,
                egui::Id::new(("sort_header", pane_index, index)),
                egui::Sense::click(),
            );
            let color = if response.hovered() {
                ui.visuals().widgets.hovered.text_color()
            } else {
                ui.visuals().widgets.inactive.text_color()
            };
            ui.painter().text(
                egui::pos2(x, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                font.clone(),
                color,
            );
            if response.clicked() {
                sort_column = Some(column);
            }
        }
        ui.add_space(header_height);
        ui.separator();
        sort_column
    }

    pub(crate) fn request_file_icons(&mut self, pane_index: usize) {
        let mut icon_specs = Vec::new();
        {
            let tab = self.panes[pane_index].active_tab();
            let mut seen = HashSet::new();
            for entry in &tab.entries {
                let key = icon_key(entry);
                if seen.insert(key.clone()) {
                    icon_specs.push((key, entry.path.clone()));
                }
            }
        }
        // Real icons are extracted on a background thread; the UI thread only submits requests and never waits on Shell calls.
        // Default icons are already loaded in poll_icons, so directory switches do not stutter.
        for (key, path) in icon_specs {
            if self.loaded_real_icons.contains(&key) || self.pending_icons.contains(&key) {
                continue;
            }
            self.pending_icons.insert(key.clone());
            if self.icon_request_tx.send((key.clone(), path)).is_err() {
                self.pending_icons.remove(&key);
            }
        }
    }

    pub(crate) fn draw_pane_status(
        &mut self,
        pane_index: usize,
        ui: &mut egui::Ui,
        is_active: bool,
    ) {
        // Pane bottom status bar: reserve the bottom space first, then draw the file list. The list is
        // `auto_shrink([false,false])` and would eat all remaining height, pushing the status bar out of view.
        {
            let tab = self.panes[pane_index].active_tab();
            let item_count = tab.entries.len();
            let mut selected_count = 0usize;
            let mut selected_dirs = 0usize;
            let mut selected_bytes = 0u64;
            for &index in &tab.selected {
                let Some(entry) = tab.entries.get(index) else {
                    continue;
                };
                selected_count += 1;
                if entry.is_dir {
                    selected_dirs += 1;
                } else {
                    selected_bytes += entry.size;
                }
            }
            let text = if selected_count == 0 {
                crate::tf!("{item_count} items", "{item_count} 个项目")
            } else if selected_dirs == 0 {
                crate::tf!("{selected_count} items selected · total {} · {item_count} items in all", "已选中 {selected_count} 个项目 · 合计 {} · 共 {item_count} 个项目", format_bytes(selected_bytes))
            } else {
                // Folder sizes are not computed here (a recursive walk would be too expensive); show the item count instead.
                crate::tf!("{selected_count} items selected ({selected_dirs} folders) · files total {} · {item_count} items in all", "已选中 {selected_count} 个项目（含 {selected_dirs} 个文件夹）· 文件合计 {} · 共 {item_count} 个项目", format_bytes(selected_bytes))
            };

            // The quick-filter input appears only in the bottom status bar of the currently active file-list pane.
            let show_filter = is_active && self.filter_open;
            let query = if show_filter {
                self.filter_query.to_lowercase()
            } else {
                String::new()
            };
            let visible_count = if show_filter {
                tab.row_cache.as_ref().map_or(0, |cache| {
                    cache
                        .rows
                        .iter()
                        .filter(|row| crate::filter_matches(&row.search_key, &query))
                        .count()
                })
            } else {
                item_count
            };
            let query_mut = &mut self.filter_query;
            let focus_pending = &mut self.filter_focus_pending;
            let edit_rect = &mut self.filter_edit_rect;
            let mut close_clicked = false;
            egui::TopBottomPanel::bottom(egui::Id::new(("pane_status", pane_index)))
                .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(2.0, 2.0)))
                .show_inside(ui, |ui| {
                    if show_filter {
                        ui.horizontal(|ui| {
                            let response = ui.add_sized(
                                [170.0, 20.0],
                                TextEdit::singleline(query_mut)
                                    .id(filter_edit_id())
                                    .hint_text(crate::tr("Filter files…", "过滤文件…")),
                            );
                            *edit_rect = Some(response.rect);
                            if *focus_pending {
                                response.request_focus();
                                *focus_pending = false;
                            }
                            if ui.small_button("×")
                                .on_hover_text(crate::tr(
                                    "Close filter (Esc)",
                                    "关闭过滤（Esc）",
                                ))
                                .clicked()
                            {
                                close_clicked = true;
                            }
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} / {}",
                                    visible_count, item_count
                                ))
                                .small()
                                .color(ui.visuals().weak_text_color()),
                            );
                        });
                    } else {
                        ui.label(
                            egui::RichText::new(text)
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                });
            if close_clicked {
                self.filter_open = false;
                self.filter_query.clear();
            }
        }
    }

    pub(crate) fn draw_file_rows(
        &mut self,
        pane_index: usize,
        ui: &mut egui::Ui,
        is_active: bool,
        cut_paths: &HashSet<PathBuf>,
        crumb_drops: Vec<(egui::Rect, PathBuf)>,
    ) -> FileListOutcome {
        let mut open_path = None;
        let mut open_file = None;
        let mut context_target = None;
        let mut primary_index = None;
        let mut secondary_index = None;
        let mut clear_selection = false;
        let mut activate = false;
        // Drag: the drag started this frame (source paths + floating label), whether released this frame,
        // and the drop targets available in this pane (whole-pane background + folder-row/breadcrumb level).
        let mut drag_start: Option<(Vec<PathBuf>, String)> = None;
        let mut drag_released = false;
        let mut drop_zone: Option<(egui::Rect, PathBuf)> = None;
        let mut drop_targets: Vec<(egui::Rect, PathBuf)> = crumb_drops;
        // Inline rename editor: the active pane draws a TextEdit over the renamed row's name cell.
        // The edited text and close-button state are collected here (the row loop only has an immutable
        // borrow of `tab`) and written back to `pending_rename` after the scroll closures end.
        let rename_active = is_active
            && self.pending_rename.as_ref().map_or(false, |rename| rename.pane == pane_index);
        let mut rename_edit: Option<String> = None;
        let mut rename_focus_pending = false;
        let mut rename_close_clicked = false;
        // Modifier keys on click: egui's modifier state in events is unreliable on Windows,
        // so read the physical keyboard state directly, consistent with the shortcuts.
        let (ctrl_click, shift_click) = ui.input(|input| {
            (
                input.focused && windows_api::key_down(0x11),
                input.focused && windows_api::key_down(0x10),
            )
        });
        // The layout cache is rebuilt only when directory content or scaling changes; text is no longer measured every frame.
        // Build the cache first: the bottom status bar uses its search keys to count visible rows after filtering.
        {
            let tab = self.panes[pane_index].active_mut();
            tab.ensure_row_cache(ui);
        }
        let mut sort_column = None;
        if rename_active {
            rename_edit = self.pending_rename.as_ref().map(|rename| rename.name.clone());
            rename_focus_pending = self
                .pending_rename
                .as_ref()
                .map_or(false, |rename| rename.focus_pending);
        }
        {
            let tab = self.panes[pane_index].active_tab();
            let icons = &self.icons;
            let cache = tab.row_cache.as_ref().expect("row cache");
            let rows = &cache.rows;
            let name_width = cache.name_width;
            let size_width = cache.size_width;
            let time_width = cache.time_width;

            // Content width may exceed the pane width, carried by the horizontal scrollbar; the pane itself keeps its width.
            let viewport_width = ui.available_width();
            let content_width = (viewport_width).max(
                name_width
                    + size_width
                    + time_width
                    + ui.spacing().item_spacing.x * 2.0
                    + 8.0,
            );

            // This pane's file-list area (excluding header and bottom status bar): used for drop-target hit testing,
            // and also the region highlighted during a drag. The drives list is a virtual view and cannot be a drop target.
            if tab.source == TabSource::Directory {
                drop_zone = Some((ui.available_rect_before_wrap(), tab.path.clone()));
            }

            // The header stays pinned while scrolling down, but must scroll horizontally together with
            // the rows: long file names widen the name column, pushing Size/Modified off-screen. Put the
            // header inside the horizontal scroll area (so its columns track the data), but outside the
            // nested vertical scroll area (so it does not scroll away vertically).
            ScrollArea::horizontal()
                .id_salt(("files_scroll_x", pane_index))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(content_width);
                    sort_column = self.draw_sort_header(pane_index, ui);
                    ScrollArea::vertical()
                        .id_salt(("files_scroll_y", pane_index))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                    ui.set_width(content_width);
                    // Use interact for hit-testing the empty area (it does not participate in layout,
                    // so it will not push the file table down). Registering it first means later file rows
                    // have higher priority, so clicking a file name still hits the file itself.
                    let background = ui.interact(
                        ui.available_rect_before_wrap(),
                        egui::Id::new(("files_background", pane_index)),
                        egui::Sense::click(),
                    );
                    if background.clicked() {
                        // Clicking empty list space clears the selection (same as Windows).
                        clear_selection = true;
                    }
                    if background.secondary_clicked() {
                        clear_selection = true;
                        if let Some(pos) = background.interact_pointer_pos() {
                            context_target = Some((tab.path.clone(), pos, false));
                        }
                    }
                    // Each row paints itself across the full row width: selection/hover fills the whole row,
                    // rather than highlighting only the file-name part (same as Explorer).
                    let row_height = ui.text_style_height(&egui::TextStyle::Button) + 6.0;
                    // Filtering applies only to the active pane; hidden rows take no space and take no part in drawing or interaction.
                    let filter_query = if is_active && self.filter_open {
                        self.filter_query.to_lowercase()
                    } else {
                        String::new()
                    };
                    let mut visible_index = 0usize;
                    for (index, row) in rows.iter().enumerate() {
                        if !crate::filter_matches(&row.search_key, &filter_query) {
                            continue;
                        }
                        let display_index = visible_index;
                        visible_index += 1;
                        let entry = &tab.entries[index];
                        let selected = tab.selected.contains(&index);
                        let (rect, response) = ui.allocate_exact_size(
                            Vec2::new(content_width, row_height),
                            egui::Sense::click_and_drag(),
                        );
                        let visuals = ui.visuals();
                        let background = if selected {
                            visuals.selection.bg_fill
                        } else if response.hovered() {
                            visuals.widgets.hovered.weak_bg_fill
                        } else if display_index % 2 == 1 {
                            visuals.faint_bg_color
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        if background != egui::Color32::TRANSPARENT {
                            ui.painter().rect_filled(rect, 2.0, background);
                        }

                        let text_color = if selected {
                            visuals.selection.stroke.color
                        } else if cut_paths.contains(&entry.path) {
                            // Ghost text for items being cut.
                            mix_color(
                                visuals.widgets.inactive.text_color(),
                                visuals.panel_fill,
                                0.62,
                            )
                        } else {
                            visuals.widgets.inactive.text_color()
                        };
                        let painter = ui.painter();
                        let mut left = rect.left() + 4.0;
                        if let Some(texture) = icons
                            .get(&icon_key(entry))
                            .or_else(|| icons.get("__file__"))
                        {
                            painter.image(
                                texture.id(),
                                egui::Rect::from_min_size(
                                    egui::pos2(left, rect.center().y - 8.0),
                                    Vec2::new(16.0, 16.0),
                                ),
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                egui::Color32::WHITE,
                            );
                            left += 20.0;
                        }
                        // Reuse the cached Galley and only override the text color (selected / cut-ghosted).
                        let draw_cell = |galley: &Arc<egui::Galley>, x: f32| {
                            let pos = egui::Align2::LEFT_CENTER
                                .anchor_size(
                                    egui::pos2(x, rect.center().y),
                                    galley.size(),
                                )
                                .min;
                            painter.galley_with_override_text_color(
                                pos,
                                galley.clone(),
                                text_color,
                            );
                        };
                        // Draw the numeric columns first so the `painter` borrow ends before the
                        // inline editor needs a mutable `ui` below.
                        draw_cell(&row.size, rect.left() + name_width);
                        draw_cell(&row.time, rect.left() + name_width + size_width);

                        let rename_this_row = rename_active
                            && self.pending_rename.as_ref().map_or(false, |rename| {
                                rename.path == entry.path && rename_edit.is_some()
                            });
                        if rename_this_row {
                            // In-place editor: same height as the row, as wide as the file name but
                            // capped so the editor and its close button stay inside the visible list.
                            let close_size = row_height;
                            let gap = 4.0;
                            let edge = 6.0;
                            let visible_right = ui.clip_rect().right();
                            let name_text_width = row.name.rect.width();
                            let max_width = (visible_right - edge - close_size - gap - left).max(48.0);
                            let field_width = (name_text_width + 10.0)
                                .clamp(48.0, max_width.min(name_width - 20.0).max(48.0));
                            let field_rect = egui::Rect::from_min_size(
                                egui::pos2(left, rect.top()),
                                egui::vec2(field_width, row_height),
                            );
                            let close_rect = egui::Rect::from_min_size(
                                egui::pos2(left + field_width + gap, rect.top()),
                                egui::vec2(close_size, row_height),
                            );
                            let mut edit = rename_edit.take().unwrap_or_default();
                            let field = ui.allocate_new_ui(
                                egui::UiBuilder::new().max_rect(field_rect),
                                |ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut edit)
                                            .id(egui::Id::new("rename_field"))
                                            .desired_width(field_width)
                                            .margin(egui::vec2(4.0, 2.0)),
                                    )
                                },
                            ).inner;
                            if rename_focus_pending {
                                field.request_focus();
                                // Preselect the stem so typing replaces the name but keeps the extension.
                                let stem = edit
                                    .rfind('.')
                                    .filter(|&dot| dot > 0)
                                    .unwrap_or(edit.len());
                                let stem_chars = edit[..stem].chars().count();
                                if let Some(mut state) =
                                    egui::text_edit::TextEditState::load(ui.ctx(), field.id)
                                {
                                    state.cursor.set_char_range(Some(
                                        egui::text::CCursorRange::two(
                                            egui::text::CCursor::new(0),
                                            egui::text::CCursor::new(stem_chars),
                                        ),
                                    ));
                                    state.store(ui.ctx(), field.id);
                                }
                                rename_focus_pending = false;
                            }
                            rename_edit = Some(edit);
                            ui.allocate_new_ui(
                                egui::UiBuilder::new().max_rect(close_rect),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(crate::tr("×", "×"))
                                                .frame(false)
                                                .min_size(egui::vec2(close_size, row_height)),
                                        )
                                        .on_hover_text(crate::tr("Cancel rename", "取消重命名"))
                                        .clicked()
                                    {
                                        rename_close_clicked = true;
                                    }
                                },
                            );
                        } else {
                            draw_cell(&row.name, left);
                        }

                        if response.clicked() {
                            primary_index = Some(index);
                            activate = true;
                        }
                        if response.secondary_clicked() {
                            secondary_index = Some(index);
                            activate = true;
                            if let Some(pos) = response.interact_pointer_pos() {
                                context_target = Some((entry.path.clone(), pos, true));
                            }
                        }
                        if response.double_clicked() {
                            activate = true;
                            if entry.is_dir {
                                open_path = Some(entry.path.clone());
                            } else {
                                open_file = Some(entry.path.clone());
                            }
                        }
                        // A folder row is itself a more precise drop target: dropping there puts items into that subdirectory.
                        // While scrolling horizontally, row rects extend beyond the pane's visible area; clip them to the list area first,
                        // otherwise a long-name row would "reach into" the neighbouring pane and steal its drop target.
                        if entry.is_dir && tab.source == TabSource::Directory {
                            let visible = match &drop_zone {
                                Some((list_rect, _)) => rect.intersect(*list_rect),
                                None => rect,
                            };
                            if visible.width() > 0.0 && visible.height() > 0.0 {
                                drop_targets.push((visible, entry.path.clone()));
                            }
                        }
                        // Drag: pressing on an already selected row drags the whole selection,
                        // pressing on an unselected row drags only that item (same as Explorer).
                        if tab.source == TabSource::Directory {
                            if response.drag_started() {
                                activate = true;
                                let paths: Vec<PathBuf> =
                                    if tab.selected.contains(&index) && tab.selected.len() > 1 {
                                        tab.selected
                                            .iter()
                                            .filter_map(|&item| tab.entries.get(item))
                                            .map(|entry| entry.path.clone())
                                            .collect()
                                    } else {
                                        vec![entry.path.clone()]
                                    };
                                let label = if paths.len() > 1 {
                                    crate::tf!("{} items", "{} 个项目", paths.len())
                                } else {
                                    entry.name.clone()
                                };
                                drag_start = Some((paths, label));
                            }
                            if response.dragged() && self.drag_payload.is_some() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            }
                            if response.drag_stopped() {
                                drag_released = true;
                            }
                        }
                    }
                        });
                });
        }

        if rename_active {
            if let Some(rename) = self.pending_rename.as_mut() {
                if let Some(edit) = rename_edit {
                    rename.name = edit;
                }
                rename.focus_pending = rename_focus_pending;
                if rename_close_clicked {
                    rename.cancel_requested = true;
                }
            }
        }

        if let Some(column) = sort_column {
            self.panes[pane_index].active_mut().toggle_sort(column);
        }

        FileListOutcome {
            open_path,
            open_file,
            context_target,
            primary_index,
            secondary_index,
            clear_selection,
            activate,
            drag_start,
            drag_released,
            drop_zone,
            drop_targets,
            ctrl_click,
            shift_click,
        }
    }

    pub(crate) fn apply_file_interactions(
        &mut self,
        pane_index: usize,
        ui: &mut egui::Ui,
        outcome: FileListOutcome,
    ) {
        let FileListOutcome {
            open_path,
            open_file,
            context_target,
            primary_index,
            secondary_index,
            clear_selection,
            activate,
            drag_start,
            drag_released,
            drop_zone,
            drop_targets,
            ctrl_click,
            shift_click,
        } = outcome;
        if activate {
            self.active_pane = pane_index;
        }
        // Refresh this pane's drop targets (so drags from other panes can hit them).
        if self.pane_drop_zones.len() <= pane_index {
            self.pane_drop_zones.resize_with(pane_index + 1, PaneDropZones::default);
        }
        self.pane_drop_zones[pane_index] = PaneDropZones {
            base: drop_zone,
            inner: drop_targets,
        };
        // Discard stale drop targets left by deleted panes, otherwise a vanished region could be hit by mistake.
        self.pane_drop_zones.truncate(self.panes.len());
        if let Some((paths, label)) = drag_start {
            self.drag_payload = Some(DragPayload {
                paths,
                label,
                pane: pane_index,
            });
        }
        if drag_released {
            // Release: take the drag payload and find a drop target (folder row / breadcrumb first, then whole pane).
            if let Some(payload) = self.drag_payload.take() {
                let release = ui.input(|input| input.pointer.interact_pos());
                let target = release.and_then(|pos| {
                    resolve_drop_target(
                        &self.pane_drop_zones,
                        pos,
                        payload.pane,
                        &payload,
                    )
                });
                match target {
                    Some(target) => {
                        let dest_dir = target.path;
                        let describe = if payload.paths.len() == 1 {
                            format!("“{}”", path_display_name(&payload.paths[0]))
                        } else {
                            crate::tf!("these {} items", "这 {} 个项目", payload.paths.len())
                        };
                        self.set_info(crate::tf!("Dropping into {}: choose copy or move", "拖拽到 {}：请选择复制还是移动", dest_dir.display()));
                        self.pending_transfer = Some(PendingTransfer {
                            sources: payload.paths,
                            dest_dir,
                            describe,
                        });
                    }
                    // Dropping on this pane's empty area or an invalid region: treat as cancel, no prompt.
                    None => {
                        self.set_info(crate::tr("Drag canceled", "已取消拖拽").to_string());
                    }
                }
            }
        }
        if clear_selection {
            let tab = self.panes[pane_index].active_mut();
            tab.selected.clear();
            tab.selection_anchor = None;
        }
        if let Some(index) = primary_index {
            let tab = self.panes[pane_index].active_mut();
            if shift_click {
                // Shift+Click: range selection from the anchor to the current item.
                let anchor = tab.selection_anchor.unwrap_or(index);
                let (start, end) = if anchor <= index {
                    (anchor, index)
                } else {
                    (index, anchor)
                };
                tab.selected.clear();
                tab.selected.extend(start..=end);
            } else if ctrl_click {
                // Ctrl+Click: toggle the selected state of that item.
                if !tab.selected.remove(&index) {
                    tab.selected.insert(index);
                }
                tab.selection_anchor = Some(index);
            } else {
                // Ordinary click: select only this item.
                tab.selected.clear();
                tab.selected.insert(index);
                tab.selection_anchor = Some(index);
            }
        }
        if let Some(index) = secondary_index {
            // Right-clicking an unselected item first makes it the only selected one;
            // right-clicking an already selected item keeps the whole multi-selection.
            let tab = self.panes[pane_index].active_mut();
            if !tab.selected.contains(&index) {
                tab.selected.clear();
                tab.selected.insert(index);
                tab.selection_anchor = Some(index);
            }
        }
        if let Some(path) = open_path {
            let result = self.panes[pane_index].active_mut().navigate(path);
            if let Err(error) = result {
                self.set_alert(error.to_string());
            }
        }
        if let Some(path) = open_file {
            match windows_shell::open_with_default(&path) {
                Ok(()) => {
                    self.set_info(crate::tf!("Opened: {}", "已打开：{}", path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()));
                }
                Err(error) => {
                    self.set_alert(crate::tf!("Could not open file: {}", "打开文件失败：{}", error));
                }
            }
        }
        if let Some((path, pos, is_item)) = context_target {
            // Right-click acts on the whole selection (same as Explorer):
            // clicking a selected item → all selected items go into the menu;
            // clicking empty space or an unselected item (which is then singly selected) → only that path.
            let targets: Vec<PathBuf> = {
                let tab = self.panes[pane_index].active_tab();
                let selected: Vec<PathBuf> = if is_item {
                    tab.selected
                        .iter()
                        .filter_map(|&index| tab.entries.get(index))
                        .map(|entry| entry.path.clone())
                        .collect()
                } else {
                    Vec::new()
                };
                if selected.iter().any(|item| item == &path) {
                    selected
                } else {
                    vec![path.clone()]
                }
            };
            match windows_menu::show_multi(ui.ctx(), &targets, pos) {
                Ok(windows_menu::MenuResult::Executed) => {
                    self.set_info(if targets.len() > 1 {
                        crate::tf!("Menu command executed: {} items", "已执行菜单命令：{} 个项目", targets.len())
                    } else {
                        crate::tf!("Menu command executed: {}", "已执行菜单命令：{}", path.file_name().unwrap_or_default().to_string_lossy())
                    });
                    if let Err(error) = self.panes[pane_index].active_mut().reload() {
                        self.set_alert(error.to_string());
                    }
                }
                Ok(windows_menu::MenuResult::Rename(path)) => {
                    self.pending_rename = Some(PendingRename {
                        name: path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        path,
                        error: None,
                        pane: pane_index,
                        focus_pending: true,
                        cancel_requested: false,
                    });
                    // A rename dialog must not compete with the quick filter or other popups.
                    self.filter_open = false;
                    self.filter_query.clear();
                }
                Ok(windows_menu::MenuResult::Dismissed) => {}
                Err(error) => {
                    self.set_alert(crate::tf!("Context menu failed: {}", "右键菜单失败：{}", error));
                }
            }
        }
    }
}

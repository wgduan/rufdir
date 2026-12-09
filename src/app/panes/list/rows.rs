use crate::prelude::*;
use crate::*;
use super::super::FileListOutcome;

/// Highlight area of a row: only the three columns that actually hold data (Name, Size, Modified).
/// Everything to the right of them stays blank, like empty list space.
fn row_data_rect(
    rect: egui::Rect,
    name_width: f32,
    size_width: f32,
    time_width: f32,
) -> egui::Rect {
    let right = (rect.left() + name_width + size_width + time_width).min(rect.right());
    egui::Rect::from_min_max(rect.min, egui::pos2(right, rect.bottom()))
}

impl FileExplorerApp {
    pub(crate) fn draw_file_rows(
        &mut self,
        pane_index: usize,
        ui: &mut egui::Ui,
        is_active: bool,
        cut_paths: &HashSet<PathBuf>,
        crumb_drops: Vec<(egui::Rect, PathBuf)>,
    ) -> FileListOutcome {
        if self.panes[pane_index].active_tab().source == TabSource::Preview {
            self.draw_preview(pane_index, ui);
            return FileListOutcome::default();
        }
        // A keyboard action hides the hover fill under the stationary pointer until the mouse moves.
        let suppress_hover = self.file_hover_suppressed;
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
        // Up/Down keyboard navigation asks the list to reveal the focused row on this frame.
        let scroll_target = match self.scroll_to_selected {
            Some((pane, index)) if pane == pane_index => Some(index),
            _ => None,
        };
        let mut scrolled = false;
        let mut visible_rows = 0usize;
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
            // Rows only occupy the three data columns; the remaining right-hand space is blank
            // list background (and therefore right-clicks there act on the current folder).
            let data_width = name_width + size_width + time_width;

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
                        // A UNC server root has no Shell folder object for a background menu.
                        if tab.source == TabSource::Directory {
                            if let Some(pos) = background.interact_pointer_pos() {
                                context_target = Some((tab.path.clone(), pos, false));
                            }
                        }
                    }
                    // Rows are limited to the three data columns so selection/hover never paints the
                    // empty right-hand space.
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
                            Vec2::new(data_width.min(content_width), row_height),
                            egui::Sense::click_and_drag(),
                        );
                        // PageUp/PageDown jump by the rows actually visible in the active list,
                        // including partially shown rows at the edges of the scroll viewport.
                        let clip = ui.clip_rect();
                        if is_active && rect.top() < clip.bottom() && rect.bottom() > clip.top() {
                            visible_rows += 1;
                        }
                        if scroll_target == Some(index) {
                            ui.scroll_to_rect(rect, None);
                            scrolled = true;
                        }
                        let visuals = ui.visuals();
                        let background = if selected {
                            visuals.selection.bg_fill
                        } else if response.hovered() && !suppress_hover {
                            visuals.widgets.hovered.weak_bg_fill
                        } else if display_index % 2 == 1 {
                            visuals.faint_bg_color
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        if background != egui::Color32::TRANSPARENT {
                            ui.painter().rect_filled(
                                row_data_rect(rect, name_width, size_width, time_width),
                                2.0,
                                background,
                            );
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
                                            egui::Button::new(crate::tr("×"))
                                                .frame(false)
                                                .min_size(egui::vec2(close_size, row_height)),
                                        )
                                        .on_hover_text(crate::tr("Cancel rename"))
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
                                    crate::tf!("{} items", paths.len())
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

        if is_active {
            self.page_rows = visible_rows.max(1);
        }

        if scrolled {
            self.scroll_to_selected = None;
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
}

#[cfg(test)]
mod tests {
    use super::row_data_rect;

    #[test]
    fn row_fill_covers_only_the_three_data_columns() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(500.0, 24.0));
        let filled = row_data_rect(rect, 120.0, 60.0, 140.0);
        assert_eq!(filled.left(), 10.0);
        assert_eq!(filled.right(), 330.0);
        assert_eq!(filled.top(), 20.0);
        assert_eq!(filled.bottom(), 44.0);
    }

    #[test]
    fn row_fill_never_exceeds_the_row_rect() {
        let rect = egui::Rect::from_min_size(egui::pos2(4.0, 8.0), egui::vec2(100.0, 20.0));
        assert_eq!(row_data_rect(rect, 120.0, 60.0, 140.0), rect);
    }
}

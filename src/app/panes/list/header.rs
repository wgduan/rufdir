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
                    tab.sort_label(SortColumn::Name, crate::tr("Name")),
                    tab.sort_label(SortColumn::Size, crate::tr("Size")),
                    tab.sort_label(SortColumn::Modified, crate::tr("Modified")),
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
            if self.icon_request_tx.send((key.clone(), path, false)).is_err() {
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
        if self.panes[pane_index].active_tab().source == TabSource::Preview {
            let tab = self.panes[pane_index].active_tab();
            let size = tab.path.metadata().map(|meta| format_bytes(meta.len())).unwrap_or_default();
            let kind = self
                .previews
                .get(&tab.path)
                .map_or("Loading preview...", |data| data.status_key());
            let text = format!(
                "{} · {} · {} · {}",
                crate::tr("Preview"),
                title_of(&tab.path),
                size,
                crate::tr(kind)
            );
            egui::TopBottomPanel::bottom(egui::Id::new(("pane_status", pane_index)))
                .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(2.0, 2.0)))
                .show_inside(ui, |ui| {
                    ui.label(
                        egui::RichText::new(text)
                            .small()
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            return;
        }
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
                crate::tf!("{} items", item_count)
            } else if selected_dirs == 0 {
                crate::tf!("{} items selected · total {} · {} items in all", selected_count, format_bytes(selected_bytes), item_count)
            } else {
                // Folder sizes are not computed here (a recursive walk would be too expensive); show the item count instead.
                crate::tf!("{} items selected ({} folders) · files total {} · {} items in all", selected_count, selected_dirs, format_bytes(selected_bytes), item_count)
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
                                    .hint_text(crate::tr("Filter files…")),
                            );
                            *edit_rect = Some(response.rect);
                            if *focus_pending {
                                response.request_focus();
                                *focus_pending = false;
                            }
                            if ui.small_button("×")
                                .on_hover_text(crate::tr("Close filter (Esc)"))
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
}

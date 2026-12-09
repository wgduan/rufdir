//! Tab strip: tab switching / closing / creation, drag reordering, and adding to favorites via right-click.

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    pub(crate) fn draw_tab_strip(
        &mut self,
        pane_index: usize,
        ui: &mut egui::Ui,
        pane_rect: egui::Rect,
        faded_tab_colors: Option<(egui::Color32, egui::Color32)>,
        favorite_paths: &[PathBuf],
    ) {
        let mut select_tab = None;
        let mut close_tab: Option<(usize, bool)> = None;
        let mut add_tab = false;
        let mut add_favorite = None;
        let mut activate = false;
        let mut drag_start = None;
        // The whole pane is the coarse target (drop at the end); tab buttons and the empty
        // strip tail are added below and take priority when hit.
        let mut zones = vec![TabDropZone {
            rect: pane_rect,
            pane: pane_index,
            insert: self.panes[pane_index].tabs.len(),
            tail: true,
        }];
        {
            let pane = &self.panes[pane_index];
            // First determine a uniform width cap from the pane's available width and the number of tabs, so later tabs
            // are not squeezed narrower and narrower by the tabs before them.
            let bar_width = ui.available_width();
            let tab_max = tab_width_limit(bar_width, pane.tabs.len());
            ui.horizontal(|ui| {
                for (index, tab) in pane.tabs.iter().enumerate() {
                    // Tabs in non-current panes have a ghosted background to show "unfocused", but text colors are unchanged;
                    // the current pane keeps the full selection highlight.
                    let label = match faded_tab_colors {
                        Some((normal_text, selected_text)) => {
                            let color = if index == pane.active {
                                selected_text
                            } else {
                                normal_text
                            };
                            egui::RichText::new(tab.title.as_str()).color(color)
                        }
                        None => egui::RichText::new(tab.title.as_str()),
                    };
                    let response =
                        tab_label(ui, label, tab.title.as_str(), index == pane.active, tab_max);
                    zones.push(TabDropZone {
                        rect: response.rect,
                        pane: pane_index,
                        insert: index,
                        tail: false,
                    });
                    // Preview tabs are transient and tied to the originating pane's focus.
                    if response.drag_started() && tab.source != TabSource::Preview {
                        drag_start = Some(TabDrag {
                            pane: pane_index,
                            index,
                        });
                        activate = true;
                    }
                    if response.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                    if response.clicked() {
                        select_tab = Some(index);
                        activate = true;
                    }
                    if response.middle_clicked() {
                        close_tab = Some((index, tab.source == TabSource::Preview));
                        activate = true;
                    }
                    // Right-click a tab: add its folder to favorites.
                    // When already in favorites, show a disabled hint to avoid duplicate entries.
                    // The drives list is a virtual view and has no directory to favorite.
                    let is_drives = tab.source == TabSource::Drives;
                    let is_preview = tab.source == TabSource::Preview;
                    let already = is_drives || favorite_paths.iter().any(|item| item == &tab.path);
                    response.context_menu(|ui| {
                        if is_preview {
                            ui.label(crate::tr("Close preview (Esc or middle-click tab)"));
                            return;
                        }
                        let text = if is_drives {
                            crate::tr("The drive list cannot be added to favorites")
                        } else if already {
                            crate::tr("Already in favorites")
                        } else {
                            crate::tr("Add to favorites")
                        };
                        if ui.add_enabled(!already, egui::Button::new(text)).clicked() {
                            add_favorite = Some(tab.path.clone());
                            ui.close_menu();
                        }
                    });
                }
                let blank_height = ui.spacing().interact_size.y;
                let blank_width = ui.available_width().max(24.0);
                let blank = ui
                    .allocate_response(Vec2::new(blank_width, blank_height), egui::Sense::click());
                zones.push(TabDropZone {
                    rect: blank.rect,
                    pane: pane_index,
                    insert: pane.tabs.len(),
                    tail: true,
                });
                if blank.double_clicked() {
                    add_tab = true;
                    activate = true;
                }
                blank
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(crate::tr("Double-click to open a tab"));
            });
        }
        self.tab_drop_zones.retain(|zone| zone.pane != pane_index);
        self.tab_drop_zones.extend(zones);
        if let Some(drag) = drag_start {
            self.tab_drag = Some(drag);
            // A tab drag must not leave a file-transfer payload behind.
            self.drag_payload = None;
        }
        // Preview the insertion slot while a tab is being dragged.
        if self.tab_drag.is_some() {
            if let Some(pos) = ui.input(|input| input.pointer.latest_pos()) {
                if let Some(target) = resolve_tab_drop(&self.tab_drop_zones, pos) {
                    if target.pane == pane_index {
                        let x = ui.painter().round_to_pixel_center(target.line_x);
                        ui.painter().vline(
                            x,
                            target.y_range,
                            egui::Stroke::new(2.0_f32, ui.visuals().selection.stroke.color),
                        );
                    }
                }
            }
        }
        if activate {
            self.active_pane = pane_index;
        }
        if let Some(index) = select_tab {
            self.panes[pane_index].active = index;
        }
        if let Some((index, is_preview)) = close_tab {
            if is_preview {
                self.close_preview_tab(pane_index, index);
            } else {
                self.panes[pane_index].close_tab(index);
            }
        }
        if let Some(path) = add_favorite {
            self.add_favorite_path(path);
        }
        if add_tab {
            self.panes[pane_index].new_tab_like_active();
        }
    }
}

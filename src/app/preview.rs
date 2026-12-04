//! QuickLook-style preview actions and pane rendering.

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// Pick up finished preview loads without blocking the UI thread.
    pub(crate) fn poll_previews(&mut self, ctx: &egui::Context) {
        while let Ok((path, data)) = self.preview_result_rx.try_recv() {
            self.preview_pending.remove(&path);
            self.previews.insert(path, data);
            ctx.request_repaint();
        }
    }

    /// Space: toggle a preview of the first selected file in the other pane.
    pub(crate) fn toggle_preview(&mut self) {
        let source_pane = self.active_pane;
        if self.panes[source_pane].active_tab().source == TabSource::Preview {
            self.close_preview_tab(source_pane, self.panes[source_pane].active);
            return;
        }

        let Some(file) = self.panes[source_pane]
            .active_tab()
            .selected
            .iter()
            .next()
            .and_then(|&index| self.panes[source_pane].active_tab().entries.get(index))
            .filter(|entry| !entry.is_dir)
            .map(|entry| entry.path.clone())
        else {
            return;
        };
        if self.panes.len() < 2 {
            return;
        }
        let target = 1 - source_pane;
        // Space again on the same file closes the preview, matching QuickLook.
        if self.panes[target].active_tab().source == TabSource::Preview
            && self.panes[target].active_tab().path == file
        {
            self.close_preview_tab(target, self.panes[target].active);
            return;
        }

        if !self.previews.contains_key(&file) && self.preview_pending.insert(file.clone()) {
            let _ = self.preview_req_tx.send(file.clone());
            self.previews.insert(file.clone(), PreviewData::Loading);
        }

        // Keep at most one preview per pane so repeated spaces do not pile up tabs.
        let pane = &mut self.panes[target];
        let kept: Vec<Tab> = pane
            .tabs
            .drain(..)
            .filter(|tab| tab.source != TabSource::Preview)
            .collect();
        pane.tabs = kept;
        pane.tabs.push(Tab::preview(file));
        pane.active = pane.tabs.len() - 1;
        self.preview_return_pane = Some(source_pane);
        self.active_pane = target;
    }

    /// Esc while any pane has an active preview: close it and restore the originating pane.
    pub(crate) fn close_active_preview(&mut self) -> bool {
        for pane in 0..self.panes.len() {
            let index = self.panes[pane].active;
            if self.panes[pane]
                .tabs
                .get(index)
                .map_or(false, |tab| tab.source == TabSource::Preview)
            {
                self.close_preview_tab(pane, index);
                return true;
            }
        }
        false
    }

    pub(crate) fn close_preview_tab(&mut self, pane_index: usize, index: usize) {
        if pane_index >= self.panes.len() {
            return;
        }
        let was_active = self.panes[pane_index].active == index;
        self.panes[pane_index].close_tab(index);
        if was_active {
            if let Some(return_pane) = self.preview_return_pane.take() {
                self.active_pane = return_pane.min(self.panes.len() - 1);
            }
        }
    }

    /// Draw the active preview tab's content in place of the file list.
    pub(crate) fn draw_preview(&mut self, pane_index: usize, ui: &mut egui::Ui) {
        let path = self.panes[pane_index].active_tab().path.clone();
        let Some(data) = self.previews.get(&path) else {
            centered_hint(ui, "Loading preview...");
            return;
        };

        match data {
            PreviewData::Loading => centered_hint(ui, "Loading preview..."),
            PreviewData::Unsupported => {
                centered_hint(ui, "No preview available for this file type");
            }
            PreviewData::Text { text, truncated } => {
                ScrollArea::both()
                    .id_salt(("preview_text", pane_index))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(text.as_str()).selectable(true));
                        if *truncated {
                            ui.label(
                                egui::RichText::new(crate::tr("Preview text truncated"))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                    });
            }
            PreviewData::Image { .. } | PreviewData::Video { .. } => {
                if !self.preview_textures.contains_key(&path) {
                    if let Some((rgba, width, height)) = data.image_bytes() {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [width, height],
                            rgba,
                        );
                        let texture = ui.ctx().load_texture(
                            format!("preview://{}", path.to_string_lossy()),
                            image,
                            egui::TextureOptions::default(),
                        );
                        self.preview_textures.insert(path.clone(), texture);
                    }
                }
                if let Some(texture) = self.preview_textures.get(&path) {
                    let max_size = ui.available_size().max(Vec2::new(64.0, 64.0));
                    ScrollArea::both()
                        .id_salt(("preview_image", pane_index))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(egui::Image::new(texture).max_size(max_size));
                            });
                        });
                } else {
                    centered_hint(ui, "No preview available for this file type");
                }
            }
        }
    }
}

fn centered_hint(ui: &mut egui::Ui, key: &str) {
    ui.centered_and_justified(|ui| {
        ui.label(
            egui::RichText::new(crate::tr(key))
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    });
}

//! QuickLook-style preview actions and pane rendering.

use crate::prelude::*;
use crate::*;

/// Active preview tab, if any. Used both by the toolbar state and by the toggle action.
pub(crate) fn active_preview_tab(panes: &[FilePane]) -> Option<(usize, usize)> {
    panes.iter().enumerate().find_map(|(pane_index, pane)| {
        let index = pane.active;
        (pane
            .tabs
            .get(index)
            .map_or(false, |tab| tab.source == TabSource::Preview))
        .then_some((pane_index, index))
    })
}

/// Whether a preview tab is currently visible in any pane; drives the toolbar button state.
pub(crate) fn preview_visible(panes: &[FilePane]) -> bool {
    active_preview_tab(panes).is_some()
}

impl FileExplorerApp {
    /// Pick up finished preview loads without blocking the UI thread.
    pub(crate) fn poll_previews(&mut self, ctx: &egui::Context) {
        while let Ok((path, data)) = self.preview_result_rx.try_recv() {
            self.preview_pending.remove(&path);
            self.previews.insert(path, data);
            ctx.request_repaint();
        }
    }

    /// Space or the toolbar button: close the visible preview, or preview the selected file.
    pub(crate) fn toggle_preview(&mut self) {
        // A visible preview is a toggle target by itself, even when the file list has no selection.
        if active_preview_tab(&self.panes).is_some() {
            crate::debug_log!("preview: close via toggle");
            self.close_active_preview();
            return;
        }

        let source_pane = self.active_pane;
        let Some((file, is_dir)) = self.panes[source_pane]
            .active_tab()
            .selected
            .iter()
            .next()
            .and_then(|&index| self.panes[source_pane].active_tab().entries.get(index))
            .map(|entry| (entry.path.clone(), entry.is_dir))
        else {
            return;
        };
        if self.panes.len() < 2 {
            return;
        }
        let Some(target) = (0..self.panes.len()).find(|&index| index != source_pane) else {
            return;
        };
        // No visible preview here, so this opens a new one (replacing any hidden preview tab).
        self.close_video();
        if is_dir {
            // Folders have no inline preview; show the large-icon detail view directly.
            self.previews
                .insert(file.clone(), PreviewData::unsupported_for(&file));
        } else if !self.previews.contains_key(&file) && self.preview_pending.insert(file.clone()) {
            let _ = self.preview_req_tx.send(file.clone());
            self.previews.insert(file.clone(), PreviewData::Loading);
        }

        crate::debug_log!(
            "preview: open {} in pane {} (dir={})",
            file.display(),
            target,
            is_dir
        );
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
        // The file list keeps the focus: Enter, Space and Up/Down still act on the selected file.
        self.preview_pane = Some(target);
    }

    /// Esc while any pane has an active preview: close it and restore the originating pane.
    pub(crate) fn close_active_preview(&mut self) -> bool {
        let Some((pane, index)) = active_preview_tab(&self.panes) else {
            return false;
        };
        self.close_preview_tab(pane, index);
        true
    }

    pub(crate) fn close_preview_tab(&mut self, pane_index: usize, index: usize) {
        if pane_index >= self.panes.len() {
            return;
        }
        crate::debug_log!("preview: close tab pane {} index {}", pane_index, index);
        self.close_video();
        let was_active = self.panes[pane_index].active == index;
        self.panes[pane_index].close_tab(index);
        self.preview_pane = None;
        if was_active {
            if let Some(return_pane) = self.preview_return_pane.take() {
                self.active_pane = return_pane.min(self.panes.len() - 1);
            }
        } else {
            // The file pane already has the focus; just forget the closed preview.
            self.preview_return_pane = None;
        }
    }

    /// While the preview is open, follow the keyboard focus in its originating file pane.
    /// The file pane keeps the focus, so only the preview tab's target changes here.
    pub(crate) fn sync_preview_with_selection(&mut self, source_pane: usize, focus_index: usize) {
        if self.preview_return_pane != Some(source_pane) {
            return;
        }
        let Some(target_pane) = self.preview_pane else {
            return;
        };
        if target_pane >= self.panes.len()
            || self.panes[target_pane].active_tab().source != TabSource::Preview
        {
            return;
        }
        let Some((path, is_dir)) = self.panes[source_pane]
            .active_tab()
            .entries
            .get(focus_index)
            .map(|entry| (entry.path.clone(), entry.is_dir))
        else {
            let index = self.panes[target_pane].active;
            self.close_preview_tab(target_pane, index);
            return;
        };
        if self.panes[target_pane].active_tab().path == path {
            return;
        }
        crate::debug_log!("preview: follow selection -> {}", path.display());
        self.close_video();
        if is_dir {
            self.previews
                .insert(path.clone(), PreviewData::unsupported_for(&path));
        } else if !self.previews.contains_key(&path) && self.preview_pending.insert(path.clone()) {
            let _ = self.preview_req_tx.send(path.clone());
            self.previews.insert(path.clone(), PreviewData::Loading);
        }
        let tab = self.panes[target_pane].active_mut();
        tab.path = path.clone();
        tab.path_input = path.to_string_lossy().into_owned();
        tab.title = format!("{} - {}", crate::tr("Preview"), title_of(&path));
        tab.history = vec![TabHistoryEntry::new(path)];
        tab.history_index = 0;
    }

    /// Draw the active preview tab's content in place of the file list.
    pub(crate) fn draw_preview(&mut self, pane_index: usize, ui: &mut egui::Ui) {
        if self.preview_arrow_held {
            self.hide_video();
            centered_hint(ui, "Release Up/Down to preview");
            return;
        }
        let path = self.panes[pane_index].active_tab().path.clone();
        let Some(data) = self.previews.get(&path) else {
            centered_hint(ui, "Loading preview...");
            return;
        };

        match data {
            PreviewData::Loading => centered_hint(ui, "Loading preview..."),
            PreviewData::Unsupported {
                name,
                is_dir,
                kind,
                size,
                modified,
            } => {
                // Request the large shell icon once per path; the result lands in self.icons.
                let icon_key = format!("preview_icon:{}", path.to_string_lossy());
                if !self.icons.contains_key(&icon_key)
                    && self.preview_icon_requests.insert(path.clone())
                {
                    let _ = self
                        .icon_request_tx
                        .send((icon_key.clone(), path.clone(), true));
                }
                let icon = self.icons.get(&icon_key);
                let font_size = f32::from(self.config_current.font_size);
                let size_text = if *is_dir {
                    "-".to_string()
                } else {
                    format_bytes(*size)
                };
                draw_unsupported_preview(
                    ui,
                    icon,
                    name,
                    kind,
                    &size_text,
                    &format_time(*modified),
                    font_size,
                );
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
            PreviewData::Document {
                sections,
                truncated,
                ..
            } => {
                let font_size = f32::from(self.config_current.font_size);
                ScrollArea::both()
                    .id_salt(("preview_document", pane_index))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for section in sections {
                            if !section.title.is_empty() {
                                ui.label(
                                    egui::RichText::new(&section.title)
                                        .size(font_size * 1.44)
                                        .strong(),
                                );
                                ui.add_space(font_size * 0.4);
                            }
                            draw_document_blocks(ui, &section.blocks, font_size);
                            ui.add_space(font_size);
                        }
                        if *truncated {
                            ui.label(
                                egui::RichText::new(crate::tr("Preview text truncated"))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                    });
            }
            PreviewData::Image { .. } => {
                ensure_preview_texture(ui.ctx(), &mut self.preview_textures, &path, data);
                if let Some(texture) = self.preview_textures.get(&path).cloned() {
                    draw_thumbnail(ui, pane_index, &texture);
                } else {
                    centered_hint(ui, "No preview available for this file type");
                }
            }
            PreviewData::Video { .. } => {
                ensure_preview_texture(ui.ctx(), &mut self.preview_textures, &path, data);
                let texture = self.preview_textures.get(&path).cloned();
                if let Err(error) = self.draw_video_preview(ui, &path) {
                    crate::error_log!("video preview {}: {}", path.display(), error);
                    if let Some(texture) = texture {
                        draw_thumbnail(ui, pane_index, &texture);
                        centered_hint_text(
                            ui,
                            &format!("{}: {}", crate::tr("Video playback unavailable"), error),
                        );
                    } else {
                        centered_hint(ui, "No preview available for this file type");
                    }
                }
            }
            PreviewData::Audio => {
                // Same large-shell-icon channel as unsupported previews, requested once per path.
                let icon_key = format!("preview_icon:{}", path.to_string_lossy());
                if !self.icons.contains_key(&icon_key)
                    && self.preview_icon_requests.insert(path.clone())
                {
                    let _ = self
                        .icon_request_tx
                        .send((icon_key.clone(), path.clone(), true));
                }
                let icon = self.icons.get(&icon_key).cloned();
                if let Err(error) = self.draw_audio_preview(ui, &path, icon.as_ref()) {
                    crate::error_log!("audio preview {}: {}", path.display(), error);
                    centered_hint_text(
                        ui,
                        &format!("{}: {}", crate::tr("Audio playback unavailable"), error),
                    );
                }
            }
        }
    }
}

fn ensure_preview_texture(
    ctx: &egui::Context,
    textures: &mut HashMap<PathBuf, egui::TextureHandle>,
    path: &Path,
    data: &PreviewData,
) {
    if textures.contains_key(path) {
        return;
    }
    if let Some((rgba, width, height)) = data
        .image_bytes()
        .filter(|(_, width, height)| *width > 0 && *height > 0)
    {
        let image = egui::ColorImage::from_rgba_unmultiplied([width, height], rgba);
        let texture = ctx.load_texture(
            format!("preview://{}", path.to_string_lossy()),
            image,
            egui::TextureOptions::default(),
        );
        textures.insert(path.to_path_buf(), texture);
    }
}

fn draw_thumbnail(ui: &mut egui::Ui, pane_index: usize, texture: &egui::TextureHandle) {
    let max_size = ui.available_size().max(Vec2::new(64.0, 64.0));
    ScrollArea::both()
        .id_salt(("preview_image", pane_index))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Image::new(texture).max_size(max_size));
            });
        });
}

/// Centered fallback for folders and unsupported file types: a large icon plus file details.
/// Text sizes follow the configured UI font size so it matches the rest of the system settings.
fn draw_unsupported_preview(
    ui: &mut egui::Ui,
    icon: Option<&egui::TextureHandle>,
    name: &str,
    kind: &str,
    size: &str,
    modified: &str,
    font_size: f32,
) {
    let icon_size = font_size * 6.0;
    ui.centered_and_justified(|ui| {
        ui.vertical_centered(|ui| {
            if let Some(texture) = icon {
                ui.add(
                    egui::Image::new(texture)
                        .fit_to_exact_size(Vec2::splat(icon_size))
                        .texture_options(egui::TextureOptions::LINEAR),
                );
            } else {
                ui.add_space(icon_size);
            }
            ui.add_space(font_size);
            ui.label(
                egui::RichText::new(name)
                    .size(font_size * 1.44)
                    .strong(),
            );
            ui.add_space(font_size * 0.4);
            ui.label(
                egui::RichText::new(crate::tr("No preview available for this file type"))
                    .size(font_size * 0.85)
                    .color(ui.visuals().weak_text_color()),
            );
            ui.add_space(font_size * 1.2);
            let row = |label: &str, value: &str, ui: &mut egui::Ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(crate::tr(label))
                            .size(font_size)
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.label(egui::RichText::new(value).size(font_size));
                });
            };
            row("Type", kind, ui);
            row("Size", size, ui);
            row("Modified", modified, ui);
        });
    });
}

/// Render document blocks with heading sizes, styled runs, indentation and tables. Font sizes
/// scale from the configured UI size so the preview matches the rest of the app.
fn draw_document_blocks(ui: &mut egui::Ui, blocks: &[DocBlock], font_size: f32) {
    for block in blocks {
        match block {
            DocBlock::Heading { text, level } => {
                let scale = match level {
                    0 | 1 => 1.72,
                    2 => 1.44,
                    3 => 1.2,
                    _ => 1.1,
                };
                ui.add_space(font_size * 0.6);
                ui.label(
                    egui::RichText::new(text)
                        .size(font_size * scale)
                        .strong(),
                );
            }
            DocBlock::Paragraph { runs, indent } => {
                let indent = (*indent as f32).min(8.0) * font_size * 1.5;
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    let job = styled_layout(runs, font_size, ui);
                    ui.add(egui::Label::new(job).selectable(true));
                });
            }
            DocBlock::Table { rows } => draw_document_table(ui, rows, font_size),
        }
    }
}

/// Build a LayoutJob so bold / italic runs render inline within the same paragraph.
fn styled_layout(runs: &[TextRun], font_size: f32, ui: &egui::Ui) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let color = ui.visuals().text_color();
    for run in runs {
        // egui 0.29 has no separate bold font id; a slightly larger size gives bold runs visual
        // weight while keeping the configured proportional font.
        let size = if run.bold { font_size * 1.06 } else { font_size };
        let mut format =
            egui::text::TextFormat::simple(egui::FontId::proportional(size), color);
        format.italics = run.italic;
        job.append(&run.text, 0.0, format);
    }
    job
}

fn draw_document_table(ui: &mut egui::Ui, rows: &[Vec<String>], font_size: f32) {
    if rows.is_empty() {
        return;
    }
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0).min(32);
    egui::Grid::new(("preview_table", rows.len(), columns))
        .striped(true)
        .spacing(Vec2::new(font_size, font_size * 0.4))
        .show(ui, |ui| {
            for row in rows {
                for cell in row.iter().take(columns) {
                    ui.add(egui::Label::new(cell.as_str()).selectable(true));
                }
                ui.end_row();
            }
        });
    ui.add_space(font_size * 0.5);
}

fn centered_hint(ui: &mut egui::Ui, key: &str) {
    centered_hint_text(ui, &crate::tr(key));
}

fn centered_hint_text(ui: &mut egui::Ui, text: &str) {
    ui.centered_and_justified(|ui| {
        ui.label(
            egui::RichText::new(text)
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    });
}

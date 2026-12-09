//! Row layout cache for tabs: measured text galleys and column widths.

use crate::prelude::*;
use crate::*;

impl Tab {
    /// Layout cache: reuse the previous frame's Galleys when directory content and scale are unchanged.
    pub(crate) fn ensure_row_cache(&mut self, ui: &egui::Ui) {
        let pixels_per_point = ui.ctx().pixels_per_point();
        let font_size = egui::TextStyle::Button.resolve(ui.style()).size;
        if let Some(cache) = &self.row_cache {
            if cache.revision == self.revision
                && (cache.pixels_per_point - pixels_per_point).abs() < f32::EPSILON
                && (cache.font_size - font_size).abs() < f32::EPSILON
            {
                return;
            }
        }
        // Prepare the text first to avoid the ui.fonts closure conflicting with &mut self.
        let labels: Vec<(String, String, String)> = self
            .entries
            .iter()
            .map(|entry| {
                let size_label = if entry.is_dir {
                    crate::tr("Folder").to_string()
                } else {
                    format_bytes(entry.size)
                };
                (entry.name.clone(), size_label, format_time(entry.modified))
            })
            .collect();
        let font_id = egui::TextStyle::Button.resolve(ui.style());
        let (rows, header_widths) = ui.fonts(|fonts| {
            let rows = labels
                .iter()
                .map(|(name, size, time)| RowView {
                    search_key: crate::filter_search_key(name),
                    name: fonts.layout_no_wrap(name.clone(), font_id.clone(), egui::Color32::WHITE),
                    size: fonts.layout_no_wrap(size.clone(), font_id.clone(), egui::Color32::WHITE),
                    time: fonts.layout_no_wrap(time.clone(), font_id.clone(), egui::Color32::WHITE),
                })
                .collect::<Vec<_>>();
            // Header labels share the data rows' column offsets, so reserve enough width for them too.
            // Measure with the widest sort-arrow suffix; the row cache is rebuilt on language/font changes.
            let header_widths =
                [crate::tr("Name"), crate::tr("Size"), crate::tr("Modified")].map(|label| {
                    fonts
                        .layout_no_wrap(
                            format!("{} ↓", label),
                            font_id.clone(),
                            egui::Color32::WHITE,
                        )
                        .rect
                        .width()
                });
            (rows, header_widths)
        });
        let name_width = (rows
            .iter()
            .map(|row| row.name.rect.width())
            .fold(0.0, f32::max)
            + 32.0)
            // Name text starts 24 px into the column (4 px inset + 20 px icon slot).
            .max(header_widths[0] + 24.0 + 8.0);
        let size_width = (rows
            .iter()
            .map(|row| row.size.rect.width())
            .fold(0.0, f32::max)
            + 16.0)
            .max(header_widths[1] + 16.0);
        let time_width = (rows
            .iter()
            .map(|row| row.time.rect.width())
            .fold(0.0, f32::max)
            + 16.0)
            .max(header_widths[2] + 16.0);
        self.row_cache = Some(RowCache {
            revision: self.revision,
            pixels_per_point,
            font_size,
            rows,
            name_width,
            size_width,
            time_width,
        });
    }

    pub(crate) fn sort_label(&self, column: SortColumn, label: &str) -> String {
        if self.sort != column {
            return label.to_string();
        }
        if self.ascending {
            format!("{} ↑", label)
        } else {
            format!("{} ↓", label)
        }
    }
}

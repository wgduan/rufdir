//! Pane layout: side-by-side / stacked arrangement, with fixed rectangles assigned to each pane.

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    pub(crate) fn draw_panes_horizontal(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let count = self.panes.len();
        // In side-by-side layout, item_spacing is inserted between adjacent widgets and the separator itself takes 8pt.
        // Pane width calculation must subtract both costs, otherwise the sum of pane widths plus gaps exceeds the
        // available width and the rightmost pane gets clipped, looking narrower than the left one.
        const GAP: f32 = 8.0;
        let spacing = ui.spacing().item_spacing.x;
        let overhead = (GAP + spacing * 2.0) * count.saturating_sub(1) as f32;
        let pane_width = ((width - overhead) / count as f32).max(1.0);
        ui.with_layout(Layout::left_to_right(egui::Align::TOP), |ui| {
            for index in 0..count {
                if index > 0 {
                    let gap = ui
                        .allocate_response(
                            Vec2::new(GAP, height),
                            egui::Sense::hover(),
                        )
                        .rect;
                    let x = gap.center().x;
                    ui.painter().line_segment(
                        [
                            egui::Pos2::new(x, gap.top()),
                            egui::Pos2::new(x, gap.bottom()),
                        ],
                        ui.visuals().widgets.noninteractive.bg_stroke,
                    );
                }
                // Allocate fixed rectangles so each pane's width is exactly pane_width.
                // allocate_ui_with_layout backfills space according to the child Ui's actual minimum rect;
                // once pane content (long tab titles, horizontally scrolled content) exceeds the allocated width,
                // that pane is widened, squeezing the right pane narrower.
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(pane_width, height),
                    egui::Sense::hover(),
                );
                let mut pane_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(Layout::top_down(egui::Align::LEFT)),
                );
                self.draw_pane(index, &mut pane_ui);
            }
        });
    }

    pub(crate) fn draw_panes_vertical(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let count = self.panes.len();
        // Same as side-by-side: item_spacing in stacked layout also counts as overhead so all panes stay equal height.
        const GAP: f32 = 8.0;
        let spacing = ui.spacing().item_spacing.y;
        let overhead = (GAP + spacing * 2.0) * count.saturating_sub(1) as f32;
        let pane_height = ((height - overhead) / count as f32).max(100.0);
        ui.vertical(|ui| {
            for index in 0..count {
                if index > 0 {
                    let gap = ui
                        .allocate_response(
                            Vec2::new(width, GAP),
                            egui::Sense::hover(),
                        )
                        .rect;
                    let y = gap.center().y;
                    ui.painter().line_segment(
                        [
                            egui::Pos2::new(gap.left(), y),
                            egui::Pos2::new(gap.right(), y),
                        ],
                        ui.visuals().widgets.noninteractive.bg_stroke,
                    );
                }
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(width, pane_height),
                    egui::Sense::hover(),
                );
                let mut pane_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(Layout::top_down(egui::Align::LEFT)),
                );
                self.draw_pane(index, &mut pane_ui);
            }
        });
    }
}

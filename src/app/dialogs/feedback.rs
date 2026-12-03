use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// During a drag, highlight the pane under the cursor and show a small label following the cursor,
    /// making it clear "releasing now will drop into this pane".
    pub(crate) fn draw_drag_feedback(&mut self, ctx: &egui::Context) {
        // If the drop event does not land on a row (e.g. outside the window), clear the floating label as a fallback.
        if self.drag_payload.is_some() && !ctx.input(|input| input.pointer.primary_down()) {
            self.drag_payload = None;
        }
        let pointer = ctx.input(|input| input.pointer.interact_pos());
        let visuals = ctx.style().visuals.clone();
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drag_feedback"));
        let painter = ctx.layer_painter(layer);
        // Only outline drop targets while actually dragging; the hint must disappear after release.
        let target = match (&self.drag_payload, pointer) {
            (Some(payload), Some(pos)) => resolve_drop_target(
                &self.pane_drop_zones,
                pos,
                payload.pane,
                payload,
            ),
            _ => None,
        };
        if let Some(target) = &target {
            painter.rect_stroke(
                target.rect.shrink(1.0),
                2.0,
                egui::Stroke::new(2.0_f32, visuals.selection.bg_fill),
            );
            // Precise targets such as rows/breadcrumbs get an extra faint overlay to distinguish them from "whole pane".
            if target.inner {
                painter.rect_filled(target.rect.shrink(1.0), 2.0, visuals.selection.bg_fill.gamma_multiply(0.22));
            }
        }
        let Some(payload) = &self.drag_payload else {
            return;
        };
        let Some(pos) = pointer else { return };
        // Append the target directory name to the label for precise targets, so the destination is clear before releasing.
        let label = match &target {
            Some(target) if target.inner => format!(
                "{} → {}",
                payload.label,
                path_display_name(&target.path)
            ),
            _ => payload.label.clone(),
        };
        let font = egui::FontId::proportional(13.0);
        let color = visuals.strong_text_color();
        let galley = painter.layout_no_wrap(label, font, color);
        let rect = egui::Rect::from_min_size(
            pos + Vec2::new(14.0, 12.0),
            galley.size() + Vec2::new(12.0, 8.0),
        );
        painter.rect_filled(rect, 4.0, visuals.window_fill());
        painter.rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, visuals.window_stroke().color));
        painter.galley(rect.min + Vec2::new(6.0, 4.0), galley, color);
    }
}

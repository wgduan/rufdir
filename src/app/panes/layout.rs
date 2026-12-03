//! 分栏布局：左右 / 上下排列，固定每栏分配到的矩形。

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    pub(crate) fn draw_panes_horizontal(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let count = self.panes.len();
        // 左右排列时，相邻控件之间还会自动插入 item_spacing，分隔条自身也占 8pt。
        // 计算栏宽必须把这两项开销一起扣掉，否则各栏宽度之和加间隔会超过可用宽度，
        // 最右一栏被裁掉一截，看上去比左边窄。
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
                // 用固定矩形分配，保证每栏宽度严格等于 pane_width。
                // allocate_ui_with_layout 是按子 Ui 的实际最小矩形回填空间的，
                // 一旦栏内内容（长标签标题、横向滚动内容）超出预分配宽度，
                // 该栏就会被撑宽，左栏一宽右栏就被挤窄。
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
        // 与左右排列同理：上下排列的 item_spacing 也要计入开销，保证各栏等高。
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

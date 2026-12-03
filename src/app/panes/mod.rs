//! 分栏绘制：地址栏、面包屑、文件列表与分栏布局。
//!
//! `draw_pane` 只做一帧的编排，具体绘制按功能拆到 `tabs` / `address` / `list` /
//! `layout` 四个子模块。交互结果用 `AddressOutcome` / `FileListOutcome` 在阶段之间
//! 传递，保持与拆分前一致的一帧内语义。

mod address;
mod layout;
mod list;
mod tabs;

use crate::prelude::*;
use crate::*;

/// 地址栏本帧产生的数据：面包屑各级的拖拽落点，供文件列表阶段复用。
pub(crate) struct AddressOutcome {
    pub(crate) crumb_drops: Vec<(egui::Rect, PathBuf)>,
}

/// 文件列表本帧产生的交互结果，统一交给 `apply_file_interactions` 落地。
pub(crate) struct FileListOutcome {
    pub(crate) open_path: Option<PathBuf>,
    pub(crate) open_file: Option<PathBuf>,
    pub(crate) context_target: Option<(PathBuf, egui::Pos2, bool)>,
    pub(crate) primary_index: Option<usize>,
    pub(crate) secondary_index: Option<usize>,
    pub(crate) clear_selection: bool,
    pub(crate) activate: bool,
    pub(crate) drag_start: Option<(Vec<PathBuf>, String)>,
    pub(crate) drag_released: bool,
    pub(crate) drop_zone: Option<(egui::Rect, PathBuf)>,
    pub(crate) drop_targets: Vec<(egui::Rect, PathBuf)>,
    pub(crate) ctrl_click: bool,
    pub(crate) shift_click: bool,
}

impl FileExplorerApp {
    pub(crate) fn draw_pane(&mut self, pane_index: usize, ui: &mut egui::Ui) {
        // 每个分栏使用固定分配到的矩形，超出的内容由各自内部的滚动条处理，
        // 不允许长文件名把相邻分栏撑宽。
        let pane_rect = ui.max_rect();
        ui.set_clip_rect(pane_rect);

        // 点击分栏内的任意位置（标签、按钮、文件、空白处）都把它设为当前分栏。
        // 用分栏矩形做命中判断，比逐个控件挂 activate 标记更完整。
        let (primary_clicked, secondary_clicked, pointer_pos) = ui.input(|input| {
            (
                input.pointer.primary_clicked(),
                input.pointer.secondary_clicked(),
                input.pointer.interact_pos(),
            )
        });
        if (primary_clicked || secondary_clicked)
            && pointer_pos.map_or(false, |pos| pane_rect.contains(pos))
        {
            self.active_pane = pane_index;
        }
        let is_active = pane_index == self.active_pane;

        // 非当前分栏：选中背景与选中文件的文字淡化，标签文字保持正常颜色。
        // egui 的 SelectableLabel 选中态背景/文字完全取自 visuals.selection，
        // 因此按分栏覆盖即可同时作用于标签栏和文件列表。这里的 ui 是各栏
        // 独立的子 Ui，样式修改不会串到其它分栏；每帧都会从默认样式重建，
        // 分栏重新成为当前栏时会自动恢复完整的选中高亮。
        let faded_tab_colors = if is_active {
            None
        } else {
            let (faded_bg, faded_text, normal_text, selected_text) = {
                let visuals = ui.visuals();
                (
                    mix_color(visuals.selection.bg_fill, visuals.panel_fill, 0.72),
                    mix_color(
                        visuals.selection.stroke.color,
                        visuals.widgets.inactive.text_color(),
                        0.80,
                    ),
                    visuals.widgets.inactive.text_color(),
                    visuals.selection.stroke.color,
                )
            };
            let selection = &mut ui.visuals_mut().selection;
            selection.bg_fill = faded_bg;
            selection.stroke.color = faded_text;
            // (未选中标签文字色, 选中标签文字色)：与获得焦点时一致，不淡化。
            Some((normal_text, selected_text))
        };

        // 本程序标记剪切的条目在列表中淡化显示（Windows 的 ghosted 效果）。
        let cut_paths = self.cut_paths.clone();
        // 右键标签需要判断是否已在收藏栏，先取一份路径清单（条目很少，开销可忽略）。
        let favorite_paths: Vec<PathBuf> =
            self.favorites.iter().map(|(_, path)| path.clone()).collect();
        ui.vertical(|ui| {
            self.draw_tab_strip(pane_index, ui, faded_tab_colors, &favorite_paths);
            let address = self.draw_address_bar(pane_index, ui);
            self.draw_sort_header(pane_index, ui);
            self.request_file_icons(pane_index);
            self.draw_pane_status(pane_index, ui, is_active);
            let outcome = self.draw_file_rows(
                pane_index,
                ui,
                is_active,
                &cut_paths,
                address.crumb_drops,
            );
            self.apply_file_interactions(pane_index, ui, outcome);
        });
    }
}

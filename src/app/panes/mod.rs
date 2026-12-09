//! Pane drawing: address bar, breadcrumbs, file list and pane layout.
//!
//! `draw_pane` only orchestrates one frame; actual drawing is split by feature into `tabs` / `address` / `list` /
//! `layout` submodules. Interaction results are passed between stages via `AddressOutcome` / `FileListOutcome`,
//! preserving the same within-frame semantics as before the split.

mod address;
mod layout;
mod list;
mod tabs;

use crate::prelude::*;
use crate::*;

/// Data produced by the address bar this frame: drop targets for each breadcrumb level, reused by the file-list stage.
pub(crate) struct AddressOutcome {
    pub(crate) crumb_drops: Vec<(egui::Rect, PathBuf)>,
}

/// Interaction results produced by the file list this frame, all handled by `apply_file_interactions`.
#[derive(Default)]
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
        // Each pane uses its fixed allocated rectangle; overflow is handled by its own scrollbars,
        // and long file names are never allowed to widen a neighbouring pane.
        let pane_rect = ui.max_rect();
        ui.set_clip_rect(pane_rect);

        // Clicking anywhere inside a pane (tab, button, file, empty space) makes it the current pane.
        // Hit-testing with the pane rectangle is more complete than attaching activate flags to every widget.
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

        // Non-current panes: selection background and selected-file text are ghosted; tab text keeps its normal color.
        // egui's SelectableLabel takes its selected background/text entirely from visuals.selection,
        // so overriding per pane affects both the tab strip and the file list. The ui here is each pane's
        // independent child Ui, so style changes do not leak to other panes; it is rebuilt from defaults every frame,
        // and full selection highlight returns automatically when the pane becomes current again.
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
            // (unselected tab text color, selected tab text color): same as when focused, not ghosted.
            Some((normal_text, selected_text))
        };

        // Items marked as cut by this app are shown ghosted in the list (Windows ghosted effect).
        let cut_paths = self.cut_paths.clone();
        // Right-clicking a tab needs to know whether it is already in favorites; take a copy of the path list first (few items, negligible cost).
        let favorite_paths: Vec<PathBuf> =
            self.favorites.iter().map(|(_, path)| path.clone()).collect();
        ui.vertical(|ui| {
            self.draw_tab_strip(pane_index, ui, pane_rect, faded_tab_colors, &favorite_paths);
            let address = self.draw_address_bar(pane_index, ui);
            // The sort header is now drawn inside draw_file_rows' horizontal scroll area, so its
            // columns stay aligned with the rows when long names force horizontal scrolling.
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

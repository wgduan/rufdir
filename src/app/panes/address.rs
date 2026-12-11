//! Address bar and breadcrumbs: path editing, collapsed-level menu, drop targets.

use super::AddressOutcome;
use crate::prelude::*;
use crate::*;

/// Breadcrumb separator. The root segment already ends with a backslash (e.g. `C:\`),
/// so no extra separator is drawn after it.
const CRUMB_SEPARATOR: &str = "\\";
const CRUMB_PADDING: f32 = 1.0;
const CRUMB_SEPARATOR_WIDTH: f32 = 8.0;
const ELLIPSIS_PADDING: f32 = 4.0;

/// Full-text character selection for the address input (character count, not byte count).
fn path_select_all(char_count: usize) -> egui::text::CCursorRange {
    egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(char_count),
    )
}

/// Whether a left click at `pointer` lands on empty address-bar space rather than on a breadcrumb
/// segment (which navigates) or the ellipsis (which opens a menu).
fn is_blank_click(pointer: Option<egui::Pos2>, occupied: &[egui::Rect]) -> bool {
    pointer.map_or(false, |pos| !occupied.iter().any(|rect| rect.contains(pos)))
}

impl FileExplorerApp {
    /// Level dropdown for the breadcrumb "...": lists each collapsed path level; clicking jumps to it.
    pub(crate) fn draw_crumb_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.crumb_menu.take() else {
            return;
        };
        let (pointer_pos, clicked, escape) = ctx.input(|input| {
            (
                input.pointer.interact_pos(),
                input.pointer.any_click(),
                input.key_pressed(egui::Key::Escape),
            )
        });
        let mut keep = !escape;
        let mut nav_target: Option<PathBuf> = None;
        let area = egui::Area::new(egui::Id::new("crumb_more_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(menu.pos)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(160.0);
                    for (label, target) in &menu.items {
                        if ui.selectable_label(false, label).clicked() {
                            nav_target = Some(target.clone());
                        }
                    }
                });
            });
        let area_rect = area.response.rect;
        if let Some(path) = nav_target {
            if let Err(error) = self.panes[menu.pane].active_mut().navigate(path) {
                self.set_alert(error.to_string());
            }
            self.active_pane = menu.pane;
            keep = false;
        } else if clicked && keep {
            // Close when clicking outside the menu and not on "…" (clicking "…" itself does not count as outside).
            let inside = pointer_pos
                .map_or(false, |pos| area_rect.contains(pos) || menu.anchor.contains(pos));
            if !inside {
                keep = false;
            }
        }
        if keep {
            self.crumb_menu = Some(menu);
        }
    }

    pub(crate) fn draw_address_bar(
        &mut self,
        pane_index: usize,
        ui: &mut egui::Ui,
    ) -> AddressOutcome {
        let mut message = None;
        let mut activate = false;
        let mut scroll_to = None;
        let mut edit_focused = false;
        let mut edit_id = None;
        let mut edit_rect = None;
        let mut crumb_request: Option<(egui::Rect, Vec<(String, PathBuf)>)> = None;
        // Every breadcrumb level is also a drop target: dropping on a level puts items into that directory.
        let mut crumb_drops: Vec<(egui::Rect, PathBuf)> = Vec::new();
        {
            let tab = self.panes[pane_index].active_mut();
            ui.horizontal(|ui| {
                // Navigation buttons have no frame at rest, but keep the hover/press highlight.
                // scope() clones the style so the change does not leak into the address field or breadcrumbs.
                ui.scope(|ui| {
                    hide_idle_button_frame(ui);
                    if ui.button("←").clicked() {
                        match tab.back() {
                            Ok(index) => scroll_to = index,
                            Err(error) => message = Some(error.to_string()),
                        }
                        activate = true;
                    }
                    if ui.button("→").clicked() {
                        match tab.forward() {
                            Ok(index) => scroll_to = index,
                            Err(error) => message = Some(error.to_string()),
                        }
                        activate = true;
                    }
                    if ui.button("↑").clicked() {
                        match tab.go_up() {
                            Ok(index) => scroll_to = index,
                            Err(error) => message = Some(error.to_string()),
                        }
                        activate = true;
                    }
                    if ui.button("⟳").clicked() {
                        if let Err(error) = tab.reload() {
                            message = Some(error.to_string());
                        }
                        activate = true;
                    }
                });
                if tab.path_editing {
                    // Input mode: right-click a breadcrumb to enter, Enter to navigate, Esc or clicking elsewhere to cancel.
                    // Leave 8px on the right to match the breadcrumb mode's right inset.
                    let edit_width = (ui.available_width() - ADDRESS_BAR_RIGHT_GAP).max(120.0);
                    let text_edit_id = egui::Id::new(("address_path_edit", pane_index));
                    let entering_edit = tab.path_edit_focus;
                    if entering_edit {
                        // Seed the cursor state before showing so the first frame already selects all.
                        let char_count = tab.path_input.chars().count();
                        let mut state = TextEdit::load_state(ui.ctx(), text_edit_id)
                            .unwrap_or_default();
                        state.cursor.set_char_range(Some(path_select_all(char_count)));
                        TextEdit::store_state(ui.ctx(), text_edit_id, state);
                    }
                    let mut output = TextEdit::singleline(&mut tab.path_input)
                        .id(text_edit_id)
                        .desired_width(edit_width)
                        .hint_text(crate::tr("Enter a folder or file path and press Enter"))
                        .show(ui);
                    let right_clicked = output.response.secondary_clicked();
                    if entering_edit {
                        output.response.request_focus();
                        tab.path_edit_focus = false;
                    }
                    if right_clicked {
                        // Right-clicking the input field also selects the whole path.
                        let char_count = tab.path_input.chars().count();
                        output.state.cursor.set_char_range(Some(path_select_all(char_count)));
                        output.state.store(ui.ctx(), output.response.id);
                    }
                    let response = &output.response;
                    edit_focused = response.has_focus();
                    edit_id = Some(response.id);
                    edit_rect = Some(response.rect);
                    let enter = response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                    if enter {
                        let path = resolve_path(&tab.path_input, &tab.path);
                        match tab.navigate_address(path) {
                            Ok(index) => {
                                tab.path_editing = false;
                                scroll_to = index;
                            }
                            Err(error) => message = Some(error.to_string()),
                        }
                        activate = true;
                    } else if escape || response.lost_focus() {
                        // Cancel editing and restore the original text of the current path.
                        tab.path_editing = false;
                        tab.path_input = tab.path.to_string_lossy().into_owned();
                    }
                } else {
                    // Breadcrumb mode: click a segment to navigate, right-click anywhere to switch to input mode.
                    // For long paths keep the last few levels; earlier ones collapse into "…"; click "…" to choose a collapsed level.
                    // Leave a small right inset so the address bar does not touch the pane's right edge.
                    let bar_width =
                        (ui.available_width() - ADDRESS_BAR_RIGHT_GAP).max(60.0);
                    let (rect, bar_response) = ui.allocate_exact_size(
                        Vec2::new(bar_width, ui.spacing().interact_size.y),
                        egui::Sense::click(),
                    );
                    let visuals = ui.style().visuals.clone();
                    ui.painter().rect_filled(rect, 3.0, visuals.extreme_bg_color);
                    ui.painter().rect_stroke(
                        rect,
                        3.0,
                        visuals.widgets.noninteractive.bg_stroke,
                    );
                    let font_id = egui::TextStyle::Button.resolve(ui.style());
                    let text_color = visuals.widgets.inactive.text_color();
                    let hover_fill = visuals.widgets.hovered.weak_bg_fill;
                    let separator_color = visuals.weak_text_color();
                    let segments = if tab.source == TabSource::Drives {
                        // The drives list has no levels, so the address bar shows a single non-navigable title.
                        vec![(crate::tr("Drives").to_string(), PathBuf::new())]
                    } else if tab.source == TabSource::Network {
                        // A UNC server root is a virtual folder with one address bar level.
                        vec![(tab.path.to_string_lossy().into_owned(), PathBuf::new())]
                    } else if tab.source == TabSource::Preview {
                        // A preview tab points at a file, not a folder: show the full path as one read-only crumb.
                        vec![(tab.path.to_string_lossy().into_owned(), PathBuf::new())]
                    } else {
                        breadcrumb_segments(&tab.path)
                    };
                    // Lay out each segment first to decide how many trailing levels fit in the available width.
                    let mut galleys = Vec::with_capacity(segments.len());
                    let mut widths = Vec::with_capacity(segments.len());
                    for (label, _) in &segments {
                        let galley = ui.fonts(|fonts| {
                            fonts.layout_no_wrap(label.clone(), font_id.clone(), text_color)
                        });
                        widths.push(galley.size().x + CRUMB_PADDING * 2.0);
                        galleys.push(galley);
                    }
                    let separator_width = CRUMB_SEPARATOR_WIDTH;
                    let ellipsis_galley = ui.fonts(|fonts| {
                        fonts.layout_no_wrap("…".to_string(), font_id.clone(), separator_color)
                    });
                    let ellipsis_width = ellipsis_galley.size().x + ELLIPSIS_PADDING;
                    let avail = (rect.width() - 12.0).max(24.0);
                    let total: f32 = widths.iter().sum::<f32>()
                        + separator_width * segments.len().saturating_sub(1) as f32;
                    // first: index of the first segment still shown; ellipsis: some earlier levels are collapsed.
                    let mut first = 0usize;
                    let mut ellipsis = total > avail;
                    if ellipsis {
                        let mut used = ellipsis_width;
                        first = segments.len();
                        let mut index = segments.len();
                        while index > 0 {
                            index -= 1;
                            // Keep at least the last level; never leave the whole bar empty even if it does not fit.
                            if first < segments.len() && used + widths[index] + separator_width > avail {
                                break;
                            }
                            used += widths[index] + separator_width;
                            first = index;
                        }
                        // No need to show "…" when no levels are collapsed.
                        ellipsis = first > 0;
                    }
                    let mut x = rect.left() + 6.0;
                    let mut nav_target: Option<PathBuf> = None;
                    // Rectangles already claimed by a crumb or the ellipsis; a click on any of
                    // these keeps its own action, while clicks on the rest of the bar edit the path.
                    let mut occupied: Vec<egui::Rect> = Vec::with_capacity(segments.len() + 1);
                    if ellipsis {
                        let ellipsis_rect = egui::Rect::from_min_size(
                            egui::pos2(x, rect.top() + 1.0),
                            Vec2::new(ellipsis_width, rect.height() - 2.0),
                        );
                        let response = ui
                            .interact(
                                ellipsis_rect,
                                egui::Id::new(("crumb_more", pane_index)),
                                egui::Sense::click(),
                            )
                            .on_hover_text(crate::tf!("Expand {} collapsed path level(s)", first));
                        if response.hovered() {
                            ui.painter().rect_filled(ellipsis_rect, 3.0, hover_fill);
                        }
                        ui.painter().text(
                            egui::pos2(ellipsis_rect.center().x, rect.center().y),
                            egui::Align2::CENTER_CENTER,
                            "…",
                            font_id.clone(),
                            separator_color,
                        );
                        if response.clicked() {
                            crumb_request = Some((ellipsis_rect, segments[..first].to_vec()));
                            activate = true;
                        }
                        occupied.push(ellipsis_rect);
                        x += ellipsis_width;
                    }
                    for index in first..segments.len() {
                        let (_, target) = &segments[index];
                        if (index > first || ellipsis) && !segments[index - 1].0.ends_with('\\') {
                            ui.painter().text(
                                egui::pos2(x + separator_width * 0.5, rect.center().y),
                                egui::Align2::CENTER_CENTER,
                                CRUMB_SEPARATOR,
                                font_id.clone(),
                                separator_color,
                            );
                            x += separator_width;
                        }
                        let galley = galleys[index].clone();
                        let segment_width = widths[index];
                        let segment_rect = egui::Rect::from_min_size(
                            egui::pos2(x, rect.top() + 1.0),
                            Vec2::new(segment_width, rect.height() - 2.0),
                        );
                        occupied.push(segment_rect);
                        let response = ui.interact(
                            segment_rect,
                            egui::Id::new(("crumb", pane_index, index, target.clone())),
                            egui::Sense::click(),
                        );
                        if response.hovered() {
                            ui.painter().rect_filled(segment_rect, 3.0, hover_fill);
                        }
                        ui.painter().galley(
                            egui::pos2(x + CRUMB_PADDING, rect.center().y - galley.size().y * 0.5),
                            galley,
                            text_color,
                        );
                        if response.clicked() && !target.as_os_str().is_empty() {
                            nav_target = Some(target.clone());
                            activate = true;
                        }
                        if !target.as_os_str().is_empty() {
                            crumb_drops.push((segment_rect, target.clone()));
                        }
                        if response.secondary_clicked() {
                            tab.path_editing = true;
                            tab.path_edit_focus = true;
                            tab.path_input = tab.path.to_string_lossy().into_owned();
                        }
                        x += segment_width;
                    }
                    // Right-clicking the empty bar switches to input mode; a left click on empty
                    // space does the same. Clicks on a crumb or the ellipsis keep their own actions.
                    let left_blank = bar_response.clicked()
                        && is_blank_click(bar_response.interact_pointer_pos(), &occupied);
                    if bar_response.secondary_clicked() || left_blank {
                        tab.path_editing = true;
                        tab.path_edit_focus = true;
                        tab.path_input = tab.path.to_string_lossy().into_owned();
                    }
                    if let Some(path) = nav_target {
                        if let Err(error) = tab.navigate(path) {
                            message = Some(error.to_string());
                        }
                        activate = true;
                    }
                }
            });
        }
        self.path_edit_focused = edit_focused;
        self.path_edit_id = edit_id;
        self.path_edit_rect = edit_rect;
        if let Some(index) = scroll_to {
            self.scroll_to_selected = Some((pane_index, index));
            self.sync_preview_with_selection(pane_index, index);
        }
        if let Some((anchor, items)) = crumb_request {
            self.crumb_menu = Some(CrumbMenu {
                pane: pane_index,
                anchor,
                pos: egui::pos2(anchor.left(), anchor.bottom() + 2.0),
                items,
            });
        }
        if activate {
            self.active_pane = pane_index;
        }
        if let Some(message) = message {
            self.set_alert(message);
        }

        AddressOutcome { crumb_drops }
    }
}

#[cfg(test)]
mod tests {
    use super::is_blank_click;

    fn rect(x: f32, w: f32) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(x, 0.0), egui::vec2(w, 10.0))
    }

    #[test]
    fn empty_bar_area_is_a_blank_click() {
        let occupied = [rect(10.0, 30.0), rect(45.0, 30.0)];
        assert!(is_blank_click(Some(egui::pos2(90.0, 5.0)), &occupied));
        assert!(is_blank_click(Some(egui::pos2(5.0, 5.0)), &occupied));
    }

    #[test]
    fn crumbs_and_ellipsis_are_not_blank_clicks() {
        let occupied = [rect(10.0, 30.0), rect(45.0, 30.0)];
        assert!(!is_blank_click(Some(egui::pos2(20.0, 5.0)), &occupied));
        assert!(!is_blank_click(Some(egui::pos2(55.0, 5.0)), &occupied));
    }

    #[test]
    fn missing_pointer_is_not_a_blank_click() {
        assert!(!is_blank_click(None, &[]));
    }
}

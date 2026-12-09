//! Common UI widgets: borderless buttons, icon button size, tab width and color mixing.

use crate::prelude::*;
use crate::*;

/// Make buttons added to `ui` from now on have "no background and no border at rest", appearing only on hover/press.
///
/// egui's `Button` takes visuals from `style.interact(&response)`: `widgets.inactive` when not interacting,
/// `widgets.hovered` on hover and `widgets.active` when pressed.
/// So making `inactive` background and stroke transparent gives the "appear only on hover" effect
/// without giving up the Button's built-in alignment, icons, click area and text color.
pub(crate) fn hide_idle_button_frame(ui: &mut egui::Ui) {
    let widgets = &mut ui.style_mut().visuals.widgets;
    widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    widgets.inactive.bg_stroke = egui::Stroke::NONE;
}

/// Shift a button's response right by its own width so the following popup menu lands to the right of the button, not directly below it.
///
/// `popup_below_widget` uses `rect.left_bottom()` to decide the position, so changing only `rect` is enough;
/// `interact_rect` stays unchanged, leaving "click button to close / click elsewhere to close" logic intact.
pub(crate) fn anchor_to_the_right(response: &egui::Response, gap: f32) -> egui::Response {
    let mut anchor = response.clone();
    anchor.rect = anchor.rect.translate(egui::vec2(anchor.rect.width() + gap, 0.0));
    anchor
}

/// Side length of a square icon button: the button's text line height plus vertical padding, matching the square
/// actually drawn by [`svg_icon_button`]. Used for the sidebar width when collapsed.
pub(crate) fn icon_button_side(ui: &egui::Ui) -> f32 {
    ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y
}

/// Small sidebar heading: icon + bold text.
///
/// Use a tighter 4px gap between icon and text than between buttons, so they read as one unit; restore the spacing
/// afterwards so following buttons (e.g. Refresh next to "Drives") keep their original spacing.
pub(crate) fn sidebar_heading(
    ui: &mut egui::Ui,
    cache: &mut HashMap<String, (u32, egui::TextureHandle)>,
    icon: &str,
    text: &str,
) -> egui::Response {
    let previous = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 4.0;
    svg_icon_still(ui, cache, icon, 16.0);
    let response = ui.strong(text);
    ui.spacing_mut().item_spacing.x = previous;
    response
}

/// Maximum width of a file-list pane's tab button: truncate with "…" for long titles instead of stretching the row.
pub(crate) const TAB_MAX_WIDTH: f32 = 220.0;

/// Minimum width of a file-list pane's tab button: keep a usable click area even for very short titles.
pub(crate) const TAB_MIN_WIDTH: f32 = 96.0;

/// Blank width reserved on the right of the tab row for "double-click to create a tab".
pub(crate) const TAB_BAR_TAIL_GAP: f32 = 48.0;

/// Compute the per-tab width cap from the pane width and number of tabs.
///
/// Start with [`TAB_MAX_WIDTH`], then tighten it to "available width divided by tab count",
/// so many tabs still fit without pushing past the pane's right edge; never go below
/// [`TAB_MIN_WIDTH`] so tabs remain clickable.
pub(crate) fn tab_width_limit(bar_width: f32, tab_count: usize) -> f32 {
    let share = (bar_width - TAB_BAR_TAIL_GAP) / tab_count.max(1) as f32;
    share.clamp(TAB_MIN_WIDTH, TAB_MAX_WIDTH)
}

/// Tab button of a file-list pane.
///
/// Visuals match `ui.selectable_label` (background and border drawn only when selected/hovered/pressed),
/// but the width is clamped between [`TAB_MIN_WIDTH`] and `max_width`:
/// short titles do not shrink into hard-to-click slivers, long titles are truncated with an ellipsis instead of
/// growing forever, and hovering shows the full title when truncated.
pub(crate) fn tab_label(
    ui: &mut egui::Ui,
    text: egui::RichText,
    full_title: &str,
    selected: bool,
    max_width: f32,
) -> egui::Response {
    let padding = ui.spacing().button_padding;
    let total_extra = Vec2::new(padding.x * 2.0, padding.y * 2.0);
    let max_width = max_width.max(TAB_MIN_WIDTH);
    let max_text_width = (max_width - total_extra.x).max(8.0);
    // Measure the natural width without a limit first; only re-lay out with an ellipsis when it exceeds the cap.
    // Do not decide by "whether the truncated result exactly fills the cap": the ellipsis makes it narrower than the cap.
    let natural = egui::WidgetText::from(text.clone()).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let truncated = natural.size().x > max_text_width;
    let galley = if truncated {
        egui::WidgetText::from(text).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            max_text_width,
            egui::TextStyle::Button,
        )
    } else {
        natural
    };
    let width = (galley.size().x + total_extra.x).clamp(TAB_MIN_WIDTH, max_width);
    let height = (galley.size().y + total_extra.y).max(ui.spacing().interact_size.y);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click_and_drag());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, selected);
        if !selected {
            // Unselected tabs get a faint wash of the theme's selection color over the panel
            // color, so tab boundaries stay visible without competing with the active tab.
            // Hover / focus paints its own stronger background on top of this.
            let theme = ui.visuals();
            let tint = mix_color(theme.selection.bg_fill, theme.panel_fill, 0.88);
            ui.painter().rect(
                rect.expand(visuals.expansion),
                visuals.rounding,
                tint,
                egui::Stroke::NONE,
            );
        }
        if selected || response.hovered() || response.highlighted() || response.has_focus() {
            ui.painter().rect(
                rect.expand(visuals.expansion),
                visuals.rounding,
                visuals.weak_bg_fill,
                visuals.bg_stroke,
            );
        }
        // Left-aligned and vertically centered text, matching selectable_label's look.
        let text_pos = egui::pos2(
            rect.left() + padding.x,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, visuals.text_color());
    }
    if truncated {
        response.on_hover_text(full_title)
    } else {
        response
    }
}

/// Generate a non-colliding path for a paste target, following Explorer naming:
/// prefer "name - copy", then "name - copy (2)", "(3)"... if still colliding.
/// Mix two colors by ratio (t=0 gives from, t=1 gives to),
/// used to derive the ghosted selection color for "unfocused" state, adapting to light/dark themes automatically.
pub(crate) fn mix_color(from: egui::Color32, to: egui::Color32, t: f32) -> egui::Color32 {
    let blend = |a: u8, b: u8| -> u8 {
        ((a as f32 * (1.0 - t) + b as f32 * t).round().clamp(0.0, 255.0)) as u8
    };
    egui::Color32::from_rgb(
        blend(from.r(), to.r()),
        blend(from.g(), to.g()),
        blend(from.b(), to.b()),
    )
}

/// Right padding of the address bar (breadcrumb / input) so long paths do not touch the pane's right edge.
pub(crate) const ADDRESS_BAR_RIGHT_GAP: f32 = 8.0;

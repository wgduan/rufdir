//! 通用界面部件：无边框按钮、图标按钮尺寸、标签宽度与配色混合。

use crate::prelude::*;
use crate::*;

/// 让此后添加到 `ui` 的按钮「静止时无底色、无边框」，只有悬停/按下时才浮出。
///
/// egui 的 `Button` 会按 `style.interact(&response)` 取视觉：未交互时用
/// `widgets.inactive`，悬停时用 `widgets.hovered`，按下用 `widgets.active`。
/// 所以只要把 `inactive` 的底色与描边抹成透明，就得到"悬停才出现"的效果，
/// 而不必放弃 `Button` 自带的对齐、图标、点击区域与文字颜色。
pub(crate) fn hide_idle_button_frame(ui: &mut egui::Ui) {
    let widgets = &mut ui.style_mut().visuals.widgets;
    widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    widgets.inactive.bg_stroke = egui::Stroke::NONE;
}

/// 把一个按钮的响应往右平移自身的宽度，让随后弹出的菜单落在按钮右侧而不是正下方。
///
/// `popup_below_widget` 用 `rect.left_bottom()` 决定落点，所以只改 `rect` 就够；
/// `interact_rect` 保持原样，"点按钮关菜单 / 点别处关菜单"的判断不受影响。
pub(crate) fn anchor_to_the_right(response: &egui::Response, gap: f32) -> egui::Response {
    let mut anchor = response.clone();
    anchor.rect = anchor.rect.translate(egui::vec2(anchor.rect.width() + gap, 0.0));
    anchor
}

/// 方形图标按钮的边长：按钮文字行高加上下内边距，与 [`svg_icon_button`]
/// 实际绘制出来的方块一致。侧栏收起时按这个尺寸算宽度。
pub(crate) fn icon_button_side(ui: &egui::Ui) -> f32 {
    ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y
}

/// 侧栏小标题：图标 + 粗体文字。
///
/// 图标与文字之间用比按钮间距更紧的 4px，读起来是一个整体；画完就把间距还原，
/// 后面紧跟的按钮（比如「驱动器」右侧的刷新）仍按原来的间距排。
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

/// 文件列表栏标签按钮的宽度上限：标题过长时用「…」截断，不再撑宽整行。
pub(crate) const TAB_MAX_WIDTH: f32 = 220.0;

/// 文件列表栏标签按钮的宽度下限：标题很短时也留出足够的点击区域。
pub(crate) const TAB_MIN_WIDTH: f32 = 96.0;

/// 标签行右侧给「双击新建标签」留的空白宽度。
pub(crate) const TAB_BAR_TAIL_GAP: f32 = 48.0;

/// 按分栏宽度与标签数量算出单个标签的宽度上限。
///
/// 上限先取 [`TAB_MAX_WIDTH`]，再按 "可用宽度均分给每个标签" 收紧，
/// 这样标签多的时候整行仍能放下、不会顶出分栏右边界；同时不低于
/// [`TAB_MIN_WIDTH`]，保证标签不会被压到点不中。
pub(crate) fn tab_width_limit(bar_width: f32, tab_count: usize) -> f32 {
    let share = (bar_width - TAB_BAR_TAIL_GAP) / tab_count.max(1) as f32;
    share.clamp(TAB_MIN_WIDTH, TAB_MAX_WIDTH)
}

/// 文件列表栏的标签按钮。
///
/// 视觉效果与 `ui.selectable_label` 一致（选中/悬停/按下时才画底色与边框），
/// 但宽度被限制在 [`TAB_MIN_WIDTH`] 与 `max_width` 之间：
/// 太短的标题不会缩成不好点的窄条，太长的标题用省略号截断而不是越拖越宽，
/// 被截断时悬停显示完整标题。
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
    // 先用不限宽的方式量一下自然宽度，超过上限才重新排一份带省略号的。
    // 不能反过来用"截断结果是否正好占满"判断：省略号会让结果比上限窄一截。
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
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, selected);
        if selected || response.hovered() || response.highlighted() || response.has_focus() {
            ui.painter().rect(
                rect.expand(visuals.expansion),
                visuals.rounding,
                visuals.weak_bg_fill,
                visuals.bg_stroke,
            );
        }
        // 文字左对齐、垂直居中，与 selectable_label 的观感保持一致。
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

/// 为粘贴目标生成不重名的路径，命名规则与 Windows 资源管理器一致：
/// 已存在时优先使用"名称 - 副本"，再冲突则用"名称 - 副本 (2)"、"(3)"……
/// 按比例混合两个颜色（t=0 取 from，t=1 取 to），
/// 用于生成"失去焦点"状态的淡化选中色，且自动适配明暗主题。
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

/// 地址栏（面包屑 / 输入框）右侧留白，避免长路径直接顶到分栏右边界。
pub(crate) const ADDRESS_BAR_RIGHT_GAP: f32 = 8.0;

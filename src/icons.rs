//! Icons: SVG texture cache, built-in icon SVG loading and static icon drawing.

use crate::prelude::*;
use crate::*;

/// Texture for a toolbar icon button: read from `resources/icons/<name>.svg` and rasterize into an alpha texture.
/// Generated at the actual on-screen pixel size and drawn 1:1, so it stays crisp at small font sizes; the texture only
/// carries transparency, and color is applied when drawing, so dark / light themes share one texture.
pub(crate) fn ui_icon_texture(
    ctx: &egui::Context,
    cache: &mut HashMap<String, (u32, egui::TextureHandle)>,
    name: &str,
    px: u32,
) -> egui::TextureHandle {
    if let Some((cached_px, texture)) = cache.get(name) {
        if *cached_px == px {
            return texture.clone();
        }
    }
    let mask = svg_icon::rasterize(&load_icon_svg(name), px);
    let mut image = egui::ColorImage::new(
        [px as usize, px as usize],
        egui::Color32::TRANSPARENT,
    );
    for (pixel, alpha) in image.pixels.iter_mut().zip(mask) {
        *pixel = egui::Color32::from_white_alpha(alpha);
    }
    let texture = ctx.load_texture(
        format!("ui-icon:{name}:{px}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    cache.insert(name.to_string(), (px, texture.clone()));
    texture
}

/// Prefer `resources/icons/<name>.svg` on disk (icon edits need no rebuild),
/// falling back to the compile-time embedded copy if not found.
pub(crate) fn load_icon_svg(name: &str) -> String {
    let file = format!("{name}.svg");
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("resources/icons"));
            dirs.push(dir.join("../../resources/icons"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("resources/icons"));
    }
    for dir in dirs {
        if let Ok(text) = std::fs::read_to_string(dir.join(&file)) {
            return text;
        }
    }
    match name {
        "bw" => include_str!("../resources/icons/bw.svg").to_string(),
        "left-right" => include_str!("../resources/icons/left-right.svg").to_string(),
        "up-down" => include_str!("../resources/icons/up-down.svg").to_string(),
        "preview" => include_str!("../resources/icons/preview.svg").to_string(),
        "add-panel" => include_str!("../resources/icons/add-panel.svg").to_string(),
        "remove-panel" => include_str!("../resources/icons/remove-panel.svg").to_string(),
        "refresh" => include_str!("../resources/icons/refresh.svg").to_string(),
        "folder" => include_str!("../resources/icons/folder.svg").to_string(),
        "drive" => include_str!("../resources/icons/drive.svg").to_string(),
        "sidebar" => include_str!("../resources/icons/sidebar.svg").to_string(),
        "favorites" => include_str!("../resources/icons/favorites.svg").to_string(),
        "setting" => include_str!("../resources/icons/setting.svg").to_string(),
        "about" => include_str!("../resources/icons/about.svg").to_string(),
        "star" => include_str!("../resources/icons/star.svg").to_string(),
        _ => String::new(),
    }
}

/// "Decorative icon" that only draws the icon: no background or border, not interactive, placed before a title.
/// Uses the same `strong_text_color` as the title text, so it looks like part of the bold label.
pub(crate) fn svg_icon_still(
    ui: &mut egui::Ui,
    cache: &mut HashMap<String, (u32, egui::TextureHandle)>,
    name: &str,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let px = (size * ui.ctx().pixels_per_point())
        .round()
        .clamp(8.0, 256.0) as u32;
    let texture = ui_icon_texture(ui.ctx(), cache, name, px);
    let tint = ui.visuals().strong_text_color();
    ui.painter().image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
}

/// Square icon button. By default only the icon itself: no background or border; the button background and border
/// appear on hover; when `selected` is true the selection background is kept so mutually exclusive states such as
/// "current layout" remain visible.
pub(crate) fn svg_icon_button(
    ui: &mut egui::Ui,
    cache: &mut HashMap<String, (u32, egui::TextureHandle)>,
    name: &str,
    selected: bool,
) -> egui::Response {
    let side = icon_button_side(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let interaction = ui.style().interact(&response);
    let tint = if selected {
        ui.visuals().selection.stroke.color
    } else {
        interaction.fg_stroke.color
    };
    // Draw background and border only on hover (including press); fully transparent at rest.
    let (fill, stroke) = if selected {
        let selection = ui.visuals().selection;
        (selection.bg_fill, selection.stroke)
    } else if response.hovered() {
        (interaction.weak_bg_fill, interaction.bg_stroke)
    } else {
        (egui::Color32::TRANSPARENT, egui::Stroke::NONE)
    };
    let inner = (side - 4.0).max(6.0);
    let px = (inner * ui.ctx().pixels_per_point()).round().clamp(8.0, 256.0) as u32;
    let texture = ui_icon_texture(ui.ctx(), cache, name, px);
    let painter = ui.painter();
    if fill != egui::Color32::TRANSPARENT || stroke != egui::Stroke::NONE {
        painter.rect(rect, interaction.rounding, fill, stroke);
    }
    painter.image(
        texture.id(),
        egui::Rect::from_center_size(rect.center(), Vec2::splat(inner)),
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
    response
}

/// Window / taskbar icon: the trimmed `rufdir.png` (256x256 with alpha) is embedded directly.
/// No runtime dependency on the resources directory, and the portable release needs no extra icon file.
pub(crate) fn app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../resources/icons/rufdir.png");
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

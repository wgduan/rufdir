//! Sidebar: drives / favorites in expanded and collapsed (rail) states.

use crate::prelude::*;
use crate::*;

/// Default width of the expanded sidebar in logical pixels.
pub(crate) const SIDEBAR_DEFAULT_WIDTH: f32 = 230.0;
const SIDEBAR_MIN_WIDTH: f32 = 140.0;
const SIDEBAR_MAX_RATIO: f32 = 0.45;

/// Keep a dragged sidebar width usable: never narrower than the headings, and leave the file panes
/// at least half of the window even when the user drags far to the right.
pub(crate) fn clamp_sidebar_width(width: f32, available_width: f32) -> f32 {
    let max_width = (available_width * SIDEBAR_MAX_RATIO).max(SIDEBAR_MIN_WIDTH);
    width.clamp(SIDEBAR_MIN_WIDTH, max_width)
}

/// Slot where a dragged favorite would be inserted: before the first row whose center is below the pointer.
pub(crate) fn favorite_insert_at(rects: &[egui::Rect], pointer: egui::Pos2) -> usize {
    for (index, rect) in rects.iter().enumerate() {
        if pointer.y < rect.center().y {
            return index;
        }
    }
    rects.len()
}

impl FileExplorerApp {
    pub(crate) fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            sidebar_heading(ui, &mut self.ui_icons, "drive", crate::tr("Drives"));
            // Same style as the address bar refresh button: borderless at rest, highlighted on hover.
            // scope() keeps the style change from leaking into the drive list below.
            ui.scope(|ui| {
                hide_idle_button_frame(ui);
                if ui
                    .button("⟳")
                    .on_hover_text(crate::tr("Refresh drives"))
                    .clicked()
                {
                    self.request_drive_refresh();
                    self.last_drive_refresh = Instant::now();
                }
            });
        });
        let drive_height = (ui.available_height() * 0.42).max(140.0);

        let mut drive_path = None;
        // Clone the drive list: we need to write the shell_icons cache while iterating, so we cannot also borrow self.drives.
        let drives = self.drives.clone();
        ScrollArea::vertical()
            .id_salt("drives_scroll")
            .max_height(drive_height)
            .show(ui, |ui| {
                // Drive buttons have no background or border at rest; they appear on hover.
                hide_idle_button_frame(ui);
                for drive in &drives {
                    // Brief description: C: 124GB/500GB (free/total).
                    let label_name = drive.name.trim_end_matches('\\');
                    let text = if drive.total > 0 {
                        format!(
                            "{} {}/{}",
                            label_name,
                            format_capacity(drive.free),
                            format_capacity(drive.total)
                        )
                    } else {
                        crate::tf!("{} capacity unknown", label_name)
                    };
                    // The button fills the sidebar width; the drive's system icon precedes the text (built-in disk icon if unavailable).
                    let row_width = ui.available_width();
                    let drive_root = PathBuf::from(&drive.name);
                    let image = match self.shell_icon(ui.ctx(), &drive_root) {
                        Some(texture) => egui::Image::new(&texture),
                        None => {
                            let fallback =
                                ui_icon_texture(ui.ctx(), &mut self.ui_icons, "drive", 16);
                            egui::Image::new(&fallback)
                                .tint(egui::Color32::from_rgb(0x9A, 0xA6, 0xB2))
                        }
                    };
                    let response = ui
                        .add(
                            egui::Button::image_and_text(
                                image.fit_to_exact_size(egui::vec2(16.0, 16.0)),
                                text,
                            )
                            .min_size(egui::vec2(row_width, ui.spacing().interact_size.y)),
                        )
                        .on_hover_text(if drive.total > 0 {
                            crate::tf!("{}  {}  total {} · free {}", drive.name,
                                drive.kind,
                                format_bytes(drive.total),
                                format_bytes(drive.free))
                        } else {
                            crate::tf!("{}  {}  capacity unknown", drive.name, drive.kind)
                        });
                    if response.clicked() {
                        drive_path = Some(PathBuf::from(&drive.name));
                    }
                    let used = if drive.total > 0 {
                        (drive.total.saturating_sub(drive.free)) as f32 / drive.total as f32
                    } else {
                        0.0
                    };
                    // Capacity indicator: textless thin bar, placed just below the button.
                    let prev_spacing = ui.spacing().item_spacing.y;
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(
                        ProgressBar::new(used.clamp(0.0, 1.0))
                            .desired_width(row_width)
                            .desired_height(3.0)
                            .animate(false),
                    );
                    ui.spacing_mut().item_spacing.y = prev_spacing;
                    // Leave a gap after the indicator to distinguish adjacent drives.
                    ui.add_space(10.0);
                }
            });
        if let Some(path) = drive_path {
            self.navigate_active(path);
        }

        ui.separator();
        ui.horizontal(|ui| {
            sidebar_heading(ui, &mut self.ui_icons, "favorites", crate::tr("Favorites")).on_hover_text(crate::tf!("Config file: {}", config_path()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| crate::tr("(no config directory available)").to_string())));
        });

        let mut favorite_path = None;
        let mut remove_favorite = None;
        let mut rename_request: Option<(usize, PathBuf, String)> = None;
        // The editor's text and focus request are kept locally while the favorites list is borrowed.
        let mut rename_edit = self.favorite_rename.as_ref().map(|rename| {
            (
                rename.path.clone(),
                rename.name.clone(),
                rename.focus_pending,
            )
        });
        // Clone a copy to avoid mutually borrowing while iterating favorites and writing the shell_icons cache.
        let favorites = self.favorites.clone();
        // Reordering is driven by the raw pointer position so that the drop slot can be computed
        // even when the pointer is over another row of the list.
        let (pointer_pos, pointer_down, pointer_released) = ui.ctx().input(|input| {
            (
                input.pointer.latest_pos(),
                input.pointer.primary_down(),
                input.pointer.primary_released(),
            )
        });
        let escape = ui.ctx().input(|input| input.key_pressed(egui::Key::Escape));
        if self.favorite_drag_from.is_some()
            && (escape || (!pointer_down && !pointer_released))
        {
            self.favorite_drag_from = None;
        }
        let mut favorite_rects: Vec<egui::Rect> = Vec::with_capacity(favorites.len());
        ScrollArea::vertical()
            .id_salt("favorites_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Favorite items likewise have no background or border at rest and appear on hover.
                hide_idle_button_frame(ui);
                for (index, (label, path)) in favorites.iter().enumerate() {
                    // Item buttons fill the sidebar width; the remove entry is kept only in the title bar as "-".
                    let row_width = ui.available_width();
                    // In-place editor replaces the original row while renaming this favorite.
                    if rename_edit
                        .as_ref()
                        .map_or(false, |(target, _, _)| target == path)
                    {
                        let (_, edit, focus_pending) = rename_edit
                            .as_mut()
                            .expect("rename target was checked above");
                        let field = ui.add(
                            egui::TextEdit::singleline(edit)
                                .id(egui::Id::new(("favorite_rename", path)))
                                .desired_width(row_width)
                                .margin(egui::vec2(4.0, 2.0)),
                        );
                        favorite_rects.push(field.rect);
                        if *focus_pending {
                            field.request_focus();
                            if let Some(mut state) =
                                egui::text_edit::TextEditState::load(ui.ctx(), field.id)
                            {
                                state
                                    .cursor
                                    .set_char_range(Some(egui::text::CCursorRange::two(
                                        egui::text::CCursor::new(0),
                                        egui::text::CCursor::new(edit.chars().count()),
                                    )));
                                state.store(ui.ctx(), field.id);
                            }
                            *focus_pending = false;
                        }
                        continue;
                    }
                    let image = match self.shell_icon(ui.ctx(), path) {
                        // System icons are already colored, so display them as-is.
                        Some(texture) => egui::Image::new(&texture),
                        // When a system icon is unavailable, fall back to the built-in folder icon tinted warm yellow.
                        None => {
                            let fallback =
                                ui_icon_texture(ui.ctx(), &mut self.ui_icons, "folder", 16);
                            egui::Image::new(&fallback)
                                .tint(egui::Color32::from_rgb(0xE8, 0xB4, 0x44))
                        }
                    };
                    let response = ui.add(
                        egui::Button::image_and_text(
                            image.fit_to_exact_size(egui::vec2(16.0, 16.0)),
                            label.as_str(),
                        )
                        .min_size(egui::vec2(row_width, ui.spacing().interact_size.y))
                        .sense(egui::Sense::click_and_drag()),
                    );
                    favorite_rects.push(response.rect);
                    if response.drag_started() {
                        self.favorite_drag_from = Some(index);
                        // A favorite drag must not leave a file-transfer payload behind.
                        self.drag_payload = None;
                    }
                    if response.clicked() {
                        // When a directory has been moved/deleted, give a clear hint instead of letting navigation report
                        // a generic "The system cannot find the path specified".
                        if path.is_dir() {
                            favorite_path = Some(path.clone());
                        } else {
                            self.set_alert(crate::tf!("Favorite folder no longer exists: {}", path.display()));
                        }
                    }
                    // Context menu: rename or remove this favorite item.
                    response.context_menu(|ui| {
                        if ui.button(crate::tr("Rename")).clicked() {
                            rename_request = Some((index, path.clone(), label.clone()));
                            ui.close_menu();
                        }
                        if ui.button(crate::tr("Remove")).clicked() {
                            remove_favorite = Some(path.clone());
                            ui.close_menu();
                        }
                    });
                }
                // Draw a line at the insertion slot during a drag; hide it when the item would not move.
                if let (Some(from), Some(pos)) = (self.favorite_drag_from, pointer_pos) {
                    let insert = favorite_insert_at(&favorite_rects, pos);
                    if insert != from && insert != from + 1 {
                        let target = favorite_rects.get(insert).or_else(|| favorite_rects.last());
                        if let Some(rect) = target {
                            let y = if insert < favorite_rects.len() {
                                rect.top() - 1.0
                            } else {
                                rect.bottom() + 1.0
                            };
                            ui.painter().hline(
                                egui::Rangef::new(rect.left(), rect.right()),
                                y,
                                egui::Stroke::new(2.0_f32, ui.visuals().selection.stroke.color),
                            );
                        }
                    }
                }
            });
        if let Some((_, name, focus_pending)) = rename_edit {
            if let Some(state) = self.favorite_rename.as_mut() {
                state.name = name;
                state.focus_pending = focus_pending;
            }
        }
        if let Some((index, path, label)) = rename_request {
            self.begin_favorite_rename(index, path, label);
        }
        if pointer_released {
            if let (Some(from), Some(pos)) = (self.favorite_drag_from.take(), pointer_pos) {
                let insert = favorite_insert_at(&favorite_rects, pos);
                if Self::reorder_favorite(&mut self.favorites, from, insert) {
                    self.set_info(
                        crate::tr("Favorite order updated").to_string(),
                    );
                    self.persist_config();
                }
            }
        }
        if let Some(path) = favorite_path {
            self.navigate_active(path);
        }
        if let Some(path) = remove_favorite {
            self.remove_favorite_path(&path);
        }
    }

    /// Collapsed sidebar: a vertical tool bar only one icon button wide.
    ///
    /// The drives list and favorites each collapse into one button that opens a list menu; choosing an item
    /// switches the active pane to that directory. `vertical_centered` centers the icon in the narrow strip,
    /// and `popup_below_widget` hangs the menu directly below the button.
    pub(crate) fn draw_sidebar_rail(&mut self, ui: &mut egui::Ui) {
        // Clone a copy: while iterating we may need to write fields other than shell_icons, so we cannot also borrow self.drives.
        let drives = self.drives.clone();
        let favorites = self.favorites.clone();

        let mut drive_target: Option<PathBuf> = None;
        let mut refresh = false;
        let mut favorite_target: Option<PathBuf> = None;
        let mut missing_favorite: Option<PathBuf> = None;

        ui.vertical_centered(|ui| {
            ui.add_space(2.0);

            // ── Drives ──────────────────────────────────────────────
            let drives_id = ui.make_persistent_id("rail_drives_popup");
            let drives_open = ui.memory(|memory| memory.is_popup_open(drives_id));
            let drives_button = svg_icon_button(
                ui,
                &mut self.ui_icons,
                "drive",
                drives_open,
            )
            .on_hover_text(crate::tr("Drive list"));
            if drives_button.clicked() {
                ui.memory_mut(|memory| memory.toggle_popup(drives_id));
            }
            // The rail is too narrow, so the menu must open to the right of the button; otherwise it covers the
            // favorites button below and you would have to click empty space first to switch menus. Only move rect
            // (which decides where the menu appears), not interact_rect, so hit testing stays the same. The gap must
            // also cover the separator to the button's right (item_spacing + line width), or the menu's left edge sits on it.
            let drives_anchor = anchor_to_the_right(&drives_button, ui.spacing().item_spacing.x * 2.0);
            egui::popup_below_widget(
                ui,
                drives_id,
                &drives_anchor,
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    ui.set_min_width(210.0);
                    for drive in &drives {
                        let label_name = drive.name.trim_end_matches('\\');
                        let text = if drive.total > 0 {
                            format!(
                                "{}  {}/{}",
                                label_name,
                                format_capacity(drive.free),
                                format_capacity(drive.total)
                            )
                        } else {
                            crate::tf!("{}  capacity unknown", label_name)
                        };
                        if ui.button(text).on_hover_text(&drive.name).clicked() {
                            drive_target = Some(PathBuf::from(&drive.name));
                        }
                    }
                    ui.separator();
                    if ui.button(crate::tr("Refresh drive list")).clicked() {
                        refresh = true;
                    }
                },
            );

            ui.add_space(6.0);

            // ── Favorites ──────────────────────────────────────────────
            let favorites_id = ui.make_persistent_id("rail_favorites_popup");
            let favorites_open = ui.memory(|memory| memory.is_popup_open(favorites_id));
            let favorites_button =
                svg_icon_button(ui, &mut self.ui_icons, "favorites", favorites_open)
                    .on_hover_text(crate::tr("Favorites (tooltip)"));
            if favorites_button.clicked() {
                ui.memory_mut(|memory| memory.toggle_popup(favorites_id));
            }
            let favorites_anchor =
                anchor_to_the_right(&favorites_button, ui.spacing().item_spacing.x * 2.0);
            egui::popup_below_widget(
                ui,
                favorites_id,
                &favorites_anchor,
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    ui.set_min_width(210.0);
                    if favorites.is_empty() {
                        ui.add_enabled(false, egui::Button::new(crate::tr("(Favorites is empty)")));
                    }
                    for (label, path) in &favorites {
                        if ui
                            .button(label.as_str())
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            // When the directory does not exist, do not navigate; let the caller explain it in the status bar.
                            if path.is_dir() {
                                favorite_target = Some(path.clone());
                            } else {
                                missing_favorite = Some(path.clone());
                            }
                        }
                    }
                },
            );
        });

        if refresh {
            self.request_drive_refresh();
            self.last_drive_refresh = Instant::now();
        }
        if let Some(path) = drive_target {
            self.navigate_active(path);
        }
        if let Some(path) = favorite_target {
            self.navigate_active(path);
        }
        if let Some(path) = missing_favorite {
            self.set_alert(crate::tf!("Favorite folder no longer exists: {}", path.display()));
        }
    }

    /// Directory/drive icon: get the real icon (16x16) through the Windows Shell, cached by path;
    /// cache `None` when unavailable and fall back to the built-in icon when drawing.
    pub(crate) fn shell_icon(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
    ) -> Option<egui::TextureHandle> {
        let key = path.to_string_lossy().into_owned();
        if let Some(cached) = self.shell_icons.get(&key) {
            return cached.clone();
        }
        let texture = windows_icons::icon_rgba(path).and_then(|(rgba, width, height)| {
            if width == 0 || height == 0 || rgba.len() != width * height * 4 {
                return None;
            }
            let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
            Some(ctx.load_texture(
                format!("shell-icon:{key}"),
                image,
                egui::TextureOptions::LINEAR,
            ))
        });
        self.shell_icons.insert(key, texture.clone());
        texture
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn sidebar_width_is_clamped_to_window() {
        assert_eq!(clamp_sidebar_width(SIDEBAR_DEFAULT_WIDTH, 1150.0), 230.0);
        assert_eq!(clamp_sidebar_width(20.0, 1150.0), 140.0);
        assert_eq!(clamp_sidebar_width(1000.0, 1150.0), 517.5);
        // A very narrow window still leaves the sidebar at its minimum.
        assert_eq!(clamp_sidebar_width(1000.0, 200.0), 140.0);
    }
}

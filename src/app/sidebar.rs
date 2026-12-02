//! 侧栏：展开态与收起态（rail）的驱动器 / 收藏栏。

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    pub(crate) fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            sidebar_heading(ui, &mut self.ui_icons, "drive", crate::tr("Drives", "驱动器"));
            if svg_icon_button(ui, &mut self.ui_icons, "refresh", false)
                .on_hover_text(crate::tr("Refresh drives", "刷新驱动器"))
                .clicked()
            {
                self.drives = refresh_drives();
                self.last_drive_refresh = Instant::now();
            }
        });
        let drive_height = (ui.available_height() * 0.42).max(140.0);

        let mut drive_path = None;
        // 克隆一份驱动器清单：遍历期间要写 shell_icons 缓存，不能同时借住 self.drives。
        let drives = self.drives.clone();
        ScrollArea::vertical()
            .id_salt("drives_scroll")
            .max_height(drive_height)
            .show(ui, |ui| {
                // 驱动器按钮静止时无底无框，悬停才浮出。
                hide_idle_button_frame(ui);
                for drive in &drives {
                    // 简略描述：C: 124GB/500GB（剩余/总容量）。
                    let label_name = drive.name.trim_end_matches('\\');
                    let text = if drive.total > 0 {
                        format!(
                            "{} {}/{}",
                            label_name,
                            format_capacity(drive.free),
                            format_capacity(drive.total)
                        )
                    } else {
                        crate::tf!("{} capacity unknown", "{} 容量未知", label_name)
                    };
                    // 按钮撑满侧栏宽度；文字前带该盘符的系统图标（取不到用内置磁盘图标）。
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
                            crate::tf!("{}  {}  total {} · free {}", "{}  {}  共 {} · 剩余 {}", drive.name,
                                drive.kind,
                                format_bytes(drive.total),
                                format_bytes(drive.free))
                        } else {
                            crate::tf!("{}  {}  capacity unknown", "{}  {}  容量未知", drive.name, drive.kind)
                        });
                    if response.clicked() {
                        drive_path = Some(PathBuf::from(&drive.name));
                    }
                    let used = if drive.total > 0 {
                        (drive.total.saturating_sub(drive.free)) as f32 / drive.total as f32
                    } else {
                        0.0
                    };
                    // 容量指示器：无文字、细条状，紧贴按钮下方。
                    let prev_spacing = ui.spacing().item_spacing.y;
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(
                        ProgressBar::new(used.clamp(0.0, 1.0))
                            .desired_width(row_width)
                            .desired_height(3.0)
                            .animate(false),
                    );
                    ui.spacing_mut().item_spacing.y = prev_spacing;
                    // 指示器之后留出间隙，区分相邻驱动器。
                    ui.add_space(10.0);
                }
            });
        if let Some(path) = drive_path {
            self.navigate_active(path);
        }

        ui.separator();
        ui.horizontal(|ui| {
            sidebar_heading(ui, &mut self.ui_icons, "favorites", crate::tr("Favorites", "收藏栏")).on_hover_text(crate::tf!("Config file: {}", "配置文件：{}", config_path()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| crate::tr("(no config directory available)", "（无可用配置目录）").to_string())));
        });

        let mut favorite_path = None;
        let mut remove_favorite = None;
        // 克隆一份，避免「遍历 favorites」与「写 shell_icons 缓存」互相借住。
        let favorites = self.favorites.clone();
        ScrollArea::vertical()
            .id_salt("favorites_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // 收藏条目同样静止无底无框，悬停才浮出。
                hide_idle_button_frame(ui);
                for (label, path) in &favorites {
                    // 条目按钮撑满侧栏宽度；删除入口只保留标题栏的「-」。
                    let row_width = ui.available_width();
                    let image = match self.shell_icon(ui.ctx(), path) {
                        // 系统图标本身是彩色的，直接原样显示。
                        Some(texture) => egui::Image::new(&texture),
                        // 取不到系统图标时退回内置文件夹图标，染成暖黄色。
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
                        .min_size(egui::vec2(row_width, ui.spacing().interact_size.y)),
                    );
                    if response.clicked() {
                        // 目录已被移动/删除时给出明确提示，而不是让导航去报
                        // 一个笼统的「系统找不到指定的路径」。
                        if path.is_dir() {
                            favorite_path = Some(path.clone());
                        } else {
                            self.set_alert(crate::tf!("Favorite folder no longer exists: {}", "收藏的目录已不存在：{}", path.display()));
                        }
                    }
                    // 右键菜单：移除该收藏条目。
                    response.context_menu(|ui| {
                        if ui.button(crate::tr("Remove", "移除")).clicked() {
                            remove_favorite = Some(path.clone());
                            ui.close_menu();
                        }
                    });
                }
            });
        if let Some(path) = favorite_path {
            self.navigate_active(path);
        }
        if let Some(path) = remove_favorite {
            self.remove_favorite_path(&path);
        }
    }

    /// 收起状态的侧栏：只剩一个图标按钮宽的竖向工具条。
    ///
    /// 驱动器列表和收藏栏各自收成一个按钮，点开才弹出列表菜单；菜单项
    /// 点了就把当前活动分栏切到那个目录。布局用 `vertical_centered` 让
    /// 图标在窄条里居中，菜单用 `popup_below_widget` 挂在按钮正下方。
    pub(crate) fn draw_sidebar_rail(&mut self, ui: &mut egui::Ui) {
        // 克隆一份：遍历期间可能要写 shell_icons 之外的字段，不能同时借住 self.drives。
        let drives = self.drives.clone();
        let favorites = self.favorites.clone();

        let mut drive_target: Option<PathBuf> = None;
        let mut refresh = false;
        let mut favorite_target: Option<PathBuf> = None;
        let mut missing_favorite: Option<PathBuf> = None;

        ui.vertical_centered(|ui| {
            ui.add_space(2.0);

            // ── 驱动器 ──────────────────────────────────────────────
            let drives_id = ui.make_persistent_id("rail_drives_popup");
            let drives_open = ui.memory(|memory| memory.is_popup_open(drives_id));
            let drives_button = svg_icon_button(
                ui,
                &mut self.ui_icons,
                "drive",
                drives_open,
            )
            .on_hover_text(crate::tr("Drive list", "驱动器列表"));
            if drives_button.clicked() {
                ui.memory_mut(|memory| memory.toggle_popup(drives_id));
            }
            // 竖条太窄，菜单必须弹在按钮右侧，否则会盖住下面的收藏按钮，
            // 想切到另一个菜单还得先点空白处。只挪 rect（决定菜单落点），
            // 不动 interact_rect，点击判定照旧。留出的间距还要盖住按钮右侧的
            // 分隔线（item_spacing + 线宽），否则菜单左边缘会压在那条线上。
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
                            crate::tf!("{}  capacity unknown", "{}  容量未知", label_name)
                        };
                        if ui.button(text).on_hover_text(&drive.name).clicked() {
                            drive_target = Some(PathBuf::from(&drive.name));
                        }
                    }
                    ui.separator();
                    if ui.button(crate::tr("Refresh drive list", "刷新驱动器列表")).clicked() {
                        refresh = true;
                    }
                },
            );

            ui.add_space(6.0);

            // ── 收藏栏 ──────────────────────────────────────────────
            let favorites_id = ui.make_persistent_id("rail_favorites_popup");
            let favorites_open = ui.memory(|memory| memory.is_popup_open(favorites_id));
            let favorites_button =
                svg_icon_button(ui, &mut self.ui_icons, "favorites", favorites_open)
                    .on_hover_text(crate::tr("Favorites", "收藏目录"));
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
                        ui.add_enabled(false, egui::Button::new(crate::tr("(Favorites is empty)", "（收藏栏为空）")));
                    }
                    for (label, path) in &favorites {
                        if ui
                            .button(label.as_str())
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            // 目录不存在时不直接导航，交给调用方在状态栏说明。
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
            self.drives = refresh_drives();
            self.last_drive_refresh = Instant::now();
        }
        if let Some(path) = drive_target {
            self.navigate_active(path);
        }
        if let Some(path) = favorite_target {
            self.navigate_active(path);
        }
        if let Some(path) = missing_favorite {
            self.set_alert(crate::tf!("Favorite folder no longer exists: {}", "收藏的目录已不存在：{}", path.display()));
        }
    }

    /// 目录/盘符图标：走 Windows 外壳取真实图标（16×16），按路径缓存；
    /// 取不到就缓存 `None`，绘制时退回内置图标。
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

//! 地址栏与面包屑：路径编辑、折叠层级菜单、拖拽落点。

use super::AddressOutcome;
use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// 面包屑 "…" 的层级下拉：列出被折叠的各级路径，点击即跳转。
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
            // 点在菜单外、也不在 "…" 上时关闭（点 "…" 本身不算外部）。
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
        let mut edit_focused = false;
        let mut edit_id = None;
        let mut edit_rect = None;
        let mut crumb_request: Option<(egui::Rect, Vec<(String, PathBuf)>)> = None;
        // 面包屑的每一级也是拖拽落点：拖到某一级就放进那个目录。
        let mut crumb_drops: Vec<(egui::Rect, PathBuf)> = Vec::new();
        {
            let tab = self.panes[pane_index].active_mut();
            ui.horizontal(|ui| {
                if ui.button("←").clicked() {
                    if let Err(error) = tab.back() {
                        message = Some(error.to_string());
                    }
                    activate = true;
                }
                if ui.button("→").clicked() {
                    if let Err(error) = tab.forward() {
                        message = Some(error.to_string());
                    }
                    activate = true;
                }
                if ui.button("↑").clicked() {
                    if let Err(error) = tab.go_up() {
                        message = Some(error.to_string());
                    }
                    activate = true;
                }
                if ui.button("⟳").clicked() {
                    if let Err(error) = tab.reload() {
                        message = Some(error.to_string());
                    }
                    activate = true;
                }
                if tab.path_editing {
                    // 输入框模式：右键面包屑进入，回车跳转，Esc 或点击别处取消。
                    // 右侧留 8px，与面包屑模式保持一致的右缩进。
                    let edit_width = (ui.available_width() - ADDRESS_BAR_RIGHT_GAP).max(120.0);
                    let response = ui.add(
                        TextEdit::singleline(&mut tab.path_input)
                            .desired_width(edit_width)
                            .hint_text(crate::tr("Enter a folder path and press Enter", "输入文件夹路径，回车跳转")),
                    );
                    if tab.path_edit_focus {
                        response.request_focus();
                        tab.path_edit_focus = false;
                    }
                    edit_focused = response.has_focus();
                    edit_id = Some(response.id);
                    edit_rect = Some(response.rect);
                    let enter = response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                    if enter {
                        let path = resolve_path(&tab.path_input, &tab.path);
                        match tab.navigate(path) {
                            Ok(()) => tab.path_editing = false,
                            Err(error) => message = Some(error.to_string()),
                        }
                        activate = true;
                    } else if escape || response.lost_focus() {
                        // 取消编辑，恢复显示当前路径的原始文本。
                        tab.path_editing = false;
                        tab.path_input = tab.path.to_string_lossy().into_owned();
                    }
                } else {
                    // 面包屑模式：逐段点击跳转，任意位置右键切换为输入框。
                    // 路径过长时优先保留末几级，前面的层级折叠成 "…"，点击 "…" 选择被折叠的层级。
                    // 右侧留一点缩进，不让地址栏直接顶到分栏右边界。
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
                        // 驱动器列表没有层级，地址栏只显示一个不可跳转的标题。
                        vec![(crate::tr("Drives", "驱动器").to_string(), PathBuf::new())]
                    } else {
                        breadcrumb_segments(&tab.path)
                    };
                    // 先排版好每一段，用于判断在可用宽度内能放下末几级。
                    let mut galleys = Vec::with_capacity(segments.len());
                    let mut widths = Vec::with_capacity(segments.len());
                    for (label, _) in &segments {
                        let galley = ui.fonts(|fonts| {
                            fonts.layout_no_wrap(label.clone(), font_id.clone(), text_color)
                        });
                        widths.push(galley.size().x + 8.0);
                        galleys.push(galley);
                    }
                    let separator_width = 14.0;
                    let ellipsis_galley = ui.fonts(|fonts| {
                        fonts.layout_no_wrap("…".to_string(), font_id.clone(), separator_color)
                    });
                    let ellipsis_width = ellipsis_galley.size().x + 10.0;
                    let avail = (rect.width() - 12.0).max(24.0);
                    let total: f32 = widths.iter().sum::<f32>()
                        + separator_width * segments.len().saturating_sub(1) as f32;
                    // first：仍然显示的第一段下标；ellipsis：前面有被折叠的层级。
                    let mut first = 0usize;
                    let mut ellipsis = total > avail;
                    if ellipsis {
                        let mut used = ellipsis_width;
                        first = segments.len();
                        let mut index = segments.len();
                        while index > 0 {
                            index -= 1;
                            // 至少保留最后一级，即使放不下也不能整条空着。
                            if first < segments.len() && used + widths[index] + separator_width > avail {
                                break;
                            }
                            used += widths[index] + separator_width;
                            first = index;
                        }
                        // 没有折叠任何层级时没必要显示 "…"。
                        ellipsis = first > 0;
                    }
                    let mut x = rect.left() + 6.0;
                    let mut nav_target: Option<PathBuf> = None;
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
                            .on_hover_text(crate::tf!("Expand {} collapsed path level(s)", "展开被折叠的 {} 级路径", first));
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
                        x += ellipsis_width;
                    }
                    for index in first..segments.len() {
                        let (_, target) = &segments[index];
                        if index > first || ellipsis {
                            ui.painter().text(
                                egui::pos2(x + 6.0, rect.center().y),
                                egui::Align2::CENTER_CENTER,
                                "›",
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
                        let response = ui.interact(
                            segment_rect,
                            egui::Id::new(("crumb", pane_index, index, target.clone())),
                            egui::Sense::click(),
                        );
                        if response.hovered() {
                            ui.painter().rect_filled(segment_rect, 3.0, hover_fill);
                        }
                        ui.painter().galley(
                            egui::pos2(x + 4.0, rect.center().y - galley.size().y * 0.5),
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
                    // 面包屑空白处右键同样切换到输入框。
                    if bar_response.secondary_clicked() {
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

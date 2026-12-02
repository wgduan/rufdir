//! 分栏绘制：地址栏、面包屑、文件列表与分栏布局。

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
            let mut select_tab = None;
            let mut close_tab = None;
            let mut add_tab = false;
            let mut add_favorite = None;
            let mut activate = false;
            {
                let pane = &self.panes[pane_index];
                // 先按分栏可用宽度与标签数量定出统一的宽度上限，避免后面的标签
                // 因为前面的标签已经占位而被越挤越窄。
                let bar_width = ui.available_width();
                let tab_max = tab_width_limit(bar_width, pane.tabs.len());
                ui.horizontal(|ui| {
                    for (index, tab) in pane.tabs.iter().enumerate() {
                        // 非当前分栏的标签背景淡化呈现"失去焦点"，但文字颜色不变；
                        // 当前分栏保持完整的选中高亮。
                        let label = match faded_tab_colors {
                            Some((normal_text, selected_text)) => {
                                let color = if index == pane.active {
                                    selected_text
                                } else {
                                    normal_text
                                };
                                egui::RichText::new(tab.title.as_str()).color(color)
                            }
                            None => egui::RichText::new(tab.title.as_str()),
                        };
                        let response =
                            tab_label(ui, label, tab.title.as_str(), index == pane.active, tab_max);
                        if response.clicked() {
                            select_tab = Some(index);
                            activate = true;
                        }
                        if response.middle_clicked() {
                            close_tab = Some(index);
                            activate = true;
                        }
                        // 右键标签：把该标签所在的文件夹加入收藏栏。
                        // 已在收藏栏中时给出禁用态提示，避免重复添加。
                        // 驱动器列表是虚拟视图，没有可收藏的目录。
                        let is_drives = tab.source == TabSource::Drives;
                        let already = is_drives || favorite_paths.iter().any(|item| item == &tab.path);
                        response.context_menu(|ui| {
                            let text = if is_drives {
                                crate::tr("The drive list cannot be added to favorites", "驱动器列表不能加入收藏")
                            } else if already {
                                crate::tr("Already in favorites", "已在收藏栏中")
                            } else {
                                crate::tr("Add to favorites", "添加到收藏栏")
                            };
                            if ui.add_enabled(!already, egui::Button::new(text)).clicked() {
                                add_favorite = Some(tab.path.clone());
                                ui.close_menu();
                            }
                        });
                    }
                    let blank_height = ui.spacing().interact_size.y;
                    let blank_width = ui.available_width().max(24.0);
                    let blank = ui.allocate_response(
                        Vec2::new(blank_width, blank_height),
                        egui::Sense::click(),
                    );
                    if blank.double_clicked() {
                        add_tab = true;
                        activate = true;
                    }
                    blank
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(crate::tr("Double-click to open a tab", "双击新建标签"));
                });
            }
            if activate {
                self.active_pane = pane_index;
            }
            if let Some(index) = select_tab {
                self.panes[pane_index].active = index;
            }
            if let Some(index) = close_tab {
                self.panes[pane_index].close_tab(index);
            }
            if let Some(path) = add_favorite {
                self.add_favorite_path(path);
            }
            if add_tab {
                self.panes[pane_index].new_tab_like_active();
            }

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

            let mut sort_column = None;
            {
                let tab = self.panes[pane_index].active_tab();
                ui.horizontal(|ui| {
                    if ui.button(tab.sort_label(SortColumn::Name, crate::tr("Name", "名称"))).clicked() {
                        sort_column = Some(SortColumn::Name);
                    }
                    if ui.button(tab.sort_label(SortColumn::Size, crate::tr("Size", "大小"))).clicked() {
                        sort_column = Some(SortColumn::Size);
                    }
                    if ui.button(tab.sort_label(SortColumn::Modified, crate::tr("Modified", "修改时间"))).clicked() {
                        sort_column = Some(SortColumn::Modified);
                    }
                    // 项目数量与选中信息统一由分栏底部状态栏展示，这里不再重复。
                });
            }
            if let Some(column) = sort_column {
                self.panes[pane_index].active_mut().toggle_sort(column);
            }
            ui.separator();

            let mut icon_specs = Vec::new();
            {
                let tab = self.panes[pane_index].active_tab();
                let mut seen = HashSet::new();
                for entry in &tab.entries {
                    let key = icon_key(entry);
                    if seen.insert(key.clone()) {
                        icon_specs.push((key, entry.path.clone()));
                    }
                }
            }
            // 真实图标交给后台线程提取；UI 线程只提交请求，不等待 Shell 调用。
            // 默认图标已经在 poll_icons 中加载，所以目录切换时不会卡顿。
            for (key, path) in icon_specs {
                if self.loaded_real_icons.contains(&key) || self.pending_icons.contains(&key) {
                    continue;
                }
                self.pending_icons.insert(key.clone());
                if self.icon_request_tx.send((key.clone(), path)).is_err() {
                    self.pending_icons.remove(&key);
                }
            }

            let mut open_path = None;
            let mut open_file = None;
            let mut context_target = None;
            let mut primary_index = None;
            let mut secondary_index = None;
            let mut clear_selection = false;
            let mut activate = false;
            // 拖拽：本帧开始的拖拽（源路径 + 悬浮标签）、是否本帧松手，
            // 以及本栏可用的落点（整栏背景 + 文件夹行/面包屑级别）。
            let mut drag_start: Option<(Vec<PathBuf>, String)> = None;
            let mut drag_released = false;
            let mut drop_zone: Option<(egui::Rect, PathBuf)> = None;
            let mut drop_targets: Vec<(egui::Rect, PathBuf)> = crumb_drops;
            // 点击时的修饰键：egui 事件里的修饰键在 Windows 上并不可靠，
            // 与快捷键保持一致，直接读取物理键盘状态。
            let (ctrl_click, shift_click) = ui.input(|input| {
                (
                    input.focused && windows_api::key_down(0x11),
                    input.focused && windows_api::key_down(0x10),
                )
            });
            // 排版缓存只在目录内容 / 缩放变化时重建，不再每帧重新量文字。
            // 先建缓存：底部状态栏要用缓存里的检索键统计过滤后的可见条数。
            {
                let tab = self.panes[pane_index].active_mut();
                tab.ensure_row_cache(ui);
            }
            // 分栏底部状态栏：先占住底部空间，再画文件列表。列表是
            // `auto_shrink([false,false])` 会吃掉整块剩余高度，否则状态栏会被顶出可视区。
            {
                let tab = self.panes[pane_index].active_tab();
                let item_count = tab.entries.len();
                let mut selected_count = 0usize;
                let mut selected_dirs = 0usize;
                let mut selected_bytes = 0u64;
                for &index in &tab.selected {
                    let Some(entry) = tab.entries.get(index) else {
                        continue;
                    };
                    selected_count += 1;
                    if entry.is_dir {
                        selected_dirs += 1;
                    } else {
                        selected_bytes += entry.size;
                    }
                }
                let text = if selected_count == 0 {
                    crate::tf!("{item_count} items", "{item_count} 个项目")
                } else if selected_dirs == 0 {
                    crate::tf!("{selected_count} items selected · total {} · {item_count} items in all", "已选中 {selected_count} 个项目 · 合计 {} · 共 {item_count} 个项目", format_bytes(selected_bytes))
                } else {
                    // 文件夹的大小不在这里统计（要递归遍历，代价太大），单独说明数量。
                    crate::tf!("{selected_count} items selected ({selected_dirs} folders) · files total {} · {item_count} items in all", "已选中 {selected_count} 个项目（含 {selected_dirs} 个文件夹）· 文件合计 {} · 共 {item_count} 个项目", format_bytes(selected_bytes))
                };

                // 快速过滤输入框只出现在「当前选中的文件列表栏」底部状态栏。
                let show_filter = is_active && self.filter_open;
                let query = if show_filter {
                    self.filter_query.to_lowercase()
                } else {
                    String::new()
                };
                let visible_count = if show_filter {
                    tab.row_cache.as_ref().map_or(0, |cache| {
                        cache
                            .rows
                            .iter()
                            .filter(|row| crate::filter_matches(&row.search_key, &query))
                            .count()
                    })
                } else {
                    item_count
                };
                let query_mut = &mut self.filter_query;
                let focus_pending = &mut self.filter_focus_pending;
                let edit_rect = &mut self.filter_edit_rect;
                let mut close_clicked = false;
                egui::TopBottomPanel::bottom(egui::Id::new(("pane_status", pane_index)))
                    .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(2.0, 2.0)))
                    .show_inside(ui, |ui| {
                        if show_filter {
                            ui.horizontal(|ui| {
                                let response = ui.add_sized(
                                    [170.0, 20.0],
                                    TextEdit::singleline(query_mut)
                                        .id(filter_edit_id())
                                        .hint_text(crate::tr("Filter files…", "过滤文件…")),
                                );
                                *edit_rect = Some(response.rect);
                                if *focus_pending {
                                    response.request_focus();
                                    *focus_pending = false;
                                }
                                if ui.small_button("×")
                                    .on_hover_text(crate::tr(
                                        "Close filter (Esc)",
                                        "关闭过滤（Esc）",
                                    ))
                                    .clicked()
                                {
                                    close_clicked = true;
                                }
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} / {}",
                                        visible_count, item_count
                                    ))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                            });
                        } else {
                            ui.label(
                                egui::RichText::new(text)
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                    });
                if close_clicked {
                    self.filter_open = false;
                    self.filter_query.clear();
                }
            }
            {
                let tab = self.panes[pane_index].active_tab();
                let icons = &self.icons;
                let cache = tab.row_cache.as_ref().expect("row cache");
                let rows = &cache.rows;
                let name_width = cache.name_width;
                let size_width = cache.size_width;
                let time_width = cache.time_width;

                // 内容宽度可以大于当前分栏宽度，由横向滚动条承载，分栏本身宽度不变。
                let viewport_width = ui.available_width();
                let content_width = (viewport_width).max(
                    name_width
                        + size_width
                        + time_width
                        + ui.spacing().item_spacing.x * 2.0
                        + 8.0,
                );

                // 本栏文件列表区（不含表头与底部状态栏）：拖拽落点判断用，
                // 也是拖拽时高亮的范围。驱动器列表是虚拟视图，不能作为落点。
                if tab.source == TabSource::Directory {
                    drop_zone = Some((ui.available_rect_before_wrap(), tab.path.clone()));
                }

                ScrollArea::both()
                    .id_salt(("files_scroll", pane_index))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(content_width);
                        // 用 interact 做空白区域的命中检测（不参与布局，
                        // 不会把文件表格挤到下方）。先注册，后加入的文件行
                        // 优先级更高，点击文件名仍然命中文件本身。
                        let background = ui.interact(
                            ui.available_rect_before_wrap(),
                            egui::Id::new(("files_background", pane_index)),
                            egui::Sense::click(),
                        );
                        if background.clicked() {
                            // 点击列表空白处取消全部选中（与 Windows 一致）。
                            clear_selection = true;
                        }
                        if background.secondary_clicked() {
                            clear_selection = true;
                            if let Some(pos) = background.interact_pointer_pos() {
                                context_target = Some((tab.path.clone(), pos, false));
                            }
                        }
                        // 每一行都按整行宽度自绘：选中/悬停时整行铺底色，
                        // 而不是只高亮文件名那一小截（与资源管理器一致）。
                        let row_height = ui.text_style_height(&egui::TextStyle::Button) + 6.0;
                        // 过滤只作用于当前激活栏；被隐藏的行不占位、不参与绘制与交互。
                        let filter_query = if is_active && self.filter_open {
                            self.filter_query.to_lowercase()
                        } else {
                            String::new()
                        };
                        let mut visible_index = 0usize;
                        for (index, row) in rows.iter().enumerate() {
                            if !crate::filter_matches(&row.search_key, &filter_query) {
                                continue;
                            }
                            let display_index = visible_index;
                            visible_index += 1;
                            let entry = &tab.entries[index];
                            let selected = tab.selected.contains(&index);
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(content_width, row_height),
                                egui::Sense::click_and_drag(),
                            );
                            let visuals = ui.visuals();
                            let background = if selected {
                                visuals.selection.bg_fill
                            } else if response.hovered() {
                                visuals.widgets.hovered.weak_bg_fill
                            } else if display_index % 2 == 1 {
                                visuals.faint_bg_color
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            if background != egui::Color32::TRANSPARENT {
                                ui.painter().rect_filled(rect, 2.0, background);
                            }

                            let text_color = if selected {
                                visuals.selection.stroke.color
                            } else if cut_paths.contains(&entry.path) {
                                // 剪切中的条目文字淡化。
                                mix_color(
                                    visuals.widgets.inactive.text_color(),
                                    visuals.panel_fill,
                                    0.62,
                                )
                            } else {
                                visuals.widgets.inactive.text_color()
                            };
                            let painter = ui.painter();
                            let mut left = rect.left() + 4.0;
                            if let Some(texture) = icons
                                .get(&icon_key(entry))
                                .or_else(|| icons.get("__file__"))
                            {
                                painter.image(
                                    texture.id(),
                                    egui::Rect::from_min_size(
                                        egui::pos2(left, rect.center().y - 8.0),
                                        Vec2::new(16.0, 16.0),
                                    ),
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    egui::Color32::WHITE,
                                );
                                left += 20.0;
                            }
                            // 复用缓存的 Galley，仅覆盖文字颜色（选中/剪切淡化）。
                            let draw_cell = |galley: &Arc<egui::Galley>, x: f32| {
                                let pos = egui::Align2::LEFT_CENTER
                                    .anchor_size(
                                        egui::pos2(x, rect.center().y),
                                        galley.size(),
                                    )
                                    .min;
                                painter.galley_with_override_text_color(
                                    pos,
                                    galley.clone(),
                                    text_color,
                                );
                            };
                            draw_cell(&row.name, left);
                            draw_cell(&row.size, rect.left() + name_width);
                            draw_cell(&row.time, rect.left() + name_width + size_width);

                            if response.clicked() {
                                primary_index = Some(index);
                                activate = true;
                            }
                            if response.secondary_clicked() {
                                secondary_index = Some(index);
                                activate = true;
                                if let Some(pos) = response.interact_pointer_pos() {
                                    context_target = Some((entry.path.clone(), pos, true));
                                }
                            }
                            if response.double_clicked() {
                                activate = true;
                                if entry.is_dir {
                                    open_path = Some(entry.path.clone());
                                } else {
                                    open_file = Some(entry.path.clone());
                                }
                            }
                            // 文件夹行本身就是更精确的落点：拖到哪里就放进那个子目录。
                            // 横向滚动时行矩形会超出分栏可视区，先按列表区裁剪，
                            // 否则长名字的行会"伸进"旁边那一栏、抢掉它的落点。
                            if entry.is_dir && tab.source == TabSource::Directory {
                                let visible = match &drop_zone {
                                    Some((list_rect, _)) => rect.intersect(*list_rect),
                                    None => rect,
                                };
                                if visible.width() > 0.0 && visible.height() > 0.0 {
                                    drop_targets.push((visible, entry.path.clone()));
                                }
                            }
                            // 拖拽：按在已选中的行上时带走整个选中集合，
                            // 按在未选中的行上只拖这一项（与资源管理器一致）。
                            if tab.source == TabSource::Directory {
                                if response.drag_started() {
                                    activate = true;
                                    let paths: Vec<PathBuf> =
                                        if tab.selected.contains(&index) && tab.selected.len() > 1 {
                                            tab.selected
                                                .iter()
                                                .filter_map(|&item| tab.entries.get(item))
                                                .map(|entry| entry.path.clone())
                                                .collect()
                                        } else {
                                            vec![entry.path.clone()]
                                        };
                                    let label = if paths.len() > 1 {
                                        crate::tf!("{} items", "{} 个项目", paths.len())
                                    } else {
                                        entry.name.clone()
                                    };
                                    drag_start = Some((paths, label));
                                }
                                if response.dragged() && self.drag_payload.is_some() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                }
                                if response.drag_stopped() {
                                    drag_released = true;
                                }
                            }
                        }
                    });
            }
            if activate {
                self.active_pane = pane_index;
            }
            // 刷新本栏的落点（供其它分栏拖拽过来时命中）。
            if self.pane_drop_zones.len() <= pane_index {
                self.pane_drop_zones.resize_with(pane_index + 1, PaneDropZones::default);
            }
            self.pane_drop_zones[pane_index] = PaneDropZones {
                base: drop_zone,
                inner: drop_targets,
            };
            // 分栏被删掉后留下的旧落点要一并丢弃，否则可能误命中已消失的区域。
            self.pane_drop_zones.truncate(self.panes.len());
            if let Some((paths, label)) = drag_start {
                self.drag_payload = Some(DragPayload {
                    paths,
                    label,
                    pane: pane_index,
                });
            }
            if drag_released {
                // 松手：拿着拖拽载荷去找落点（文件夹行/面包屑优先，其次整栏）。
                if let Some(payload) = self.drag_payload.take() {
                    let release = ui.input(|input| input.pointer.interact_pos());
                    let target = release.and_then(|pos| {
                        resolve_drop_target(
                            &self.pane_drop_zones,
                            pos,
                            payload.pane,
                            &payload,
                        )
                    });
                    match target {
                        Some(target) => {
                            let dest_dir = target.path;
                            let describe = if payload.paths.len() == 1 {
                                format!("“{}”", path_display_name(&payload.paths[0]))
                            } else {
                                crate::tf!("these {} items", "这 {} 个项目", payload.paths.len())
                            };
                            self.set_info(crate::tf!("Dropping into {}: choose copy or move", "拖拽到 {}：请选择复制还是移动", dest_dir.display()));
                            self.pending_transfer = Some(PendingTransfer {
                                sources: payload.paths,
                                dest_dir,
                                describe,
                            });
                        }
                        // 落在本栏空白处或无效区域：当作取消，不弹提示。
                        None => {
                            self.set_info(crate::tr("Drag canceled", "已取消拖拽").to_string());
                        }
                    }
                }
            }
            if clear_selection {
                let tab = self.panes[pane_index].active_mut();
                tab.selected.clear();
                tab.selection_anchor = None;
            }
            if let Some(index) = primary_index {
                let tab = self.panes[pane_index].active_mut();
                if shift_click {
                    // Shift+点击：从锚点到当前项做范围选择。
                    let anchor = tab.selection_anchor.unwrap_or(index);
                    let (start, end) = if anchor <= index {
                        (anchor, index)
                    } else {
                        (index, anchor)
                    };
                    tab.selected.clear();
                    tab.selected.extend(start..=end);
                } else if ctrl_click {
                    // Ctrl+点击：切换该条目的选中状态。
                    if !tab.selected.remove(&index) {
                        tab.selected.insert(index);
                    }
                    tab.selection_anchor = Some(index);
                } else {
                    // 普通点击：只选中这一项。
                    tab.selected.clear();
                    tab.selected.insert(index);
                    tab.selection_anchor = Some(index);
                }
            }
            if let Some(index) = secondary_index {
                // 右键点击未选中的条目时，先把它设为唯一选中项；
                // 点在已选中的条目上则保留整个多选集合。
                let tab = self.panes[pane_index].active_mut();
                if !tab.selected.contains(&index) {
                    tab.selected.clear();
                    tab.selected.insert(index);
                    tab.selection_anchor = Some(index);
                }
            }
            if let Some(path) = open_path {
                let result = self.panes[pane_index].active_mut().navigate(path);
                if let Err(error) = result {
                    self.set_alert(error.to_string());
                }
            }
            if let Some(path) = open_file {
                match windows_shell::open_with_default(&path) {
                    Ok(()) => {
                        self.set_info(crate::tf!("Opened: {}", "已打开：{}", path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()));
                    }
                    Err(error) => {
                        self.set_alert(crate::tf!("Could not open file: {}", "打开文件失败：{}", error));
                    }
                }
            }
            if let Some((path, pos, is_item)) = context_target {
                // 右键作用于整个选中集合（与资源管理器一致）：
                // 点在已选中的条目上 → 全部选中项一起进菜单；
                // 点空白处或未选中条目（此时已被单选）→ 只有该路径。
                let targets: Vec<PathBuf> = {
                    let tab = self.panes[pane_index].active_tab();
                    let selected: Vec<PathBuf> = if is_item {
                        tab.selected
                            .iter()
                            .filter_map(|&index| tab.entries.get(index))
                            .map(|entry| entry.path.clone())
                            .collect()
                    } else {
                        Vec::new()
                    };
                    if selected.iter().any(|item| item == &path) {
                        selected
                    } else {
                        vec![path.clone()]
                    }
                };
                match windows_menu::show_multi(ui.ctx(), &targets, pos) {
                    Ok(true) => {
                        self.set_info(if targets.len() > 1 {
                            crate::tf!("Menu command executed: {} items", "已执行菜单命令：{} 个项目", targets.len())
                        } else {
                            crate::tf!("Menu command executed: {}", "已执行菜单命令：{}", path.file_name().unwrap_or_default().to_string_lossy())
                        });
                        if let Err(error) = self.panes[pane_index].active_mut().reload() {
                            self.set_alert(error.to_string());
                        }
                    }
                    Ok(false) => {}
                    Err(error) => {
                        self.set_alert(crate::tf!("Context menu failed: {}", "右键菜单失败：{}", error));
                    }
                }
            }

        });
    }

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

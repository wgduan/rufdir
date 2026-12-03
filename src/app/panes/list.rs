//! 文件列表：排序表头、图标请求、底部状态栏、行绘制与交互落地。

use super::FileListOutcome;
use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    pub(crate) fn draw_sort_header(&mut self, pane_index: usize, ui: &mut egui::Ui) {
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
    }

    pub(crate) fn request_file_icons(&mut self, pane_index: usize) {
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
    }

    pub(crate) fn draw_pane_status(
        &mut self,
        pane_index: usize,
        ui: &mut egui::Ui,
        is_active: bool,
    ) {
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
    }

    pub(crate) fn draw_file_rows(
        &mut self,
        pane_index: usize,
        ui: &mut egui::Ui,
        is_active: bool,
        cut_paths: &HashSet<PathBuf>,
        crumb_drops: Vec<(egui::Rect, PathBuf)>,
    ) -> FileListOutcome {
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

        FileListOutcome {
            open_path,
            open_file,
            context_target,
            primary_index,
            secondary_index,
            clear_selection,
            activate,
            drag_start,
            drag_released,
            drop_zone,
            drop_targets,
            ctrl_click,
            shift_click,
        }
    }

    pub(crate) fn apply_file_interactions(
        &mut self,
        pane_index: usize,
        ui: &mut egui::Ui,
        outcome: FileListOutcome,
    ) {
        let FileListOutcome {
            open_path,
            open_file,
            context_target,
            primary_index,
            secondary_index,
            clear_selection,
            activate,
            drag_start,
            drag_released,
            drop_zone,
            drop_targets,
            ctrl_click,
            shift_click,
        } = outcome;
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
    }
}

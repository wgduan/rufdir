//! 弹窗：删除确认、拖拽反馈、复制 / 移动确认、关于与系统配置。

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// 彻底删除的确认框（对应 Windows 的“确实要永久删除吗”提示）。
    pub(crate) fn draw_delete_confirm(&mut self, ctx: &egui::Context) {
        let Some((paths, describe)) = self.pending_permanent_delete.clone() else {
            return;
        };
        let keyboard = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Y),
                input.key_pressed(egui::Key::N) || input.key_pressed(egui::Key::Escape),
            )
        });
        let mut confirmed = keyboard.0;
        let mut cancelled = keyboard.1;
        egui::Window::new(crate::tr("Confirm deletion", "确认删除"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(crate::tf!("Permanently delete {}?", "确实要永久删除{}吗？", describe));
                ui.add_space(4.0);
                ui.label(crate::tr("This will not move the item to the Recycle Bin and cannot be undone.", "此操作不会移入回收站，且无法撤销。"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(crate::tr("Yes (Y)", "是(Y)")).clicked() {
                        confirmed = true;
                    }
                    if ui.button(crate::tr("No (N)", "否(N)")).clicked() {
                        cancelled = true;
                    }
                });
            });
        if confirmed {
            let result = windows_fileops::delete(&paths, false);
            match result {
                Ok(()) => self.set_info(crate::tf!("Permanently deleted: {}", "已彻底删除：{}", describe)),
                Err(error) => self.set_alert(crate::tf!("Delete failed: {}", "删除失败：{}", error)),
            };
            self.pending_permanent_delete = None;
            let tab = self.panes[self.active_pane].active_mut();
            tab.selected.clear();
            tab.selection_anchor = None;
            let _ = tab.reload();
        } else if cancelled {
            self.pending_permanent_delete = None;
            self.set_info(crate::tr("Deletion canceled", "已取消删除").to_string());
        }
    }

    /// 拖拽过程中：给光标下方的目标分栏描一圈高亮，并让一个小标签跟着光标走，
    /// 明确"现在松手会放到这一栏"。
    pub(crate) fn draw_drag_feedback(&mut self, ctx: &egui::Context) {
        // 松手事件没有落到行上（例如在窗口外松手）时兜底清掉，避免悬浮标签残留。
        if self.drag_payload.is_some() && !ctx.input(|input| input.pointer.primary_down()) {
            self.drag_payload = None;
        }
        let pointer = ctx.input(|input| input.pointer.interact_pos());
        let visuals = ctx.style().visuals.clone();
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("drag_feedback"));
        let painter = ctx.layer_painter(layer);
        // 只有真的在拖拽时才描落点的边；松手后这个提示必须消失。
        let target = match (&self.drag_payload, pointer) {
            (Some(payload), Some(pos)) => resolve_drop_target(
                &self.pane_drop_zones,
                pos,
                payload.pane,
                payload,
            ),
            _ => None,
        };
        if let Some(target) = &target {
            painter.rect_stroke(
                target.rect.shrink(1.0),
                2.0,
                egui::Stroke::new(2.0_f32, visuals.selection.bg_fill),
            );
            // 行/面包屑这类精确落点再铺一层淡色，和"整栏"区分开。
            if target.inner {
                painter.rect_filled(target.rect.shrink(1.0), 2.0, visuals.selection.bg_fill.gamma_multiply(0.22));
            }
        }
        let Some(payload) = &self.drag_payload else {
            return;
        };
        let Some(pos) = pointer else { return };
        // 精确落点时把目标目录名补在标签后面，松手前就能看清会放进哪里。
        let label = match &target {
            Some(target) if target.inner => format!(
                "{} → {}",
                payload.label,
                path_display_name(&target.path)
            ),
            _ => payload.label.clone(),
        };
        let font = egui::FontId::proportional(13.0);
        let color = visuals.strong_text_color();
        let galley = painter.layout_no_wrap(label, font, color);
        let rect = egui::Rect::from_min_size(
            pos + Vec2::new(14.0, 12.0),
            galley.size() + Vec2::new(12.0, 8.0),
        );
        painter.rect_filled(rect, 4.0, visuals.window_fill());
        painter.rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, visuals.window_stroke().color));
        painter.galley(rect.min + Vec2::new(6.0, 4.0), galley, color);
    }

    /// 拖拽落下后的确认框：复制 / 移动 / 取消，默认按钮是「复制」，
    /// 所以直接回车就是复制，Esc 取消。
    pub(crate) fn draw_transfer_confirm(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_transfer.clone() else {
            return;
        };
        let (enter, escape) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Escape),
            )
        });
        // Some(false) = 复制，Some(true) = 移动，None = 还没决定。
        let mut action: Option<bool> = if enter { Some(false) } else { None };
        let mut cancelled = escape;
        egui::Window::new(crate::tr("Drag and drop", "拖拽操作"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(crate::tf!("Move or copy {} into the folder below?", "要把{}放到下面的目录吗？", pending.describe));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(crate::tf!("Destination: {}", "目标：{}", pending.dest_dir.display()))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    // 默认按钮：用选中色填充，回车即触发。
                    let fill = ui.visuals().selection.bg_fill;
                    let text_color = ui.visuals().selection.stroke.color;
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(crate::tr("Copy", "复制")).color(text_color))
                                .fill(fill),
                        )
                        .on_hover_text(crate::tr("Enter", "回车"))
                        .clicked()
                    {
                        action = Some(false);
                    }
                    if ui.button(crate::tr("Move", "移动")).clicked() {
                        action = Some(true);
                    }
                    if ui.button(crate::tr("Cancel", "取消")).clicked() {
                        cancelled = true;
                    }
                });
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(crate::tr("Enter = Copy · Esc = Cancel", "回车 = 复制 · Esc = 取消"))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
            });
        if let Some(is_move) = action {
            let (done, failures) = transfer_paths(&pending.sources, &pending.dest_dir, is_move);
            let verb = if is_move { crate::tr("Move", "移动") } else { crate::tr("Copy", "复制") };
            let mut message = crate::tf!("{} {} items to {}", "已{} {} 个到 {}", verb, done, pending.dest_dir.display());
            if !failures.is_empty() {
                message.push_str(&crate::tf!(", {} failed ({})", "，失败 {} 个（{}）", failures.len(),
                    failures[0]));
            }
            if failures.is_empty() {
                self.set_info(message);
            } else {
                self.set_alert(message);
            }
            // 目标目录必刷；移动时源目录也要刷。
            let mut affected: Vec<PathBuf> = vec![pending.dest_dir.clone()];
            if is_move {
                affected.extend(
                    pending
                        .sources
                        .iter()
                        .filter_map(|path| path.parent().map(Path::to_path_buf)),
                );
            }
            for pane in &mut self.panes {
                let path = pane.active_tab().path.clone();
                if affected.contains(&path) {
                    let _ = pane.active_mut().reload();
                }
            }
            self.pending_transfer = None;
        } else if cancelled {
            self.pending_transfer = None;
            self.set_info(crate::tr("Drag canceled", "已取消拖拽").to_string());
        }
    }

    /// 关于窗口：显示版本、构建信息、技术栈与许可。
    /// 关闭走标题栏 X / Esc / 关闭按钮；两个居中窗口互斥，不会互相盖住。
    pub(crate) fn draw_about(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let mut close = escape;
        // 用局部副本交给 Window::open，避免 `&mut self.about_open` 与闭包里
        // `&mut self.ui_icons` 同时借用 self；收尾时再同步回字段。
        let mut open = true;
        let _ = egui::Window::new(default_size_window_title("About Rufdir", "关于 Rufdir"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size([420.0, 372.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    svg_icon_still(ui, &mut self.ui_icons, "about", 48.0);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("Rufdir").size(24.0).strong());
                        ui.label(
                            egui::RichText::new(format!(
                                "{} {}",
                                crate::tr("Version", "版本"),
                                env!("CARGO_PKG_VERSION")
                            ))
                            .color(ui.visuals().weak_text_color()),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.label(crate::tr(
                    "A fast dual-pane file manager for Windows, with multi-tab browsing, drag-and-drop transfers and fully persisted UI state.",
                    "一款面向 Windows 的双栏文件管理器，支持多标签浏览、拖拽传输与界面状态完整持久化。",
                ));
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                egui::Grid::new("about_info_grid")
                    .num_columns(2)
                    .spacing([16.0, 5.0])
                    .show(ui, |ui| {
                        let rows: [(&str, String); 7] = [
                            (crate::tr("Version", "版本"), env!("CARGO_PKG_VERSION").to_string()),
                            (crate::tr("Build date", "构建日期"), "2026-12-02".to_string()),
                            (crate::tr("Platform", "运行平台"), "Windows (x64)".to_string()),
                            (crate::tr("Built with", "技术栈"), "Rust · eframe / egui 0.29.1".to_string()),
                            (
                                crate::tr("UI font", "界面字体"),
                                format!(
                                    "{} · {} px",
                                    font_display_name(&self.config_current.font),
                                    self.config_current.font_size
                                ),
                            ),
                            (crate::tr("License", "许可协议"), "MIT".to_string()),
                            (crate::tr("Copyright", "版权所有"), "© 2026 David Duan".to_string()),
                        ];
                        for (key, value) in rows {
                            ui.label(egui::RichText::new(key).strong());
                            ui.label(value);
                            ui.end_row();
                        }
                    });
                // 底部按钮栏：bottom_up 让关闭按钮贴住窗口下沿。
                ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(crate::tr("Close", "关闭")).clicked() {
                            close = true;
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(crate::tr(
                            "Esc = Close · Built with eframe / egui",
                            "Esc = 关闭 · 基于 eframe / egui 构建",
                        ))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                    );
                });
            });
        if close || !open {
            self.about_open = false;
        }
    }

    /// 系统配置窗口：草稿值 →「应用」立即生效但不写盘 /「保存」生效并写盘
    /// /「取消」回滚到已保存的配置。窗口右下角三个按钮。
    pub(crate) fn draw_system_config(&mut self, ctx: &egui::Context) {
        if !self.config_open {
            return;
        }
        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let mut apply = false;
        let mut save = false;
        let mut cancel = escape;
        // 窗口尺寸只跟「已生效字号」走，与草稿字号完全脱钩：拖动滑块、来回调
        // 字号时窗口纹丝不动；只有「应用 / 保存 / 取消」真正改变界面字号时，
        // 窗口才按同一比例调整，避免大字号下内容被裁掉。
        let scale = (f32::from(self.config_current.font_size) / f32::from(FONT_SIZE_DEFAULT))
            .clamp(0.9, 2.0);
        egui::Window::new(default_size_window_title("System Settings", "系统配置"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            // 明确固定尺寸：窗口高度未定时，跨轴居中的布局会把窗口撑到
            // 接近整个屏幕高，按钮也会落到正中而不是右下角。
            // 不显示标题栏的 X：关闭一律走「取消」按钮或 Esc，语义单一。
            .fixed_size([460.0 * scale, 400.0 * scale])
            .show(ctx, |ui| {
                // 按钮栏固定在窗口底部，不参与内容滚动：任何字号、任何内容
                // 高度下「应用 / 保存 / 取消」都可见可点。
                // 面板会记住上次的高度；把生效字号并入 Id，字号变化后重新
                // 按新字形计算，避免从 32px 回到 16px 时底部留一大块空白。
                let footer_id = egui::Id::new("system_config_footer")
                    .with(self.config_current.font_size);
                egui::TopBottomPanel::bottom(footer_id)
                    .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(0.0, 6.0)))
                    .show_inside(ui, |ui| {
                        ui.label(
                            egui::RichText::new(crate::tr(
                                "Apply = take effect now without saving · Save = apply and save · Esc = Cancel",
                                "应用 = 立即生效但不写入配置文件 · 保存 = 生效并写入 · Esc = 取消",
                            ))
                            .small()
                            .color(ui.visuals().weak_text_color()),
                        );
                        // right_to_left 布局下先添加的按钮靠右，视觉顺序仍是
                        //「应用 / 保存 / 取消」。
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(crate::tr("Cancel", "取消")).clicked() {
                                cancel = true;
                            }
                            if ui.button(crate::tr("Save", "保存")).clicked() {
                                save = true;
                            }
                            if ui.button(crate::tr("Apply", "应用")).clicked() {
                                apply = true;
                            }
                        });
                    });
                // 上半部分可滚动：在窗口里「应用」了更大的字号、内容超过固定
                // 尺寸时也不会裁掉控件或盖住按钮。常规字号下内容放得下，
                // 不会出现滚动条。
                egui::CentralPanel::default()
                    .frame(egui::Frame::none())
                    .show_inside(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // 控件顺序：语言 → 字体 / 字号 → 显示隐藏 / 系统文件。
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(crate::tr("Language", "语言"))
                                            .strong(),
                                    );
                                    // 选项来自 Language::ALL：以后加语言只需扩充那个数组，这里不用改。
                                    egui::ComboBox::from_id_salt("system_language")
                                        .selected_text(self.config_draft.language.label())
                                        .width(140.0)
                                        .show_ui(ui, |ui| {
                                            for language in Language::ALL {
                                                ui.selectable_value(
                                                    &mut self.config_draft.language,
                                                    language,
                                                    language.label(),
                                                );
                                            }
                                        });
                                });
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(crate::tr(
                                        "Takes effect on the whole interface after Apply or Save.",
                                        "应用或保存后整个界面立即切换。",
                                    ))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(10.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(crate::tr("Appearance", "外观"))
                                        .strong(),
                                );
                                ui.add_space(6.0);
                                let selected_font = font_display_name(&self.config_draft.font);
                                ui.horizontal(|ui| {
                                    ui.label(crate::tr("Font", "字体"));
                                    // 选项来自系统字体目录的完整扫描结果，通常上百项，
                                    // 因此弹出列表自带滚动区域；显示字体文件里的完整名称。
                                    egui::ComboBox::from_id_salt("system_font")
                                        .selected_text(selected_font)
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            egui::ScrollArea::vertical()
                                                .max_height(260.0)
                                                .auto_shrink([false, false])
                                                .show(ui, |ui| {
                                                    for font in system_fonts() {
                                                        ui.selectable_value(
                                                            &mut self.config_draft.font,
                                                            font.id.clone(),
                                                            font.label.as_str(),
                                                        );
                                                    }
                                                });
                                        });
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(crate::tr("Font size", "字体大小"));
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.config_draft.font_size,
                                            FONT_SIZE_MIN..=FONT_SIZE_MAX,
                                        )
                                        .suffix(" px"),
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(crate::tr(
                                        "Shows each font's full name from its name table, sorted alphabetically; fonts without a readable name fall back to the file name. Default: Microsoft YaHei on Chinese Windows, Segoe UI otherwise. Takes effect after Apply or Save.",
                                        "按字体文件 name 表里的完整名称显示并排序；少数读不到名称的字体回退到文件名。中文系统默认微软雅黑，其它系统默认 Segoe UI；应用或保存后生效。",
                                    ))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(12.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(crate::tr("File list", "文件列表"))
                                        .strong(),
                                );
                                ui.add_space(6.0);
                                ui.checkbox(
                                    &mut self.config_draft.show_hidden_system,
                                    crate::tr("Show hidden / system files", "显示隐藏 / 系统文件"),
                                );
                                ui.label(
                                    egui::RichText::new(crate::tr(
                                        "When enabled, directories with Hidden or System attributes are shown in the file list; when disabled they are filtered out.",
                                        "开启后，带隐藏或系统属性的目录会显示在文件列表中；关闭时自动过滤。",
                                    ))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                            });
                    });
            });
        if apply {
            self.apply_system_config(ctx, false);
        } else if save {
            self.apply_system_config(ctx, true);
            self.config_open = false;
        } else if cancel {
            self.cancel_system_config(ctx);
            self.config_open = false;
        }
    }

}

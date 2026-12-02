//! 快捷键与图标轮询。

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    pub(crate) fn poll_icons(&mut self, ctx: &egui::Context) {
        if !self.icons_initialized {
            self.icons.insert(
                "__folder__".to_string(),
                ctx.load_texture(
                    "__folder__",
                    default_folder_icon(),
                    egui::TextureOptions::default(),
                ),
            );
            // 驱动器与普通文件夹分开缓存，避免先显示驱动器列表后，
            // Shell 返回的盘符图标覆盖所有文件夹共用的 __folder__。
            self.icons.insert(
                "__drive__".to_string(),
                self.icons["__folder__"].clone(),
            );
            self.icons.insert(
                "__file__".to_string(),
                ctx.load_texture(
                    "__file__",
                    default_file_icon(),
                    egui::TextureOptions::default(),
                ),
            );
            self.icons_initialized = true;
        }
        while let Ok(result) = self.icon_result_rx.try_recv() {
            match result {
                IconResult::Ready {
                    key,
                    rgba,
                    width,
                    height,
                } => {
                    self.pending_icons.remove(&key);
                    self.loaded_real_icons.insert(key.clone());
                    let image = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                    let texture =
                        ctx.load_texture(key.clone(), image, egui::TextureOptions::default());
                    self.icons.insert(key, texture);
                    ctx.request_repaint();
                }
                IconResult::Failed(key) => {
                    self.pending_icons.remove(&key);
                }
            }
        }
    }

    /// 全局键盘操作（与 Windows 资源管理器一致）：
    /// Delete 移入回收站，Shift+Delete 彻底删除，
    /// Ctrl+C 复制选中项到剪贴板，Ctrl+V 把剪贴板中的文件粘贴到当前文件夹。
    ///
    /// egui 在 Windows 上会把 Shift+Delete 识别成"剪切"（Event::Cut）并吞掉
    /// Delete 按键事件，Ctrl+C / Ctrl+V 也会被转成内部事件；同时修饰键状态
    /// 在 Key 事件里并不可靠。因此这里不依赖 egui 事件，直接轮询 Windows
    /// 物理键盘状态，用下降/上升沿识别按键。
    pub(crate) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        const VK_SHIFT: i32 = 0x10;
        const VK_CONTROL: i32 = 0x11;
        const VK_DELETE: i32 = 0x2E;
        const VK_C: i32 = 0x43;
        const VK_V: i32 = 0x56;
        const VK_X: i32 = 0x58;
        const VK_A: i32 = 0x41;
        const VK_ESCAPE: i32 = 0x1B;
        const VK_MENU: i32 = 0x12; // Alt

        // 轮询需要持续重绘（eframe 默认只在有事件时重绘）。
        // 30ms 足够覆盖真人按键的按住时长，又不会让空闲时 CPU 占用过高。
        // 窗口失焦时不需要检测文件快捷键，停止轮询让程序完全空闲；
        // 重新获得焦点时 winit 会自动触发一次重绘。
        if ctx.input(|input| input.focused) {
            ctx.request_repaint_after(Duration::from_millis(30));
        }

        // 与 Windows 一致：点击地址栏以外的地方时，让地址栏失去焦点，
        // 否则 egui 会一直保留文本框焦点，文件快捷键将被永久屏蔽。
        let (primary_clicked, pointer_pos) = ctx.input(|input| {
            (
                input.pointer.primary_clicked(),
                input.pointer.interact_pos(),
            )
        });
        if primary_clicked {
            // 地址栏和快速过滤输入框都允许保留 egui 焦点，点其它地方才让位。
            let inside_edit = pointer_pos.map_or(false, |pos| {
                self.path_edit_rect
                    .map_or(false, |rect| rect.contains(pos))
                    || self
                        .filter_edit_rect
                        .map_or(false, |rect| rect.contains(pos))
            });
            if !inside_edit {
                ctx.memory_mut(|mem| {
                    if let Some(focused_id) = mem.focused() {
                        mem.surrender_focus(focused_id);
                    }
                });
            }
        }

        // GetAsyncKeyState 是全局状态，窗口没有键盘焦点时不能响应，
        // 否则切到别的程序按快捷键会误删本程序里的文件。
        let window_focused = ctx.input(|input| input.focused);
        let down = |vk: i32| window_focused && windows_api::key_down(vk);
        let (egui_shift, cut_event) = ctx.input(|input| {
            (
                input.modifiers.shift,
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Cut)),
            )
        });
        // Windows 上 egui 把 Shift+Delete 识别成"剪切"并生成 Event::Cut，
        // 因此它也是 Shift+Delete 的可靠信号；三个来源取或。Ctrl+X 同样会
        // 产生 Event::Cut，需要排除，避免被误判成 Shift+Delete。
        let ctrl_down = down(VK_CONTROL);
        let shift_held = down(VK_SHIFT) || egui_shift || (cut_event && !ctrl_down);
        let delete_down = down(VK_DELETE);
        let ctrl_c_down = ctrl_down && down(VK_C);
        let ctrl_v_down = ctrl_down && down(VK_V);
        let ctrl_x_down = ctrl_down && down(VK_X);
        let ctrl_a_down = ctrl_down && down(VK_A);
        let esc_down = down(VK_ESCAPE);

        let delete_pressed = delete_down && !self.prev_delete_down;
        let copy_pressed = ctrl_c_down && !self.prev_ctrl_c_down;
        let paste_pressed = ctrl_v_down && !self.prev_ctrl_v_down;
        let cut_pressed = ctrl_x_down && !self.prev_ctrl_x_down;
        let select_all_pressed = ctrl_a_down && !self.prev_ctrl_a_down;
        let esc_pressed = esc_down && !self.prev_esc_down;
        self.prev_delete_down = delete_down;
        self.prev_ctrl_c_down = ctrl_c_down;
        self.prev_ctrl_v_down = ctrl_v_down;
        self.prev_ctrl_x_down = ctrl_x_down;
        self.prev_ctrl_a_down = ctrl_a_down;
        self.prev_esc_down = esc_down;

        // 快速过滤：只检测字母 / 数字键的「刚按下」上升沿（VK_0..9、VK_A..Z），
        // 与现有快捷键一致用 GetAsyncKeyState 轮询；Ctrl / Alt 组合不触发。
        let alt_down = down(VK_MENU);
        // 过滤输入框聚焦时，文件快捷键让位给文本编辑（Ctrl+A / Ctrl/C 等）。
        let filter_edit_focused = ctx.memory(|mem| mem.focused() == Some(filter_edit_id()));
        let mut typed: Option<char> = None;
        for index in 0..36usize {
            let virtual_key = if index < 10 {
                0x30 + index as i32
            } else {
                0x41 + (index - 10) as i32
            };
            let pressed = down(virtual_key);
            if pressed && !self.prev_alnum[index] && typed.is_none() {
                typed = Some(if index < 10 {
                    char::from(b'0' + index as u8)
                } else {
                    let letter = char::from(b'A' + (index - 10) as u8);
                    if shift_held {
                        letter
                    } else {
                        letter.to_ascii_lowercase()
                    }
                });
            }
            self.prev_alnum[index] = pressed;
        }

        // Esc 优先关闭过滤框，并消费掉这一帧的 Esc，避免同时取消剪切 / 关弹窗。
        if esc_pressed && self.filter_open {
            self.filter_open = false;
            self.filter_query.clear();
            return;
        }

        // 地址栏开始编辑时退出过滤，避免两处输入互相抢字符。
        if self.path_edit_focused && self.filter_open {
            self.filter_open = false;
            self.filter_query.clear();
        }

        // 弹窗 / 确认框 / 拖拽期间不接受新的过滤输入。
        let filter_blocked = self.path_edit_focused
            || self.pending_permanent_delete.is_some()
            || self.pending_transfer.is_some()
            || self.config_open
            || self.about_open
            || self.drag_payload.is_some();
        if !filter_blocked && !alt_down && !ctrl_down {
            if let Some(character) = typed {
                if !self.filter_open {
                    self.filter_open = true;
                    self.filter_query.clear();
                    self.filter_query.push(character);
                    self.filter_focus_pending = true;
                } else if !filter_edit_focused {
                    // 输入框失焦（例如点过文件列表）时继续追加字符并重新聚焦。
                    self.filter_query.push(character);
                    self.filter_focus_pending = true;
                }
                // 输入框已聚焦时交给 TextEdit 自己处理，避免字符重复。
            }
        }

        // 地址栏编辑期间、确认框弹出期间、或系统配置 / 关于窗口打开期间，
        // 快捷键不触发文件操作。
        if self.path_edit_focused
            || self.pending_permanent_delete.is_some()
            || self.pending_transfer.is_some()
            || self.config_open
            || self.about_open
            || filter_edit_focused
        {
            return;
        }

        // 拖拽期间：Esc 中断这次拖拽（松手后不再弹确认框），
        // 其它文件快捷键一律不响应，避免拖着文件时误删、误粘贴。
        if self.drag_payload.is_some() {
            if esc_pressed {
                self.drag_payload = None;
                self.set_info(crate::tr("Drag canceled (Esc)", "已取消拖拽（Esc）").to_string());
            }
            return;
        }

        if select_all_pressed {
            // Ctrl+A 只全选当前可见项，否则过滤时会把被隐藏的文件一起选上。
            let filtering = self.filter_open;
            let query = if filtering {
                self.filter_query.to_lowercase()
            } else {
                String::new()
            };
            let tab = self.panes[self.active_pane].active_mut();
            let count = tab.entries.len();
            tab.selected.clear();
            for (index, entry) in tab.entries.iter().enumerate() {
                if !filtering
                    || crate::filter_matches(&crate::filter_search_key(&entry.name), &query)
                {
                    tab.selected.insert(index);
                }
            }
            let selected_count = tab.selected.len();
            tab.selection_anchor = if count > 0 { Some(0) } else { None };
            self.set_info(crate::tf!("{} items selected", "已选中 {} 个项目", selected_count));
        }

        // 当前分栏的全部选中项（多选）：(路径, 名称)，按下标顺序排列。
        let selected: Vec<(PathBuf, String)> = {
            // 过滤中被隐藏的选中项不参与复制 / 剪切 / 删除 / 打开，
            // 避免「只看得见 3 个却一次操作 30 个」。
            let filtering = self.filter_open;
            let query = if filtering {
                self.filter_query.to_lowercase()
            } else {
                String::new()
            };
            let tab = self.panes[self.active_pane].active_tab();
            tab.selected
                .iter()
                .filter_map(|&index| tab.entries.get(index))
                .filter(|entry| {
                    !filtering
                        || crate::filter_matches(&crate::filter_search_key(&entry.name), &query)
                })
                .map(|entry| (entry.path.clone(), entry.name.clone()))
                .collect()
        };
        let selected_paths: Vec<PathBuf> =
            selected.iter().map(|(path, _)| path.clone()).collect();
        let selected_summary = selection_summary(&selected);

        // 与 Windows 一致：Esc 取消剪切标记并释放剪贴板。
        if esc_pressed && !self.cut_paths.is_empty() {
            self.cut_paths.clear();
            windows_fileops::clear_clipboard();
            self.set_info(crate::tr("Cut canceled", "已取消剪切").to_string());
        }

        if cut_pressed {
            if selected_paths.is_empty() {
                self.set_alert(crate::tr("Select files or folders to cut first", "请先选中要剪切的文件或文件夹").to_string());
            } else {
                match windows_fileops::copy_to_clipboard(&selected_paths, true) {
                    Ok(()) => {
                        self.cut_paths.clear();
                        self.cut_paths.extend(selected_paths.iter().cloned());
                        self.set_info(crate::tf!("Cut: {}", "已剪切：{}", selected_summary));
                    }
                    Err(error) => self.set_alert(crate::tf!("Cut failed: {}", "剪切失败：{}", error)),
                }
            }
        }
        if copy_pressed {
            // 新的复制操作会覆盖剪切标记。
            self.cut_paths.clear();
            if selected_paths.is_empty() {
                self.set_alert(crate::tr("Select files or folders to copy first", "请先选中要复制的文件或文件夹").to_string());
            } else {
                match windows_fileops::copy_to_clipboard(&selected_paths, false) {
                    Ok(()) => self.set_info(crate::tf!("Copied: {}", "已复制：{}", selected_summary)),
                    Err(error) => self.set_alert(crate::tf!("Copy failed: {}", "复制失败：{}", error)),
                }
            }
        }
        if paste_pressed && self.panes[self.active_pane].active_tab().source == TabSource::Drives {
            self.set_alert(crate::tr("Cannot paste into the drive list; open a drive first", "驱动器列表不能粘贴，请先进入某个驱动器").to_string());
        } else if paste_pressed {
            let files = windows_fileops::clipboard_files();
            // 剪贴板声明为 MOVE 时执行剪切移动（源会被移走），
            // 这样资源管理器里 Ctrl+X 的文件在本程序粘贴同样是移动。
            let is_move = windows_fileops::clipboard_is_move();
            if files.is_empty() {
                self.set_alert(crate::tr("No files to paste in the clipboard", "剪贴板中没有可粘贴的文件").to_string());
                self.cut_paths.clear();
            } else {
                let dest_dir = self.panes[self.active_pane].active_tab().path.clone();
                let (done, failures) = transfer_paths(&files, &dest_dir, is_move);
                let verb = if is_move { crate::tr("Move", "移动") } else { crate::tr("Paste", "粘贴") };
                let mut message = crate::tf!("{} {} items", "已{} {} 个项目", verb, done);
                if !failures.is_empty() {
                    message.push_str(&crate::tf!(", {} failed", "，失败 {} 个", failures.len()));
                }
                if is_move && failures.is_empty() {
                    // 与 Windows 一致：一次剪切只能粘贴一次，完成后清空剪贴板。
                    windows_fileops::clear_clipboard();
                }
                if failures.is_empty() {
                    self.set_info(message);
                } else {
                    self.set_alert(message);
                }
                self.cut_paths.clear();
                // 刷新内容发生变化的分栏：目标目录必刷，剪切时源目录也要刷。
                let mut affected: Vec<PathBuf> = if is_move {
                    files
                        .iter()
                        .filter_map(|path| path.parent().map(Path::to_path_buf))
                        .collect()
                } else {
                    Vec::new()
                };
                affected.push(dest_dir);
                for pane in &mut self.panes {
                    let path = pane.active_tab().path.clone();
                    if affected.contains(&path) {
                        let _ = pane.active_mut().reload();
                    }
                }
            }
        }
        if delete_pressed && self.panes[self.active_pane].active_tab().source == TabSource::Drives {
            // 驱动器列表里的"条目"是盘符，不能走删除逻辑。
            self.set_alert(crate::tr("Drives cannot be deleted", "驱动器不能被删除").to_string());
        } else if delete_pressed {
            if selected_paths.is_empty() {
                self.set_alert(crate::tr("Select files or folders to delete first", "请先选中要删除的文件或文件夹").to_string());
            } else if shift_held {
                // 与 Windows 一致：彻底删除前需要确认。用程序内确认框，
                // 不依赖系统 Shell 对话框，保证一定有可见反馈。
                let describe = if selected.len() == 1 {
                    format!("“{}”", selected[0].1)
                } else {
                    crate::tf!("these {} items", "这 {} 个项目", selected.len())
                };
                self.set_alert(crate::tf!("Confirm permanent deletion: {}", "确认彻底删除：{}", describe));
                self.pending_permanent_delete = Some((selected_paths.clone(), describe));
            } else {
                let result = windows_fileops::delete(&selected_paths, true);
                match result {
                    Ok(()) => self.set_info(crate::tf!("Moved to Recycle Bin: {}", "已删除到回收站：{}", selected_summary)),
                    Err(error) => self.set_alert(crate::tf!("Delete failed: {}", "删除失败：{}", error)),
                };
                let tab = self.panes[self.active_pane].active_mut();
                tab.selected.clear();
                tab.selection_anchor = None;
                let _ = tab.reload();
            }
        }
    }

}

//! 应用主体：`FileExplorerApp` 的状态、生命周期与顶层布局。

mod dialogs;
mod panes;
mod settings;
mod shortcuts;
mod sidebar;

use crate::prelude::*;
use crate::*;

pub(crate) struct FileExplorerApp {
    pub(crate) panes: Vec<FilePane>,
    pub(crate) layout: PaneLayout,
    pub(crate) drives: Vec<DriveInfo>,
    pub(crate) favorites: Vec<(String, PathBuf)>,
    pub(crate) active_pane: usize,
    /// 最近一次操作的消息。底部状态栏只显示其中的警告 / 错误，
    /// 普通操作结果仍记录在这里，但不再打扰用户。
    pub(crate) status: String,
    /// `status` 是否为警告 / 错误；false 时不绘制底部状态栏内容。
    pub(crate) status_alert: bool,
    pub(crate) last_drive_refresh: Instant,
    pub(crate) icons: HashMap<String, egui::TextureHandle>,
    pub(crate) icon_request_tx: Sender<(String, PathBuf)>,
    pub(crate) icon_result_rx: Receiver<IconResult>,
    pub(crate) pending_icons: HashSet<String>,
    pub(crate) loaded_real_icons: HashSet<String>,
    pub(crate) icons_initialized: bool,
    /// 地址栏输入框是否持有焦点（持有期间文件快捷键让位给文本编辑）。
    pub(crate) path_edit_focused: bool,
    /// 地址栏的控件 Id 和矩形，用于判断点击是否落在地址栏内。
    pub(crate) path_edit_id: Option<egui::Id>,
    pub(crate) path_edit_rect: Option<egui::Rect>,
    /// 等待确认的彻底删除（路径列表、描述）。
    pub(crate) pending_permanent_delete: Option<(Vec<PathBuf>, String)>,
    /// 拖拽落下后等待用户选择「复制 / 移动 / 取消」的一批路径与目标目录。
    pub(crate) pending_transfer: Option<PendingTransfer>,
    /// 正在拖拽的条目（源路径与悬浮标签文字），松手即清空。
    pub(crate) drag_payload: Option<DragPayload>,
    /// 各分栏的拖拽落点（整栏区域 + 文件夹行/面包屑级别的精确落点），
    /// 每帧在 `draw_pane` 里刷新；读到的可能是上一帧的值，分栏布局稳定，够用。
    pub(crate) pane_drop_zones: Vec<PaneDropZones>,
    /// 面包屑 "…" 展开出的层级列表。
    pub(crate) crumb_menu: Option<CrumbMenu>,
    /// 本程序标记的剪切项，用于列表中的淡化显示（Windows 的 ghosted 效果）。
    pub(crate) cut_paths: HashSet<PathBuf>,
    /// 当前配色（浅色 / 深色 / 铁锈），默认铁锈色。
    pub(crate) theme: Theme,
    /// 已确认下发给 egui 的配色；None 表示首帧尚未强制应用，避免窗口初始化覆盖样式。
    /// 不能只比较 dark_mode，因为深色和铁锈都属于暗色。
    pub(crate) applied_theme: Option<Theme>,
    /// 侧栏是否收起成只有图标按钮的竖向工具条。收起后驱动器与收藏栏
    /// 各自变成一个按钮，点开才是列表菜单。
    pub(crate) sidebar_collapsed: bool,
    /// 工具栏图标的贴图缓存：名字 → (已生成的像素尺寸, 贴图)。DPI 变化时重生成。
    pub(crate) ui_icons: HashMap<String, (u32, egui::TextureHandle)>,
    /// 收藏栏目录图标的贴图缓存：路径 → 系统图标贴图（`None` 表示取不到，
    /// 绘制时退回内置文件夹图标，且不再重复尝试）。
    pub(crate) shell_icons: HashMap<String, Option<egui::TextureHandle>>,
    /// 上一帧各快捷键是否按下，用于识别"刚按下"的上升沿。
    pub(crate) prev_delete_down: bool,
    pub(crate) prev_ctrl_c_down: bool,
    pub(crate) prev_ctrl_v_down: bool,
    pub(crate) prev_ctrl_x_down: bool,
    pub(crate) prev_ctrl_a_down: bool,
    pub(crate) prev_esc_down: bool,
    /// 快速过滤：当前激活栏状态栏里的输入框是否打开、输入内容、待请求焦点、
    /// 输入框矩形（用于点击时保留焦点），以及 36 个字母/数字键的上一帧按下状态。
    pub(crate) filter_open: bool,
    pub(crate) filter_query: String,
    pub(crate) filter_focus_pending: bool,
    pub(crate) filter_edit_rect: Option<egui::Rect>,
    pub(crate) prev_alnum: [bool; 36],
    /// 窗口位置（外框左上角）与内容区大小，每帧从 viewport 更新，退出时写进配置。
    /// 最大化时保留最大化之前的普通尺寸，这样下次启动取消最大化能回到原大小。
    pub(crate) window_pos: Option<egui::Pos2>,
    pub(crate) window_inner_size: Option<egui::Vec2>,
    pub(crate) window_maximized: bool,
    /// 上次退出时是最大化状态：等首帧再发一次最大化指令。
    /// 只靠 `ViewportBuilder::with_maximized` 在 Windows 上会被
    /// `with_position` 覆盖掉（窗口开来还是普通尺寸），所以要补这一下。
    pub(crate) pending_maximize: bool,
    /// 关于窗口是否打开。
    pub(crate) about_open: bool,
    /// 系统配置窗口是否打开。
    pub(crate) config_open: bool,
    /// 系统配置窗口里的草稿值：点「应用 / 保存」之前不影响程序。
    pub(crate) config_draft: SystemConfig,
    /// 当前已生效的系统配置（「应用」会改它，但不写盘）。
    pub(crate) config_current: SystemConfig,
    /// 已写入配置文件的系统配置：启动读它、退出也按它写回，
    /// 这样「应用但未保存」不会在退出时被意外持久化。
    pub(crate) config_saved: SystemConfig,
}

impl eframe::App for FileExplorerApp {
    /// 关闭窗口前把收藏栏、每栏的路径以及窗口位置/大小写回配置文件。
    /// 注意：被任务管理器强杀时不会走到这里（那是强杀，无法补救）。
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = write_config(
            &self.favorites,
            self.layout,
            &self.panes,
            self.active_pane,
            self.sidebar_collapsed,
            self.theme,
            self.window_state(),
            self.config_saved.clone(),
        );
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.track_window(ctx);
        // 上次退出时是最大化：首帧补发一次最大化指令（构造参数里的 maximized
        // 会和位置设置打架，在 Windows 上未必生效）。
        if self.pending_maximize {
            self.pending_maximize = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        // 比较完整主题标识：深色与铁锈的 dark_mode 都为 true，只比较明暗会漏掉切换。
        if self.applied_theme != Some(self.theme) {
            ctx.set_visuals(self.theme.visuals());
            self.applied_theme = Some(self.theme);
        }
        self.poll_icons(ctx);
        self.handle_shortcuts(ctx);
        if self.last_drive_refresh.elapsed() > Duration::from_secs(30) {
            self.drives = refresh_drives();
            self.last_drive_refresh = Instant::now();
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                // 不做选中高亮：跟「增加一栏」一样，只有图标本身，悬停才浮出底色。
                if svg_icon_button(ui, &mut self.ui_icons, "sidebar", false)
                    .on_hover_text(if self.sidebar_collapsed {
                        crate::tr("Expand sidebar", "展开侧栏")
                    } else {
                        crate::tr("Collapse sidebar", "收起侧栏")
                    })
                    .clicked()
                {
                    self.sidebar_collapsed = !self.sidebar_collapsed;
                    // 立刻落盘：折叠状态属于"看一眼就想保持"的偏好，
                    // 不必等到下次正常关窗才生效（强杀时也不会丢）。
                    self.persist_config();
                }
                ui.separator();
                if svg_icon_button(ui, &mut self.ui_icons, "add-panel", false)
                    .on_hover_text(crate::tr("Add pane", "增加一栏"))
                    .clicked()
                {
                    self.add_pane();
                }
                if svg_icon_button(ui, &mut self.ui_icons, "remove-panel", false)
                    .on_hover_text(crate::tr("Remove current pane (at least one must remain)", "删除当前栏（至少保留一栏）"))
                    .clicked()
                {
                    self.remove_pane();
                }
                ui.separator();
                // 排列方式的两个按钮同样不做选中高亮，与「增加一栏」保持一致的观感。
                if svg_icon_button(ui, &mut self.ui_icons, "left-right", false)
                    .on_hover_text(crate::tr("Arrange side by side", "左右排列"))
                    .clicked()
                {
                    self.layout = PaneLayout::Horizontal;
                }
                if svg_icon_button(ui, &mut self.ui_icons, "up-down", false)
                    .on_hover_text(crate::tr("Arrange top and bottom", "上下排列"))
                    .clicked()
                {
                    self.layout = PaneLayout::Vertical;
                }
                ui.separator();
                // 配色：点按钮弹出菜单（浅色 / 深色 / 铁锈），菜单项直接切到那一套。
                // 当前这一套显示为「…（当前）」，照常可点。
                let theme_id = ui.make_persistent_id("theme_popup");
                let theme_open = ui.memory(|memory| memory.is_popup_open(theme_id));
                let theme_button = svg_icon_button(ui, &mut self.ui_icons, "bw", theme_open)
                    .on_hover_text(crate::tf!("Theme (current: {})", "界面配色（当前：{}）", self.theme.label()));
                if theme_button.clicked() {
                    ui.memory_mut(|memory| memory.toggle_popup(theme_id));
                }
                let current_theme = self.theme;
                let mut picked_theme: Option<Theme> = None;
                egui::popup_below_widget(
                    ui,
                    theme_id,
                    &theme_button,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(110.0);
                        for theme in Theme::ALL {
                            // 当前这一套照常可点（点了只是保持不变），文字后面标出「当前」。
                            let text = if theme == current_theme {
                                crate::tf!("{} (current)", "{}（当前）", theme.label())
                            } else {
                                theme.label().to_string()
                            };
                            if ui.button(text).clicked() {
                                picked_theme = Some(theme);
                            }
                        }
                    },
                );
                if let Some(theme) = picked_theme {
                    self.theme = theme;
                    // 立即落盘，这样即使下次被强杀也记得这次选的是哪套配色。
                    self.persist_config();
                }
                // 工具栏最右侧的两个按钮：关于（最右）与系统配置（紧靠其左）。
                // right_to_left 布局下先添加的按钮显示在右边，所以先画关于。
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if svg_icon_button(ui, &mut self.ui_icons, "about", false)
                        .on_hover_text(crate::tr("About", "关于"))
                        .clicked()
                    {
                        self.about_open = true;
                        // 两个窗口都居中，互斥以免互相盖住。
                        self.config_open = false;
                        // 居中弹窗与过滤输入框互斥，避免 Esc 语义打架。
                        self.filter_open = false;
                        self.filter_query.clear();
                    }
                    if svg_icon_button(ui, &mut self.ui_icons, "setting", false)
                        .on_hover_text(crate::tr("System Settings", "系统配置"))
                        .clicked()
                    {
                        self.config_open = true;
                        self.about_open = false;
                        self.filter_open = false;
                        self.filter_query.clear();
                        // 每次打开都以当前生效值为草稿起点。
                        self.config_draft = self.config_current.clone();
                    }
                });
            });
            ui.separator();

            // 底部状态栏只呈现警告 / 错误（`status_alert`），普通操作结果不显示。
            // 仍要先占住底部空间再画分栏，否则分栏按「剩余高度」铺满会把反馈挤出可视区。
            egui::TopBottomPanel::bottom("status_bar")
                .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(6.0, 3.0)))
                .show_inside(ui, |ui| {
                    if self.status_alert && !self.status.is_empty() {
                        ui.colored_label(egui::Color32::from_rgb(235, 145, 80), &self.status);
                    }
                });

            let available = ui.available_rect_before_wrap();
            ui.with_layout(Layout::left_to_right(egui::Align::TOP), |ui| {
                // 收起状态只留一个图标按钮的宽度，侧栏变成竖向工具条。
                // 宽度正好取按钮边长，是为了让侧栏右侧的分隔线跟顶部工具栏里
                // 「侧栏开关」右边那条对齐：两处都是「一个 side 宽的控件 + 一个
                // item_spacing + 一条 separator」，宽度相同、起点相同，线就重合。
                let sidebar_width = if self.sidebar_collapsed {
                    icon_button_side(ui).min(available.width() * 0.32)
                } else {
                    230.0f32.min(available.width() * 0.32)
                };
                ui.allocate_ui_with_layout(
                    Vec2::new(sidebar_width, available.height()),
                    Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        if self.sidebar_collapsed {
                            self.draw_sidebar_rail(ui);
                        } else {
                            self.draw_sidebar(ui);
                        }
                    },
                );
                let sep = ui.separator();
                // 分栏区左右两侧的留白要对称：分隔线右侧还有一段 item_spacing，
                // 而分栏区右边到窗口边缘只有面板留白，直接铺满会让左侧多出一截空白，
                // 看起来左栏比右栏宽、分隔线偏右。这里按两侧实际间距的差值收窄分栏区。
                let panes = ui.available_rect_before_wrap();
                let left_gap = (panes.left() - sep.rect.center().x).max(0.0);
                let right_gap = (ui.ctx().screen_rect().right() - panes.right()).max(0.0);
                let content_width =
                    (panes.width() - (left_gap - right_gap).max(0.0)).max(1.0);
                let content_height = available.height();
                match self.layout {
                    PaneLayout::Horizontal => {
                        self.draw_panes_horizontal(ui, content_width, content_height)
                    }
                    PaneLayout::Vertical => {
                        self.draw_panes_vertical(ui, content_width, content_height)
                    }
                }
            });
        });

        self.draw_crumb_menu(ctx);
        self.draw_delete_confirm(ctx);
        self.draw_drag_feedback(ctx);
        self.draw_transfer_confirm(ctx);
        self.draw_system_config(ctx);
        self.draw_about(ctx);
    }
}

impl FileExplorerApp {
    pub(crate) fn new(saved_window: Option<WindowState>, theme: Theme, system: SystemConfig) -> Self {
        let (icon_request_tx, icon_request_rx) = mpsc::channel::<(String, PathBuf)>();
        let (icon_result_tx, icon_result_rx) = mpsc::channel::<IconResult>();
        std::thread::spawn(move || {
            for (key, path) in icon_request_rx {
                match windows_icons::icon_rgba(&path) {
                    Some((rgba, width, height)) => {
                        let _ = icon_result_tx.send(IconResult::Ready {
                            key,
                            rgba,
                            width,
                            height,
                        });
                    }
                    None => {
                        let _ = icon_result_tx.send(IconResult::Failed(key));
                    }
                }
            }
        });
        // 优先按配置恢复每栏的路径；配置里没有 `[分栏]` 段（首次运行/旧版本）时
        // 才退回「两栏 + 当前目录」的默认布局。
        let saved = load_saved_layout();
        let (panes, layout, active_pane) = match &saved {
            Some(saved) => {
                let panes = restore_panes(saved);
                let active_pane = saved.active_pane.min(panes.len() - 1);
                (panes, saved.layout, active_pane)
            }
            // 配置里没有任何路径（首次运行，或 `[分栏]` 段为空）时，
            // 两栏都显示「驱动器列表」，而不是当前 exe 所在目录。
            None => (
                vec![FilePane::drives(), FilePane::drives()],
                PaneLayout::Horizontal,
                0,
            ),
        };
        let mut app = Self {
            panes,
            layout,
            drives: refresh_drives(),
            favorites: match load_favorites() {
                // 配置里显式写了收藏项就按文件来；段为空（或没有配置）时
                // 说明是首次运行 / 出厂模板，自动填入本机系统文件夹。
                // new() 末尾的 persist_config 会把结果写回配置文件。
                Some(list) if !list.is_empty() => list
                    .into_iter()
                    .map(|(label, path)| (favorite_label_for(&label, system.language), path))
                    .collect(),
                _ => default_favorites(),
            },
            active_pane,
            status: String::new(),
            status_alert: false,
            last_drive_refresh: Instant::now(),
            icons: HashMap::new(),
            icon_request_tx,
            icon_result_rx,
            pending_icons: HashSet::new(),
            loaded_real_icons: HashSet::new(),
            icons_initialized: false,
            path_edit_focused: false,
            path_edit_id: None,
            path_edit_rect: None,
            filter_open: false,
            filter_query: String::new(),
            filter_focus_pending: false,
            filter_edit_rect: None,
            prev_alnum: [false; 36],
            pending_permanent_delete: None,
            pending_transfer: None,
            drag_payload: None,
            pane_drop_zones: Vec::new(),
            crumb_menu: None,
            cut_paths: HashSet::new(),
            theme,
            applied_theme: None,
            // 上次退出（或上次点开关）时侧栏是收起的，就按收起状态启动；
            // 配置里缺 Sidebar 段或 Collapsed 键时默认展开，直接显示驱动器与收藏。
            sidebar_collapsed: load_sidebar_collapsed().unwrap_or(false),
            ui_icons: HashMap::new(),
            shell_icons: HashMap::new(),
            prev_delete_down: false,
            prev_ctrl_c_down: false,
            prev_ctrl_v_down: false,
            prev_ctrl_x_down: false,
            prev_ctrl_a_down: false,
            prev_esc_down: false,
            // 先把配置里的几何记下来：首帧还没上报真实窗口尺寸，
            // 启动时那次 persist_config 靠它把原值原样写回，不会把 [窗口] 抹掉。
            window_pos: saved_window.map(|state| state.pos),
            window_inner_size: saved_window.map(|state| state.inner_size),
            window_maximized: saved_window.map(|state| state.maximized).unwrap_or(false),
            pending_maximize: saved_window.map(|state| state.maximized).unwrap_or(false),
            about_open: false,
            config_open: false,
            config_draft: system.clone(),
            config_current: system.clone(),
            config_saved: system,
        };
        // 启动即落盘一次：既方便用户随后手工编辑，也让旧版本只有 `[收藏栏]`
        // 的配置补上 `[分栏]` 段。
        app.persist_config();
        app
    }

    /// 记录一次普通操作结果：不显示在底部状态栏，同时清掉上一条警告 / 错误。
    pub(crate) fn set_info(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_alert = false;
    }

    /// 记录一条警告 / 错误：底部状态栏以橙色显示。
    pub(crate) fn set_alert(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_alert = true;
    }

    pub(crate) fn navigate_active(&mut self, path: PathBuf) {
        let mut message = None;
        {
            let pane = &mut self.panes[self.active_pane];
            if let Err(error) = pane.active_mut().navigate(path) {
                message = Some(error.to_string());
            }
        }
        match message {
            Some(error) => self.set_alert(error),
            None => self.set_info(String::new()),
        }
    }

    pub(crate) fn add_pane(&mut self) {
        // 当前栏是驱动器列表时，新栏也用驱动器列表（空路径新建目录会失败）。
        if self.panes[self.active_pane].active_tab().source == TabSource::Drives {
            self.panes.push(FilePane::drives());
        } else {
            let path = self.panes[self.active_pane].active_tab().path.clone();
            self.panes.push(FilePane::new(path));
        }
        self.active_pane = self.panes.len() - 1;
        self.set_info(crate::tf!("Pane {} added", "已添加第 {} 栏", self.active_pane + 1));
    }

    pub(crate) fn remove_pane(&mut self) {
        if self.panes.len() <= 1 {
            self.set_alert(crate::tr("At least one pane must remain", "至少需要保留一栏").to_string());
            return;
        }
        let index = self.active_pane;
        self.panes.remove(index);
        self.active_pane = self.active_pane.min(self.panes.len() - 1);
        self.set_info(crate::tf!("Pane removed; {} panes remain", "已删除一栏，当前共 {} 栏", self.panes.len()));
    }

    /// 把指定目录加入收藏栏（右键标签页的「添加到收藏栏」走这里）。
    pub(crate) fn add_favorite_path(&mut self, path: PathBuf) {
        let name = title_of(&path);
        if name.is_empty() || path.parent().is_none() {
            self.set_alert(crate::tr("The root directory cannot be added to favorites", "根目录无法加入收藏").to_string());
            return;
        }
        if self.favorites.iter().any(|(_, favorite)| *favorite == path) {
            self.set_alert(crate::tr("This folder is already in favorites", "该文件夹已在收藏栏中").to_string());
            return;
        }
        self.favorites.push((name, path));
        self.set_info(crate::tr("Added to favorites", "已加入收藏栏").to_string());
        self.persist_config();
    }

    /// 从收藏栏移除指定目录（右键收藏条目的「移除」走这里）。
    pub(crate) fn remove_favorite_path(&mut self, path: &Path) {
        let before = self.favorites.len();
        self.favorites.retain(|(_, favorite)| favorite != path);
        if self.favorites.len() != before {
            self.set_info(crate::tf!("Removed from favorites: {}", "已从收藏栏移除：{}", path.file_name().unwrap_or_default().to_string_lossy()));
            self.persist_config();
        }
    }

    /// 当前窗口几何，供写配置使用；位置还没拿到时返回 `None`。
    pub(crate) fn window_state(&self) -> Option<WindowState> {
        Some(WindowState {
            pos: self.window_pos?,
            inner_size: self.window_inner_size?,
            maximized: self.window_maximized,
        })
    }

    /// 每帧记录窗口位置与大小。最小化时数据不可信（部分平台会给出 0），直接跳过；
    /// 最大化时只记 "已最大化" 而保留上一次的普通尺寸，取消最大化才能回到原样。
    ///
    /// 大小取 `screen_rect()`（egui 自己的内容区矩形）而不是 `viewport.inner_rect`：
    /// 后者在 0.29 的 Windows 实现里偶尔会给出 65535 这类哨兵值，写进配置就废了。
    /// 另外对所有数值做一次合理性检查，异常时保留上一次的好值。
    pub(crate) fn track_window(&mut self, ctx: &egui::Context) {
        let (outer, maximized, minimized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.outer_rect,
                viewport.maximized.unwrap_or(false),
                viewport.minimized.unwrap_or(false),
            )
        });
        if minimized {
            return;
        }
        if maximized {
            self.window_maximized = true;
            return;
        }
        self.window_maximized = false;
        if let Some(outer) = outer {
            let pos = outer.min;
            if pos.x.is_finite() && pos.y.is_finite() && pos.x.abs() < 20000.0 && pos.y.abs() < 20000.0
            {
                self.window_pos = Some(pos);
            }
        }
        let size = ctx.screen_rect().size();
        if (200.0..=20000.0).contains(&size.x) && (150.0..=20000.0).contains(&size.y) {
            self.window_inner_size = Some(size);
        }
    }

    /// 把当前收藏栏与分栏路径写回配置文件；失败时在状态栏追加提示，不打断操作。
    pub(crate) fn persist_config(&mut self) {
        if let Err(error) = write_config(
            &self.favorites,
            self.layout,
            &self.panes,
            self.active_pane,
            self.sidebar_collapsed,
            self.theme,
            self.window_state(),
            self.config_saved.clone(),
        ) {
            let message = crate::tf!("{} (failed to save settings: {})", "{}（配置写入失败：{}）", self.status, error);
            self.set_alert(message);
        }
    }

}

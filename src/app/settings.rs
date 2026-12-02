//! 系统配置的生效与回滚、字体与语言切换后的刷新。

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// 让草稿值生效；`persist = true` 时同时写回配置文件。
    pub(crate) fn apply_system_config(&mut self, ctx: &egui::Context, persist: bool) {
        let config = self.config_draft.clone();
        let previous = self.config_current.clone();
        let font_ok = self.apply_font_settings(ctx, &config);
        let mut reload = false;
        if config.show_hidden_system != previous.show_hidden_system {
            set_show_hidden_system(config.show_hidden_system);
            reload = true;
        }
        self.config_current = config.clone();
        if config.language != previous.language {
            set_language(config.language);
            self.refresh_localized_views();
        }
        if reload {
            self.reload_all_tabs();
        }
        if !font_ok {
            self.set_alert(crate::tr(
                "No usable font file found; the previous font is kept.",
                "未找到可用字体文件，已保留原字体。",
            ));
        } else if persist {
            self.config_saved = config;
            self.persist_config();
            self.set_info(crate::tr("System settings saved", "系统配置已保存"));
        } else {
            self.set_info(crate::tr(
                "System settings applied (not saved to config file)",
                "系统配置已应用（未保存到配置文件）",
            ));
        }
    }

    /// 取消：丢弃草稿，并撤销本次「应用」带来的临时改动，回到已保存的配置。
    pub(crate) fn cancel_system_config(&mut self, ctx: &egui::Context) {
        let config = self.config_saved.clone();
        let previous = self.config_current.clone();
        let font_ok = self.apply_font_settings(ctx, &config);
        let mut reload = false;
        if config.show_hidden_system != previous.show_hidden_system {
            set_show_hidden_system(config.show_hidden_system);
            reload = true;
        }
        self.config_current = config.clone();
        if config.language != previous.language {
            set_language(config.language);
            self.refresh_localized_views();
        }
        self.config_draft = config;
        if reload {
            self.reload_all_tabs();
        }
        if font_ok {
            self.set_info(crate::tr(
                "System settings changes canceled",
                "已取消系统配置修改",
            ));
        } else {
            self.set_alert(crate::tr(
                "No usable font file found; the previous font is kept.",
                "未找到可用字体文件，已保留原字体。",
            ));
        }
    }

    /// 应用字体与字号：两者都能在运行时切换，不必重启。返回是否找到可用字体。
    pub(crate) fn apply_font_settings(&mut self, ctx: &egui::Context, config: &SystemConfig) -> bool {
        let font_changed = config.font != self.config_current.font;
        let size_changed = config.font_size != self.config_current.font_size;
        let mut font_ok = true;
        if font_changed {
            font_ok = install_chinese_font(ctx, &font_candidates_for(&config.font));
            // 字形宽度变了，行缓存里的排版结果必须按新字体重建。
            self.invalidate_row_caches();
            ctx.request_repaint();
        }
        if size_changed {
            install_font_size(ctx, f32::from(config.font_size));
        }
        font_ok
    }

    /// 字体或语言切换后丢弃行缓存，让文字按新字形重新排版。
    pub(crate) fn invalidate_row_caches(&mut self) {
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                tab.row_cache = None;
            }
        }
    }

    /// 语言切换后刷新那些缓存了文案的视图（驱动器类型名、虚拟标签标题）。
    pub(crate) fn refresh_localized_views(&mut self) {
        self.drives = refresh_drives();
        for (label, _) in &mut self.favorites {
            *label = favorite_label_for(label, self.config_current.language);
        }
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                if tab.source == TabSource::Drives {
                    tab.title = crate::tr("Drives", "驱动器").to_string();
                }
                // 行缓存里存着「Folder」这类文字，重建后才会用新语言。
                tab.row_cache = None;
            }
        }
    }

    /// 配置变化后刷新所有分栏、所有标签页里缓存的目录内容。
    pub(crate) fn reload_all_tabs(&mut self) {
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                let _ = tab.reload();
            }
        }
    }

}

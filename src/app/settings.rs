//! Applying and rolling back system settings, and refresh after font or language changes.

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// Apply the draft values; when `persist = true`, also write them back to the config file.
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

    /// Cancel: discard the draft and undo temporary changes from this Apply, returning to the saved settings.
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

    /// Apply font and font size: both can be changed at runtime without a restart. Returns whether a usable font was found.
    pub(crate) fn apply_font_settings(&mut self, ctx: &egui::Context, config: &SystemConfig) -> bool {
        let font_changed = config.font != self.config_current.font;
        let size_changed = config.font_size != self.config_current.font_size;
        let mut font_ok = true;
        if font_changed {
            font_ok = install_chinese_font(ctx, &font_candidates_for(&config.font));
            // Glyph widths changed, so layout results in the row cache must be rebuilt with the new font.
            self.invalidate_row_caches();
            ctx.request_repaint();
        }
        if size_changed {
            install_font_size(ctx, f32::from(config.font_size));
        }
        font_ok
    }

    /// Discard the row cache after a font or language switch so text is re-laid out with the new glyphs.
    pub(crate) fn invalidate_row_caches(&mut self) {
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                tab.row_cache = None;
            }
        }
    }

    /// After a language switch, refresh views that cached text (drive type names, virtual tab titles).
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
                // The row cache stores strings like "Folder"; it needs rebuilding to use the new language.
                tab.row_cache = None;
            }
        }
    }

    /// After a config change, refresh cached directory content in every pane and every tab.
    pub(crate) fn reload_all_tabs(&mut self) {
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                let _ = tab.reload();
            }
        }
    }

}

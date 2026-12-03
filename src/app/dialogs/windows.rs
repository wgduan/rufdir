use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// About window: shows version, build info, tech stack and license.
    /// Close via the title bar X / Esc / the Close button; the two centered windows are mutually exclusive.
    pub(crate) fn draw_about(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let mut close = escape;
        // Use a local copy for Window::open to avoid borrowing self mutably for both `&mut self.about_open`
        // and `&mut self.ui_icons` inside the closure; sync back to the fields at the end.
        let mut open = true;
        let _ = egui::Window::new(configured_window_title(
            "About Rufdir",
            "关于 Rufdir",
            self.config_current.font_size,
        ))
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
                                crate::tr("Version"),
                                env!("RUFDIR_VERSION")
                            ))
                            .color(ui.visuals().weak_text_color()),
                        );
                    });
                });
                ui.add_space(10.0);
                ui.label(crate::tr("A fast dual-pane file manager for Windows, with multi-tab browsing, drag-and-drop transfers and fully persisted UI state."));
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                egui::Grid::new("about_info_grid")
                    .num_columns(2)
                    .spacing([16.0, 5.0])
                    .show(ui, |ui| {
                        let rows: [(&str, String); 7] = [
                            (crate::tr("Version"), env!("RUFDIR_VERSION").to_string()),
                            (crate::tr("Build date"), "2026-12-02".to_string()),
                            (crate::tr("Platform"), "Windows (x64)".to_string()),
                            (crate::tr("Built with"), "Rust · eframe / egui 0.29.1".to_string()),
                            (
                                crate::tr("UI font"),
                                format!(
                                    "{} · {} px",
                                    font_display_name(&self.config_current.font),
                                    self.config_current.font_size
                                ),
                            ),
                            (crate::tr("License"), "MIT".to_string()),
                            (crate::tr("Copyright"), "© 2026 David Duan".to_string()),
                        ];
                        for (key, value) in rows {
                            ui.label(egui::RichText::new(key).strong());
                            ui.label(value);
                            ui.end_row();
                        }
                    });
                // Bottom button bar: bottom_up keeps the Close button flush with the window bottom.
                ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(crate::tr("Close")).clicked() {
                            close = true;
                        }
                    });
                });
            });
        if close || !open {
            self.about_open = false;
        }
    }

    /// System settings window: draft values -> Apply takes effect immediately without writing to disk / Save applies and writes
    /// / Cancel rolls back to the saved settings. Three buttons at the bottom right.
    pub(crate) fn draw_system_config(&mut self, ctx: &egui::Context) {
        if !self.config_open {
            return;
        }
        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let mut apply = false;
        let mut save = false;
        let mut cancel = escape;
        // Window size follows only the "effective font size", completely decoupled from the draft: dragging the slider and
        // changing the size back and forth leaves the window unchanged; only Apply / Save / Cancel actually change the UI
        // font size, and then the window scales by the same ratio, avoiding clipped content at large sizes.
        let scale = (f32::from(self.config_current.font_size) / f32::from(FONT_SIZE_DEFAULT))
            .clamp(0.9, 2.0);
        egui::Window::new(configured_window_title(
            "System Settings",
            "系统配置",
            self.config_current.font_size,
        ))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            // Explicit fixed size: when the window height is unconstrained, cross-axis centering would stretch the window to
            // nearly full screen height and put the buttons in the middle instead of the bottom right.
            // Do not show the title bar X: closing always goes through Cancel or Esc, keeping one semantic path.
            .fixed_size([460.0 * scale, 400.0 * scale])
            .show(ctx, |ui| {
                // Pin the button bar to the bottom, outside the content scroll: Apply / Save / Cancel stay visible and clickable
                // at any font size and content height.
                // The panel remembers its last height; include the effective font size in its Id so it recalculates
                // for the new glyphs, avoiding a large blank area at the bottom when going from 32px back to 16px.
                let footer_id = egui::Id::new("system_config_footer")
                    .with(self.config_current.font_size);
                egui::TopBottomPanel::bottom(footer_id)
                    .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(0.0, 6.0)))
                    .show_inside(ui, |ui| {
                        // Under right_to_left layout, earlier buttons are placed on the right, so the visual order is still
                        // "Apply / Save / Cancel".
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(crate::tr("Cancel")).clicked() {
                                cancel = true;
                            }
                            if ui.button(crate::tr("Save")).clicked() {
                                save = true;
                            }
                            if ui.button(crate::tr("Apply")).clicked() {
                                apply = true;
                            }
                        });
                    });
                // The upper part scrolls: after applying a larger font size in the window, content that exceeds the fixed
                // size will not clip widgets or cover the buttons. At normal sizes the content fits and
                // no scrollbar appears.
                egui::CentralPanel::default()
                    .frame(egui::Frame::none())
                    .show_inside(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // Control order: Language -> Font / Font size -> Show hidden / system files.
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(crate::tr("Language"))
                                            .strong(),
                                    );
                                    // Options come from the language files discovered at startup:
                                    // dropping a new lang/<code>.json beside the exe adds it here automatically.
                                    egui::ComboBox::from_id_salt("system_language")
                                        .selected_text(self.config_draft.language.label())
                                        .width(140.0)
                                        .show_ui(ui, |ui| {
                                            for (code, label) in language_choices() {
                                                let language = Language::from_config(code)
                                                    .unwrap_or_else(Language::default);
                                                ui.selectable_value(
                                                    &mut self.config_draft.language,
                                                    language,
                                                    label.clone(),
                                                );
                                            }
                                        });
                                });
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(crate::tr("Takes effect on the whole interface after Apply or Save."))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(10.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(crate::tr("Appearance"))
                                        .strong(),
                                );
                                ui.add_space(6.0);
                                let selected_font = font_display_name(&self.config_draft.font);
                                ui.horizontal(|ui| {
                                    ui.label(crate::tr("Font"));
                                    // Options come from a full scan of the system font directory, usually hundreds of entries,
                                    // so the popup list has its own scroll area; full names from the font files are shown.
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
                                    ui.label(crate::tr("Font size"));
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.config_draft.font_size,
                                            FONT_SIZE_MIN..=FONT_SIZE_MAX,
                                        )
                                        .suffix(" px"),
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(crate::tr("Shows each font's full name from its name table, sorted alphabetically; fonts without a readable name fall back to the file name. Default: Microsoft YaHei on Chinese Windows, Segoe UI otherwise. Takes effect after Apply or Save."))
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(12.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(crate::tr("File list"))
                                        .strong(),
                                );
                                ui.add_space(6.0);
                                ui.checkbox(
                                    &mut self.config_draft.show_hidden_system,
                                    crate::tr("Show hidden / system files"),
                                );
                                ui.label(
                                    egui::RichText::new(crate::tr("When enabled, directories with Hidden or System attributes are shown in the file list; when disabled they are filtered out."))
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

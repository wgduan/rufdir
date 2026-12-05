//! App-side integration for the native DirectShow video preview.

use crate::prelude::*;
use crate::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

const CONTROLS_HEIGHT: f32 = 28.0;
const GAP: f32 = 5.0;
const PLAY_WIDTH: f32 = 22.0;
const PLAY_HEIGHT: f32 = 20.0;
const SLIDER_HEIGHT: f32 = 18.0;
const VOLUME_ICON_WIDTH: f32 = 18.0;
const VOLUME_ICON_HEIGHT: f32 = 20.0;
const VOLUME_SLIDER_WIDTH: f32 = 60.0;
const VOLUME_INNER_GAP: f32 = 4.0;
const VOLUME_GROUP_WIDTH: f32 = VOLUME_ICON_WIDTH + VOLUME_INNER_GAP + VOLUME_SLIDER_WIDTH;

/// Split the control strip into exact rectangles: play on the left, volume on the right,
/// seek slider filling everything between them. egui's `add_sized` cannot resize a Slider
/// because the widget always uses `spacing.slider_width`, so the caller must size it too.
fn control_rects(row: egui::Rect) -> (egui::Rect, egui::Rect, egui::Rect) {
    let center_y = row.center().y;
    let play = egui::Rect::from_min_size(
        egui::pos2(row.left(), center_y - PLAY_HEIGHT * 0.5),
        Vec2::new(PLAY_WIDTH, PLAY_HEIGHT),
    );
    let volume = egui::Rect::from_min_size(
        egui::pos2(
            row.right() - VOLUME_GROUP_WIDTH,
            center_y - VOLUME_ICON_HEIGHT * 0.5,
        ),
        Vec2::new(VOLUME_GROUP_WIDTH, VOLUME_ICON_HEIGHT),
    );
    let seek_left = play.right() + GAP;
    let seek_width = (volume.left() - GAP - seek_left).max(40.0);
    let seek = egui::Rect::from_min_size(
        egui::pos2(seek_left, center_y - SLIDER_HEIGHT * 0.5),
        Vec2::new(seek_width, SLIDER_HEIGHT),
    );
    (play, seek, volume)
}

fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let hours = total / 3600;
    let minutes = (total / 60) % 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{:02}:{:02}:{:02}", hours, minutes, secs)
    } else {
        format!("{:02}:{:02}", minutes, secs)
    }
}

/// Always fill the preview direction matching the video's longer side.
/// Landscape videos fill the full width; portrait videos fill the full height. When the shorter
/// side overflows, the native playback window region crops it instead of shrinking the long side.
fn fit_video_rect(area: egui::Rect, aspect: f32) -> egui::Rect {
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect.clamp(0.1, 10.0)
    } else {
        16.0 / 9.0
    };
    let area_size = area.size().max(Vec2::splat(1.0));
    let mut size = area_size;
    if aspect >= 1.0 {
        size.x = area_size.x;
        size.y = size.x / aspect;
    } else {
        size.y = area_size.y;
        size.x = size.y * aspect;
    }
    let min = egui::pos2(
        area.left() + (area.width() - size.x) * 0.5,
        area.top() + (area.height() - size.y) * 0.5,
    );
    egui::Rect::from_min_size(min, size)
}

/// Small clickable play/pause glyph drawn directly so no extra icon resource is needed.
fn draw_play_pause_icon(ui: &mut egui::Ui, playing: bool, enabled: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(22.0, 20.0), egui::Sense::click());
    let visuals = ui.style().interact(&response);
    let fill = if !enabled {
        ui.visuals().widgets.inactive.bg_fill
    } else if response.hovered() || response.has_focus() {
        visuals.bg_fill
    } else {
        egui::Color32::TRANSPARENT
    };
    if fill != egui::Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 4.0, fill);
    }
    let color = if enabled {
        ui.visuals().widgets.active.text_color()
    } else {
        ui.visuals().widgets.inactive.text_color()
    };
    let center = rect.center();
    if playing {
        for offset in [-3.5, 3.5] {
            ui.painter().rect_filled(
                egui::Rect::from_center_size(
                    egui::pos2(center.x + offset, center.y),
                    Vec2::new(3.0, 12.0),
                ),
                1.0,
                color,
            );
        }
    } else {
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(center.x - 5.0, center.y - 6.0),
                egui::pos2(center.x + 6.0, center.y),
                egui::pos2(center.x - 5.0, center.y + 6.0),
            ],
            color,
            egui::Stroke::NONE,
        ));
    }
    response
}

/// Common speaker glyph; the number of sound waves follows the current volume level.
fn draw_volume_icon(ui: &mut egui::Ui, rect: egui::Rect, volume: f32, enabled: bool) {
    let color = if enabled {
        ui.visuals().widgets.active.text_color()
    } else {
        ui.visuals().widgets.inactive.text_color()
    };
    let center = rect.center();
    let painter = ui.painter();
    painter.rect_filled(
        egui::Rect::from_min_size(
            egui::pos2(center.x - 8.0, center.y - 3.0),
            Vec2::new(4.0, 6.0),
        ),
        1.0,
        color,
    );
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(center.x - 4.0, center.y - 3.0),
            egui::pos2(center.x + 1.0, center.y - 6.0),
            egui::pos2(center.x + 1.0, center.y + 6.0),
            egui::pos2(center.x - 4.0, center.y + 3.0),
        ],
        color,
        egui::Stroke::NONE,
    ));
    let stroke = egui::Stroke::new(1.5_f32, color);
    if volume > 0.0 {
        painter.line_segment(
            [
                egui::pos2(center.x + 3.0, center.y - 2.5),
                egui::pos2(center.x + 6.0, center.y - 5.5),
            ],
            stroke,
        );
    }
    if volume > 0.5 {
        painter.line_segment(
            [
                egui::pos2(center.x + 3.0, center.y + 2.5),
                egui::pos2(center.x + 6.0, center.y + 5.5),
            ],
            stroke,
        );
    }
}

impl FileExplorerApp {
    /// Cache the top-level HWND once; DirectShow needs it as the parent of its video window.
    pub(crate) fn capture_host_window(&mut self, frame: &mut eframe::Frame) {
        if self.host_hwnd.is_some() {
            return;
        }
        if let Ok(handle) = frame.window_handle() {
            if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                self.host_hwnd = Some(isize::from(win32.hwnd));
            }
        }
    }

    /// Release the current video graph before switching preview file or closing the tab.
    pub(crate) fn close_video(&mut self) {
        if let Some(mut player) = self.video_player.take() {
            player.hide();
        }
        self.video_path = None;
    }

    pub(crate) fn hide_video(&mut self) {
        if let Some(player) = self.video_player.as_mut() {
            player.hide();
        }
    }

    /// Returns `true` when a new graph was created, so playback can start after placement.
    fn ensure_video(
        &mut self,
        path: &Path,
        rect: egui::Rect,
        clip: egui::Rect,
        scale: f32,
    ) -> Result<bool, String> {
        if self.video_player.is_some() && self.video_path.as_deref() == Some(path) {
            return Ok(false);
        }
        self.close_video();
        let owner = self
            .host_hwnd
            .ok_or_else(|| "host window handle is missing".to_string())?;
        // Pass the final geometry to open(): Media Foundation binds to the HWND size at engine
        // creation, so a 1x1 initial window would only show one blinking pixel on first preview.
        let mut player =
            crate::platform::windows_video::VideoPlayer::open(path, owner, rect, clip, scale)
                .map_err(|error| format!("open video: {error}"))?;
        // Every new preview starts at the current system volume. Slider changes below only
        // affect this player instance and never touch the system mix.
        let volume = crate::platform::windows_video::system_volume();
        let _ = player.set_volume(volume);
        self.video_volume = volume;
        self.video_player = Some(player);
        self.video_path = Some(path.to_path_buf());
        Ok(true)
    }

    /// Replace a Media Foundation player that failed asynchronously with the LAV graph.
    fn retry_video_with_lav(
        &mut self,
        path: &Path,
        rect: egui::Rect,
        clip: egui::Rect,
        scale: f32,
        owner: isize,
    ) -> Result<(), String> {
        let needs_fallback = self
            .video_player
            .as_ref()
            .map_or(false, |player| player.can_fallback_to_lav());
        if !needs_fallback {
            return Ok(());
        }
        let result = self
            .video_player
            .as_mut()
            .expect("fallback player")
            .fallback_to_lav(path, owner, rect, clip, scale);
        if let Err(error) = result {
            self.close_video();
            return Err(format!("lav fallback: {error}"));
        }
        if let Some(player) = self.video_player.as_mut() {
            let _ = player.set_volume(self.video_volume);
        }
        Ok(())
    }

    /// Draw the video at its native aspect ratio and put the controls at the very bottom.
    /// Returns the DirectShow failure reason so the caller can show the cached thumbnail and a
    /// precise hint. The controls are always drawn: disabled when no player is available.
    pub(crate) fn draw_video_preview(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
    ) -> Result<(), String> {
        self.poll_video();
        let fallback_aspect = self
            .previews
            .get(path)
            .and_then(|data| data.image_bytes())
            .filter(|(_, width, height)| *width > 0 && *height > 0)
            .map(|(_, width, height)| width as f32 / height as f32)
            .unwrap_or(16.0 / 9.0);
        // Reserve the exact rectangle egui gives the preview content; the bottom 28 points are
        // kept for the control strip. This must happen before open() so the native window can be
        // created at the right size instead of the initial 1x1 placeholder.
        let mut available = ui.available_rect_before_wrap();
        available.set_bottom((available.bottom() - CONTROLS_HEIGHT).max(available.top() + 1.0));
        let area = available.size().max(Vec2::splat(1.0));
        let (area_rect, _) = ui.allocate_exact_size(area, egui::Sense::hover());
        let scale = ui.ctx().pixels_per_point();
        let owner = self.host_hwnd.unwrap_or(0);
        let initial_aspect = self
            .video_player
            .as_ref()
            .map_or(fallback_aspect, |player| player.aspect_ratio());
        let initial_rect = fit_video_rect(area_rect, initial_aspect);
        // Media Foundation reports unsupported containers asynchronously. Switch to the bundled
        // LAV graph as soon as that failure is visible instead of leaving a cached thumbnail.
        self.retry_video_with_lav(path, initial_rect, area_rect, scale, owner)?;
        let opened = match self.ensure_video(path, initial_rect, area_rect, scale) {
            Ok(opened) => opened,
            Err(error) => {
                self.draw_video_controls(ui, false);
                return Err(error);
            }
        };
        if let Some(code) = self
            .video_player
            .as_ref()
            .and_then(|player| player.failure())
        {
            let error = format!("media engine error: {code}");
            self.close_video();
            self.draw_video_controls(ui, false);
            return Err(error);
        }
        let aspect = self
            .video_player
            .as_ref()
            .map_or(fallback_aspect, |player| player.aspect_ratio());
        let video_rect = fit_video_rect(area_rect, aspect);
        let placement = if let Some(player) = self.video_player.as_mut() {
            player
                .place(video_rect, area_rect, scale, owner)
                .map_err(|error| format!("place video: {error}"))
        } else {
            Err("video player is missing".to_string())
        };
        let result = match placement {
            Ok(()) => {
                if opened {
                    if let Some(player) = self.video_player.as_mut() {
                        let _ = player.play();
                    }
                }
                Ok(())
            }
            Err(error) => Err(error),
        };
        if result.is_err() {
            // A hidden or mispositioned native overlay must not cover the egui controls.
            self.close_video();
        }
        self.draw_video_controls(ui, result.is_ok());
        result
    }

    fn draw_video_controls(&mut self, ui: &mut egui::Ui, enabled: bool) {
        let playing = self
            .video_player
            .as_ref()
            .map_or(false, |player| player.is_playing());
        let row_rect = ui.available_rect_before_wrap();
        let (row_rect, _) = ui.allocate_exact_size(row_rect.size(), egui::Sense::hover());
        let (play_rect, seek_rect, volume_rect) = control_rects(row_rect);

        let toggle = ui
            .allocate_new_ui(egui::UiBuilder::new().max_rect(play_rect), |ui| {
                draw_play_pause_icon(ui, playing, enabled)
            })
            .inner;
        if toggle.clicked() {
            if let Some(player) = self.video_player.as_mut() {
                if playing {
                    let _ = player.pause();
                } else {
                    let _ = player.play();
                }
            }
        }

        let (position, duration) = self.video_player.as_ref().map_or((0.0, 0.0), |player| {
            (player.position_secs(), player.duration_secs())
        });
        let mut seek = position;
        let slider = egui::Slider::new(&mut seek, 0.0..=duration.max(1.0)).show_value(false);
        let previous_width = ui.spacing().slider_width;
        ui.spacing_mut().slider_width = seek_rect.width();
        let response = ui
            .add_enabled_ui(enabled, |ui| ui.put(seek_rect, slider))
            .inner;
        ui.spacing_mut().slider_width = previous_width;
        if response.changed() {
            if let Some(player) = self.video_player.as_mut() {
                let _ = player.seek_secs(seek);
            }
        }
        response.on_hover_text(format!("{} / {}", format_time(seek), format_time(duration)));

        self.draw_volume_group(ui, volume_rect, enabled);
    }

    /// Right-aligned speaker icon plus a draggable 0..1 slider. The value only changes this
    /// preview's backend volume; it never writes the system mixer.
    fn draw_volume_group(&mut self, ui: &mut egui::Ui, group_rect: egui::Rect, enabled: bool) {
        let mut changed = None;
        let initial = self.video_volume;
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(group_rect), |ui| {
            let center_y = group_rect.center().y;
            let slider_rect = egui::Rect::from_min_size(
                egui::pos2(
                    group_rect.right() - VOLUME_SLIDER_WIDTH,
                    center_y - SLIDER_HEIGHT * 0.5,
                ),
                Vec2::new(VOLUME_SLIDER_WIDTH, SLIDER_HEIGHT),
            );
            let icon_rect = egui::Rect::from_min_size(
                egui::pos2(
                    slider_rect.left() - VOLUME_INNER_GAP - VOLUME_ICON_WIDTH,
                    center_y - VOLUME_ICON_HEIGHT * 0.5,
                ),
                Vec2::new(VOLUME_ICON_WIDTH, VOLUME_ICON_HEIGHT),
            );
            let mut volume = initial;
            let slider = egui::Slider::new(&mut volume, 0.0..=1.0).show_value(false);
            let previous_width = ui.spacing().slider_width;
            ui.spacing_mut().slider_width = VOLUME_SLIDER_WIDTH;
            let response = ui
                .add_enabled_ui(enabled, |ui| ui.put(slider_rect, slider))
                .inner;
            ui.spacing_mut().slider_width = previous_width;
            if response.changed() {
                changed = Some(volume);
            }
            response.on_hover_text(format!("{}%", (volume * 100.0).round() as i32));
            draw_volume_icon(ui, icon_rect, volume, enabled);
        });
        if let Some(volume) = changed {
            self.video_volume = volume.clamp(0.0, 1.0);
            if let Some(player) = self.video_player.as_mut() {
                let _ = player.set_volume(self.video_volume);
            }
        }
    }

    fn poll_video(&mut self) {
        if let Some(player) = self.video_player.as_mut() {
            player.poll();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{control_rects, fit_video_rect, format_time, GAP, PLAY_WIDTH, VOLUME_GROUP_WIDTH};
    use crate::prelude::Vec2;

    #[test]
    fn video_time_strings_are_padded() {
        assert_eq!(format_time(0.0), "00:00");
        assert_eq!(format_time(9.9), "00:09");
        assert_eq!(format_time(65.0), "01:05");
        assert_eq!(format_time(3661.0), "01:01:01");
    }

    #[test]
    fn controls_split_full_row_with_volume_right_aligned() {
        let row = egui::Rect::from_min_size(egui::pos2(10.0, 100.0), Vec2::new(400.0, 28.0));
        let (play, seek, volume) = control_rects(row);
        assert!((play.width() - PLAY_WIDTH).abs() < 0.001);
        assert!((play.left() - row.left()).abs() < 0.001);
        assert!((volume.right() - row.right()).abs() < 0.001);
        assert!((volume.width() - VOLUME_GROUP_WIDTH).abs() < 0.001);
        assert!((seek.left() - play.right() - GAP).abs() < 0.001);
        assert!((volume.left() - seek.right() - GAP).abs() < 0.001);
        assert!(
            (seek.width() - (row.width() - PLAY_WIDTH - VOLUME_GROUP_WIDTH - GAP * 2.0)).abs()
                < 0.001
        );
    }

    #[test]
    fn slider_put_uses_configured_width() {
        egui::__run_test_ui(|ui| {
            let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(250.0, 18.0));
            let mut value = 0.5_f64;
            let previous = ui.spacing().slider_width;
            ui.spacing_mut().slider_width = rect.width();
            let response = ui.put(
                rect,
                egui::Slider::new(&mut value, 0.0..=1.0).show_value(false),
            );
            ui.spacing_mut().slider_width = previous;
            assert!((response.rect.width() - rect.width()).abs() < 0.001);
            assert!((response.rect.left() - rect.left()).abs() < 0.001);
        });
    }

    #[test]
    fn video_rect_always_fills_long_side() {
        let tall_area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(100.0, 200.0));
        let landscape = fit_video_rect(tall_area, 16.0 / 9.0);
        assert!((landscape.width() - tall_area.width()).abs() < 0.001);
        assert!(landscape.height() < tall_area.height());
        assert!((landscape.width() / landscape.height() - 16.0 / 9.0).abs() < 0.001);
        assert!((landscape.center().x - tall_area.center().x).abs() < 0.001);
        assert!((landscape.center().y - tall_area.center().y).abs() < 0.001);

        let wide_area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(200.0, 100.0));
        let portrait = fit_video_rect(wide_area, 9.0 / 16.0);
        assert!((portrait.height() - wide_area.height()).abs() < 0.001);
        assert!(portrait.width() < wide_area.width());
        assert!((portrait.width() / portrait.height() - 9.0 / 16.0).abs() < 0.001);
        assert!((portrait.center().x - wide_area.center().x).abs() < 0.001);
        assert!((portrait.center().y - wide_area.center().y).abs() < 0.001);

        // A short/wide pane still fills by width; the overflow is handled by the clip region.
        let clipped = fit_video_rect(wide_area, 16.0 / 9.0);
        assert!((clipped.width() - wide_area.width()).abs() < 0.001);
        assert!(clipped.height() > wide_area.height());
        assert!((clipped.width() / clipped.height() - 16.0 / 9.0).abs() < 0.001);

        // A narrow/tall pane still fills by height; the overflow is clipped the same way.
        let clipped = fit_video_rect(tall_area, 9.0 / 16.0);
        assert!((clipped.height() - tall_area.height()).abs() < 0.001);
        assert!(clipped.width() > tall_area.width());
        assert!((clipped.width() / clipped.height() - 9.0 / 16.0).abs() < 0.001);
    }
}

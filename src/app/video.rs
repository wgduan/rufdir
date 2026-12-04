//! App-side integration for the native DirectShow video preview.

use crate::prelude::*;
use crate::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

const CONTROLS_HEIGHT: f32 = 28.0;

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

/// Fill the preview direction that matches the video's longer side, without cropping.
/// Landscape videos fill the full width; portrait videos fill the full height. The shorter
/// side stays fully visible, falling back to a plain contain fit when it would overflow.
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
        if size.y > area_size.y {
            size.y = area_size.y;
            size.x = size.y * aspect;
        }
    } else {
        size.y = area_size.y;
        size.x = size.y * aspect;
        if size.x > area_size.x {
            size.x = area_size.x;
            size.y = size.x / aspect;
        }
    }
    let min = egui::pos2(
        area.left() + (area.width() - size.x) * 0.5,
        area.top() + (area.height() - size.y) * 0.5,
    );
    egui::Rect::from_min_size(min, size)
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
        let player =
            crate::platform::windows_video::VideoPlayer::open(path, owner, rect, clip, scale)
                .map_err(|error| format!("open video: {error}"))?;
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
        Ok(())
    }

    /// Draw the video at its native aspect ratio and put the controls at the very bottom.
    /// Returns the DirectShow failure reason so the caller can show the cached thumbnail and a
    /// precise hint. The controls are always drawn: disabled when no player is available.
    pub(crate) fn draw_video_preview(&mut self, ui: &mut egui::Ui, path: &Path) -> Result<(), String> {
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
        if let Some(code) = self.video_player.as_ref().and_then(|player| player.failure()) {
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
        let label = if playing {
            crate::tr("Pause")
        } else {
            crate::tr("Play")
        };
        ui.horizontal(|ui| {
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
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
            let slider_width = ui.available_width().max(40.0);
            let mut seek = position;
            let slider = egui::Slider::new(&mut seek, 0.0..=duration.max(1.0)).show_value(false);
            let response = ui
                .add_enabled_ui(enabled, |ui| {
                    ui.add_sized(Vec2::new(slider_width, 18.0), slider)
                })
                .inner;
            if response.changed() {
                if let Some(player) = self.video_player.as_mut() {
                    let _ = player.seek_secs(seek);
                }
            }
            response.on_hover_text(format!("{} / {}", format_time(seek), format_time(duration)));
        });
    }

    fn poll_video(&mut self) {
        if let Some(player) = self.video_player.as_mut() {
            player.poll();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fit_video_rect, format_time};
    use crate::prelude::Vec2;

    #[test]
    fn video_time_strings_are_padded() {
        assert_eq!(format_time(0.0), "00:00");
        assert_eq!(format_time(9.9), "00:09");
        assert_eq!(format_time(65.0), "01:05");
        assert_eq!(format_time(3661.0), "01:01:01");
    }

    #[test]
    fn video_rect_fills_long_side_without_cropping() {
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

        // A short/wide pane cannot fit a landscape frame by width, so fall back to contain.
        let contained = fit_video_rect(wide_area, 16.0 / 9.0);
        assert!((contained.height() - wide_area.height()).abs() < 0.001);
        assert!(contained.width() < wide_area.width());
        assert!((contained.width() / contained.height() - 16.0 / 9.0).abs() < 0.001);

        // A narrow/tall pane cannot fit a portrait frame by height, so fall back to contain.
        let contained = fit_video_rect(tall_area, 9.0 / 16.0);
        assert!((contained.width() - tall_area.width()).abs() < 0.001);
        assert!(contained.height() < tall_area.height());
        assert!((contained.width() / contained.height() - 9.0 / 16.0).abs() < 0.001);
    }
}

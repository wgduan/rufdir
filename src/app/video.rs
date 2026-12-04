//! App-side integration for the native DirectShow video preview.

use crate::prelude::*;
use crate::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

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

    fn ensure_video(&mut self, path: &Path) -> bool {
        if self.video_player.is_some() && self.video_path.as_deref() == Some(path) {
            return true;
        }
        self.close_video();
        let Some(owner) = self.host_hwnd else {
            return false;
        };
        let Some(player) = crate::platform::windows_video::VideoPlayer::open(path, owner) else {
            return false;
        };
        self.video_player = Some(player);
        self.video_path = Some(path.to_path_buf());
        true
    }

    /// Draw the video placeholder and playback controls. Returns false when DirectShow cannot
    /// render the file, so the caller can show the cached thumbnail and a hint instead. The
    /// controls are always drawn: disabled when no player is available, so they never disappear.
    pub(crate) fn draw_video_preview(&mut self, ui: &mut egui::Ui, path: &Path) -> bool {
        self.poll_video();
        let opened = self.ensure_video(path);
        let available = ui.available_size();
        let viewport = Vec2::new(available.x.max(80.0), (available.y - 56.0).max(80.0));
        let (rect, _) = ui.allocate_exact_size(viewport, egui::Sense::hover());
        let mut placed = false;
        if opened {
            let scale = ui.ctx().pixels_per_point();
            let owner = self.host_hwnd.unwrap_or(0);
            if let Some(player) = self.video_player.as_mut() {
                placed = player.place(rect, scale, owner);
            }
            // A mispositioned native child window can cover the egui controls; drop it and fall back.
            if !placed {
                self.close_video();
            }
        }
        let enabled = opened && placed;
        ui.add_space(4.0);
        self.draw_video_controls(ui, enabled);
        enabled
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
            if ui
                .add_enabled(enabled, egui::Button::new(crate::tr("Stop")))
                .clicked()
            {
                if let Some(player) = self.video_player.as_mut() {
                    let _ = player.stop();
                }
            }
            let (position, duration) = self.video_player.as_ref().map_or((0.0, 0.0), |player| {
                (player.position_secs(), player.duration_secs())
            });
            ui.label(format_time(position));
            ui.label("/");
            ui.label(format_time(duration));
        });
        let duration = self
            .video_player
            .as_ref()
            .map_or(0.0, |player| player.duration_secs());
        let mut position = self
            .video_player
            .as_ref()
            .map_or(0.0, |player| player.position_secs());
        let slider = egui::Slider::new(&mut position, 0.0..=duration.max(1.0)).show_value(false);
        if ui.add_enabled(enabled, slider).changed() {
            if let Some(player) = self.video_player.as_mut() {
                let _ = player.seek_secs(position);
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
    use super::format_time;

    #[test]
    fn video_time_strings_are_padded() {
        assert_eq!(format_time(0.0), "00:00");
        assert_eq!(format_time(9.9), "00:09");
        assert_eq!(format_time(65.0), "01:05");
        assert_eq!(format_time(3661.0), "01:01:01");
    }
}

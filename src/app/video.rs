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
    /// render the file, so the caller can show the cached thumbnail and a hint instead.
    pub(crate) fn draw_video_preview(&mut self, ui: &mut egui::Ui, path: &Path) -> bool {
        self.poll_video();
        if !self.ensure_video(path) {
            return false;
        }
        let available = ui.available_size();
        let viewport = Vec2::new(available.x.max(80.0), (available.y - 52.0).max(80.0));
        let (rect, _) = ui.allocate_exact_size(viewport, egui::Sense::hover());
        let scale = ui.ctx().pixels_per_point();
        let owner = self.host_hwnd.unwrap_or(0);
        if let Some(player) = self.video_player.as_mut() {
            player.place(rect, scale, owner);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let playing = self
                .video_player
                .as_ref()
                .map_or(false, |player| player.is_playing());
            let label = if playing {
                crate::tr("Pause")
            } else {
                crate::tr("Play")
            };
            if ui.button(label).clicked() {
                if let Some(player) = self.video_player.as_mut() {
                    if playing {
                        let _ = player.pause();
                    } else {
                        let _ = player.play();
                    }
                }
            }
            if ui.button(crate::tr("Stop")).clicked() {
                if let Some(player) = self.video_player.as_mut() {
                    let _ = player.stop();
                }
            }
            if let Some(player) = self.video_player.as_ref() {
                ui.label(format_time(player.position_secs()));
                ui.label("/");
                ui.label(format_time(player.duration_secs()));
            }
        });
        let duration = self
            .video_player
            .as_ref()
            .map_or(0.0, |player| player.duration_secs());
        if duration > 0.0 {
            let mut position = self
                .video_player
                .as_ref()
                .map_or(0.0, |player| player.position_secs());
            let response = ui.add(
                egui::Slider::new(&mut position, 0.0..=duration).show_value(false),
            );
            if response.changed() {
                if let Some(player) = self.video_player.as_mut() {
                    let _ = player.seek_secs(position);
                }
            }
        }
        true
    }

    fn poll_video(&mut self) {
        if let Some(player) = self.video_player.as_mut() {
            player.poll();
        }
    }
}

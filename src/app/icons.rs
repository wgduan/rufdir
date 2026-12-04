//! Icon polling: build the built-in placeholders and pick up decoded Shell icons off the UI thread.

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
            // Cache drives and ordinary folders separately, so drive icons returned by the Shell do not
            // overwrite the shared __folder__ icon after the drives list has been shown.
            self.icons
                .insert("__drive__".to_string(), self.icons["__folder__"].clone());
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
}

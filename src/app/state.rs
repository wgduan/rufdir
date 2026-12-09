use crate::prelude::*;
use crate::*;

/// Whether the raw input contains an actual pointer movement. `MouseMoved` is optional in egui
/// integrations, so accept both it and `PointerMoved`.
pub(crate) fn pointer_moved(input: &egui::RawInput) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_)
        )
    })
}

/// Whether the raw input contains a key press. Key events arrive before egui's focus pass, so
/// keyboard navigation can hide the row hover highlight before the file list is drawn.
pub(crate) fn key_pressed(input: &egui::RawInput) -> bool {
    input
        .events
        .iter()
        .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
}

impl FileExplorerApp {
    /// Record an ordinary operation result: not shown in the bottom status bar, and clears the previous warning / error.
    pub(crate) fn set_info(&mut self, message: impl Into<String>) {
        let message = message.into();
        if !message.is_empty() {
            crate::debug_log!(" {}", message);
        }
        self.status = message;
        self.status_alert = false;
    }

    /// Record a warning / error: shown in orange in the bottom status bar and kept in all builds.
    pub(crate) fn set_alert(&mut self, message: impl Into<String>) {
        let message = message.into();
        crate::error_log!(" {}", message);
        self.status = message;
        self.status_alert = true;
    }

    pub(crate) fn navigate_active(&mut self, path: PathBuf) {
        crate::debug_log!("navigate: pane {} -> {}", self.active_pane, path.display());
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
        // When the current pane is the drives list, the new pane also uses the drives list (a new directory from an empty path would fail).
        if self.panes[self.active_pane].active_tab().source == TabSource::Drives {
            self.panes.push(FilePane::drives());
        } else {
            let path = self.panes[self.active_pane].active_tab().path.clone();
            self.panes.push(FilePane::new(path));
        }
        self.active_pane = self.panes.len() - 1;
        self.set_info(crate::tf!("Pane {} added", self.active_pane + 1));
    }

    pub(crate) fn remove_pane(&mut self) {
        if self.panes.len() <= 1 {
            self.set_alert(crate::tr("At least one pane must remain").to_string());
            return;
        }
        let index = self.active_pane;
        self.panes.remove(index);
        self.active_pane = self.active_pane.min(self.panes.len() - 1);
        self.set_info(crate::tf!("Pane removed; {} panes remain", self.panes.len()));
    }

    /// Add a directory to favorites (used by the tab context menu "Add to favorites").
    /// Root directories have no parent but are valid favorites; `title_of` falls back to the
    /// full path for them, so only an empty label needs to be rejected.
    pub(crate) fn add_favorite_path(&mut self, path: PathBuf) {
        let Some(entry) = favorite_entry_for(path) else {
            self.set_alert(crate::tr("The directory has no name").to_string());
            return;
        };
        if self
            .favorites
            .iter()
            .any(|(_, favorite)| *favorite == entry.1)
        {
            self.set_alert(crate::tr("This folder is already in favorites").to_string());
            return;
        }
        self.favorites.push(entry);
        self.set_info(crate::tr("Added to favorites").to_string());
        self.persist_config();
    }

    /// Remove a directory from favorites (used by the favorite item context menu "Remove").
    pub(crate) fn remove_favorite_path(&mut self, path: &Path) {
        let before = self.favorites.len();
        self.favorites.retain(|(_, favorite)| favorite != path);
        if self.favorites.len() != before {
            self.set_info(crate::tf!("Removed from favorites: {}", path.file_name().unwrap_or_default().to_string_lossy()));
            self.persist_config();
        }
    }

    /// Move a favorite to a new position. `insert_at` is the target slot in the original list,
    /// i.e. the item currently at that index ends up after the moved one. No-op returns false.
    pub(crate) fn reorder_favorite(
        favorites: &mut Vec<(String, PathBuf)>,
        from: usize,
        insert_at: usize,
    ) -> bool {
        if from >= favorites.len()
            || insert_at > favorites.len()
            || from == insert_at
            || from + 1 == insert_at
        {
            return false;
        }
        let item = favorites.remove(from);
        let target = if from < insert_at {
            insert_at - 1
        } else {
            insert_at
        };
        favorites.insert(target, item);
        true
    }

    /// Current window geometry for writing config; returns `None` until the position is available.
    pub(crate) fn window_state(&self) -> Option<WindowState> {
        Some(WindowState {
            pos: self.window_pos?,
            inner_size: self.window_inner_size?,
            maximized: self.window_maximized,
        })
    }

    /// Record window position and size every frame. Skip when minimized (some platforms report 0);
    /// when maximized, record only "maximized" and keep the previous normal size so unmaximizing restores it.
    ///
    /// Take the size from `screen_rect()` (egui's own content rect) rather than `viewport.inner_rect`:
    /// the latter sometimes returns sentinel values like 65535 in egui 0.29 on Windows, which would ruin the config.
    /// Also sanity-check all values and keep the last good ones if anything looks wrong.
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

    /// Ask the background thread to enumerate drives. Coalesce requests while one is in flight so a
    /// slow drive cannot pile up work; never call `refresh_drives()` on the UI thread.
    pub(crate) fn request_drive_refresh(&mut self) {
        if !self.drive_refresh_pending && self.drive_req_tx.send(()).is_ok() {
            self.drive_refresh_pending = true;
        }
    }

    /// Pick up a finished drive enumeration without blocking. Called every frame.
    pub(crate) fn poll_drive_refresh(&mut self) {
        if self.drive_refresh_pending {
            if let Ok(drives) = self.drive_result_rx.try_recv() {
                self.drives = drives;
                self.drive_refresh_pending = false;
            }
        }
    }

    /// Write current favorites and pane paths back to config; on failure append a hint to the status bar without interrupting the operation.
    pub(crate) fn persist_config(&mut self) {
        if let Err(error) = write_config(
            &self.favorites,
            self.layout,
            &self.panes,
            self.active_pane,
            self.sidebar_collapsed,
            self.sidebar_width,
            self.theme,
            self.window_state(),
            self.config_saved.clone(),
        ) {
            let message = crate::tf!("{} (failed to save settings: {})", self.status, error);
            self.set_alert(message);
        }
    }

}

#[cfg(test)]
mod tests {
    use super::{key_pressed, pointer_moved};

    #[test]
    fn pointer_events_are_detected() {
        let mut input = egui::RawInput::default();
        assert!(!pointer_moved(&input));
        input.events.push(egui::Event::PointerMoved(egui::pos2(1.0, 2.0)));
        assert!(pointer_moved(&input));

        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::MouseMoved(egui::vec2(1.0, 2.0)));
        assert!(pointer_moved(&input));
    }

    #[test]
    fn key_press_events_are_detected() {
        let mut input = egui::RawInput::default();
        assert!(!key_pressed(&input));
        input.events.push(egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        assert!(!key_pressed(&input));
        input.events.push(egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        assert!(key_pressed(&input));
    }
}

/// Build the `(label, path)` stored for a favorite. Root directories have no parent, which is
/// valid, but an entirely empty path has no usable label.
pub(crate) fn favorite_entry_for(path: PathBuf) -> Option<(String, PathBuf)> {
    let name = title_of(&path);
    if name.is_empty() {
        return None;
    }
    Some((name, path))
}

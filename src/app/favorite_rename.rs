//! In-place rename of a favorite's display label: Enter commits, Esc cancels.

use crate::prelude::*;
use crate::*;

/// Locate the row even if the list was reordered while the editor was open.
fn favorite_slot(favorites: &[(String, PathBuf)], rename: &FavoriteRename) -> Option<usize> {
    favorites
        .iter()
        .position(|(_, path)| *path == rename.path)
        .or_else(|| (rename.index < favorites.len()).then_some(rename.index))
}

impl FileExplorerApp {
    /// Open the editor over the original sidebar row, with the whole label selected.
    pub(crate) fn begin_favorite_rename(&mut self, index: usize, path: PathBuf, name: String) {
        let display = self
            .favorites
            .get(index)
            .map(|(_, entry)| entry.display().to_string())
            .unwrap_or_else(|| path.display().to_string());
        self.favorite_drag_from = None;
        self.favorite_rename = Some(FavoriteRename {
            path,
            name,
            index,
            focus_pending: true,
            cancel_requested: false,
        });
        crate::debug_log!("favorite rename started: {}", display);
    }

    /// Finish the rename after the sidebar has drawn the editor and written the current text back.
    pub(crate) fn finish_favorite_rename(&mut self, ctx: &egui::Context) {
        let Some(rename) = self.favorite_rename.clone() else {
            return;
        };
        let (enter, escape) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Enter),
                input.key_pressed(egui::Key::Escape),
            )
        });
        // The editor id must match the one used in `draw_sidebar`, so clicking another
        // favorite (or any widget outside the editor) cancels the in-place rename.
        let field_id = egui::Id::new(("favorite_rename", &rename.path));
        let focus_lost = ctx
            .memory(|memory| memory.had_focus_last_frame(field_id) && !memory.has_focus(field_id));
        if escape || rename.cancel_requested || crate::app::cancel_on_focus_loss(focus_lost, enter)
        {
            self.favorite_rename = None;
            crate::debug_log!("favorite rename canceled: {}", rename.path.display());
            return;
        }
        if !enter {
            return;
        }

        let name = rename.name.trim().to_string();
        if name.is_empty() {
            self.set_alert(crate::tr("Enter a name").to_string());
            if let Some(state) = self.favorite_rename.as_mut() {
                state.name = rename.name;
                state.focus_pending = true;
            }
            return;
        }
        let Some(slot) = favorite_slot(&self.favorites, &rename) else {
            self.favorite_rename = None;
            self.set_alert(
                crate::tf!(
                    "Favorite folder no longer exists: {}",
                    rename.path.display()
                )
                .to_string(),
            );
            return;
        };
        if self.favorites[slot].0 == name {
            self.favorite_rename = None;
            return;
        }
        self.favorites[slot].0 = name.clone();
        self.favorite_rename = None;
        crate::debug_log!("favorite renamed: {} -> {}", rename.path.display(), name);
        self.set_info(crate::tf!("Renamed to {}", name));
        // The label lives in config.ini's [Favorites] section; save it immediately.
        self.persist_config();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(index: usize, path: &str) -> FavoriteRename {
        FavoriteRename {
            path: PathBuf::from(path),
            name: "New name".to_string(),
            index,
            focus_pending: false,
            cancel_requested: false,
        }
    }

    #[test]
    fn rename_finds_row_by_path_after_reorder() {
        let favorites = vec![
            ("B".to_string(), PathBuf::from("C:\\b")),
            ("A".to_string(), PathBuf::from("C:\\a")),
        ];
        let rename = pending(1, "C:\\b");
        assert_eq!(favorite_slot(&favorites, &rename), Some(0));
    }

    #[test]
    fn rename_falls_back_to_captured_index_when_path_is_gone() {
        let favorites = vec![("A".to_string(), PathBuf::from("C:\\a"))];
        let rename = pending(0, "C:\\removed");
        assert_eq!(favorite_slot(&favorites, &rename), Some(0));
    }
}

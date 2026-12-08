    use std::path::{Path, PathBuf};

    pub fn show_multi(
        _ctx: &egui::Context,
        _paths: &[PathBuf],
        _pos: egui::Pos2,
    ) -> Result<crate::MenuResult, String> {
        Ok(crate::MenuResult::Dismissed)
    }

    pub fn show_multi_with_new(
        _ctx: &egui::Context,
        _paths: &[PathBuf],
        _pos: egui::Pos2,
    ) -> Result<crate::MenuResult, String> {
        Ok(crate::MenuResult::Dismissed)
    }

    pub fn show_folder_background(
        _ctx: &egui::Context,
        _path: &Path,
        _pos: egui::Pos2,
    ) -> Result<crate::MenuResult, String> {
        Ok(crate::MenuResult::Dismissed)
    }

    use std::path::PathBuf;

    pub fn show_multi(
        _ctx: &egui::Context,
        _paths: &[PathBuf],
        _pos: egui::Pos2,
    ) -> Result<crate::MenuResult, String> {
        Ok(crate::MenuResult::Dismissed)
    }

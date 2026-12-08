//! Config file `config.ini`: paths, favorites, pane layout, window geometry and system settings.

use crate::prelude::*;

mod guard;
mod load;
mod store;
mod system;

pub(crate) use guard::*;
pub(crate) use load::*;
pub(crate) use store::*;
pub(crate) use system::*;

/// Config path: prefer `%APPDATA%\Rufdir\config.ini`; if APPDATA is unavailable, fall back to
/// the executable's directory (portable use). Plain text rather than JSON means backslashes in paths need no escaping,
/// so manual editing does not run into escaping pitfalls.
/// Fixed config location: `config.ini` next to the executable.
/// This lets the whole folder (exe + resources + config.ini) be copied anywhere and work immediately.
pub(crate) fn config_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("config.ini")))
}

/// Older versions kept config in `%APPDATA%\Rufdir\config.ini`. Only when there is no config next to the exe
/// read it once and migrate it, so upgrading does not lose accumulated favorites.
pub(crate) fn legacy_config_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    if appdata.is_empty() {
        return None;
    }
    Some(PathBuf::from(appdata).join("Rufdir").join("config.ini"))
}

/// Factory template shipped next to the exe as `config.default.ini`. The release zip deliberately
/// does NOT contain `config.ini`, so extracting a new version over an old install can never wipe
/// the user's own settings. A fresh install (or a damaged config) is seeded from this template.
pub(crate) fn config_template_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("config.default.ini")))
}

/// Minimal fallback used only when the shipped template is itself missing and a damaged config
/// needs rebuilding. Contains every section the loaders understand.
pub(crate) const MINIMAL_CONFIG: &str = "[Favorites]\n\n[Panes]\nLayout=horizontal\nActivePane=0\n\n[Sidebar]\nCollapsed=0\nWidth=230\n\n[System]\nShowHiddenSystem=0\nLanguage=en\nFont=\nFontSize=12\n\n[Theme]\nMode=rust\n\n[Window]\n";

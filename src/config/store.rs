use crate::prelude::*;
use crate::*;

/// Write favorites, pane layout, sidebar state and window geometry back to the config file
/// (write a temporary file then rename, so a power loss mid-write cannot leave a truncated config).
pub(crate) fn write_config(
    favorites: &[(String, PathBuf)],
    layout: PaneLayout,
    panes: &[FilePane],
    active_pane: usize,
    sidebar_collapsed: bool,
    sidebar_width: f32,
    theme: Theme,
    window: Option<WindowState>,
    system: SystemConfig,
) -> io::Result<()> {
    let Some(path) = config_path() else {
        crate::error_log!("config write failed: no writable config directory");
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            crate::tr("Could not find a writable config directory"),
        ));
    };
    if let Some(dir) = path.parent() {
        if let Err(error) = fs::create_dir_all(dir) {
            crate::error_log!("config directory {} unavailable: {}", dir.display(), error);
            return Err(error);
        }
    }
    let mut text = String::from(
        "# Rufdir configuration\n\
         # [Favorites] one directory per line: path=display name (name optional, defaults to folder name)\n\
         #   Left empty on first run; Rufdir fills it with your system folders and saves back.\n\
         # [Panes] saved tabs of each pane: PaneN=active index|path|path...\n\
         #   An empty path shows the drive list; lines starting with # or ; are comments.\n\
         # [Sidebar] Collapsed=1 for a narrow icon rail; Width=expanded sidebar width in px.\n\
         # [System] ShowHiddenSystem=0/1; Language=<lang code>; Font=<font name>; FontSize=8-32 (UI text px).\n\
         #   Language: file name of a lang/<code>.json beside the exe (en, zh, ...).\n\
         #   Font: any .ttf/.ttc/.otf/.otc in the Windows Fonts folder, by file name\n\
         #     without extension (the drop-down shows its full font name); a full\n\
         #     font name is accepted too. Empty = Microsoft YaHei on Chinese Windows,\n\
         #     Segoe UI otherwise.\n\
         # [Theme] last used color scheme: dark, light or rust.\n\
         # [Window] last window position (outer top-left) and inner size, in logical pixels.\n\
         #   Left empty on first run; Rufdir opens at the screen's top-left corner at 1150x800.\n\
         # Rewritten automatically on exit; manual edits take effect on next start.\n\n[Favorites]\n",
    );
    for (label, entry) in favorites {
        text.push_str(&entry.to_string_lossy());
        text.push('=');
        text.push_str(&favorite_label_for(label, system.language));
        text.push('\n');
    }
    text.push_str("\n[Panes]\n");
    text.push_str("Layout=");
    text.push_str(match layout {
        PaneLayout::Horizontal => "horizontal",
        PaneLayout::Vertical => "vertical",
    });
    text.push('\n');
    text.push_str(&format!("ActivePane={active_pane}\n"));
    for (index, pane) in panes.iter().enumerate() {
        // Preview tabs are transient and must not be restored on the next launch; remap the active index
        // to the remaining saved tabs so the restored pane opens on the same real tab.
        let mut saved_active = 0usize;
        let mut saved_count = 0usize;
        for (tab_index, tab) in pane.tabs.iter().enumerate() {
            if tab.source == TabSource::Preview {
                continue;
            }
            if tab_index == pane.active {
                saved_active = saved_count;
            }
            saved_count += 1;
        }
        text.push_str(&format!("Pane{index}={saved_active}"));
        for tab in pane.tabs.iter().filter(|tab| tab.source != TabSource::Preview) {
            text.push('|');
            // The drives list has no path; leave it empty (read back as "drives list").
            if tab.source == TabSource::Directory {
                text.push_str(&tab.path.to_string_lossy());
            }
        }
        text.push('\n');
    }
    text.push_str("\n[Sidebar]\n");
    text.push_str(&format!("Collapsed={}\n", u8::from(sidebar_collapsed)));
    text.push_str(&format!("Width={:.0}\n", sidebar_width));
    text.push_str("\n[System]\n");
    text.push_str("# Show directories with Hidden or System attributes (0 = hide, 1 = show).\n");
    text.push_str(&format!(
        "ShowHiddenSystem={}\n",
        u8::from(system.show_hidden_system)
    ));
    text.push_str("# UI language: code = file name of a lang/<code>.json next to the exe\n#   (en = English, zh = Chinese); unknown codes fall back to en.\n");
    text.push_str(&format!("Language={}\n", system.language.config_value()));
    text.push_str("# Font: installed Windows font file name (drop-down shows its full name);\n#   a full font name is accepted too; empty uses the system default.\n");
    text.push_str(&format!("Font={}\n", system.font));
    text.push_str("# FontSize: UI text size in px (8-32).\n");
    text.push_str(&format!("FontSize={}\n", system.font_size));
    text.push_str("\n[Theme]\n");
    text.push_str(&format!("Mode={}\n", theme.config_value()));
    // Always keep the [Window] section header: leave it empty when there is no geometry, so startup uses the default size/position.
    text.push_str("\n[Window]\n");
    if let Some(window) = window {
        text.push_str(&format!(
            "Position={:.0},{:.0}\n",
            window.pos.x, window.pos.y
        ));
        text.push_str(&format!(
            "Size={:.0},{:.0}\n",
            window.inner_size.x, window.inner_size.y
        ));
        text.push_str(&format!("Maximized={}\n", u8::from(window.maximized)));
    }
    let temp = path.with_extension("ini.tmp");
    if let Err(error) = fs::write(&temp, text) {
        crate::error_log!(
            "config temp file {} not writable: {}",
            temp.display(),
            error
        );
        return Err(error);
    }
    if let Err(error) = fs::rename(&temp, &path) {
        let _ = fs::remove_file(&temp);
        crate::error_log!("config replace {} failed: {}", path.display(), error);
        return Err(error);
    }
    crate::debug_log!("config written: {}", path.display());
    Ok(())
}

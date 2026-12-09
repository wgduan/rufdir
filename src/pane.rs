//! Pane: a set of tabs and its active tab.

use crate::prelude::*;
use crate::*;

pub(crate) struct FilePane {
    pub(crate) tabs: Vec<Tab>,
    pub(crate) active: usize,
}

impl FilePane {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            tabs: vec![Tab::new(path)],
            active: 0,
        }
    }

    pub(crate) fn active_tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub(crate) fn active_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    pub(crate) fn drives() -> Self {
        Self {
            tabs: vec![Tab::drives()],
            active: 0,
        }
    }

    /// Construct a pane from an already built set of tabs (used when restoring from config).
    pub(crate) fn from_tabs(mut tabs: Vec<Tab>, active: usize) -> Self {
        if tabs.is_empty() {
            tabs.push(Tab::drives());
        }
        let active = active.min(tabs.len() - 1);
        Self { tabs, active }
    }

    /// Create a new tab inheriting the current tab's location; if the current one is the drives list, the new tab is too.
    /// A preview tab has no directory of its own, so a new tab uses its parent folder instead.
    pub(crate) fn new_tab_like_active(&mut self) {
        let tab = self.active_tab();
        let next = match tab.source {
            TabSource::Drives => Tab::drives(),
            TabSource::Preview => tab
                .path
                .parent()
                .filter(|path| path.is_dir())
                .map(|path| Tab::new(path.to_path_buf()))
                .unwrap_or_else(Tab::drives),
            TabSource::Directory | TabSource::Network => Tab::new(tab.path.clone()),
        };
        self.tabs.push(next);
        self.active = self.tabs.len() - 1;
    }

    pub(crate) fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        // A preview tab is transient: it may be closed even when it is the only tab in the pane.
        if self.tabs.len() <= 1 && self.tabs[index].source != TabSource::Preview {
            return;
        }
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.tabs.push(Tab::drives());
            self.active = 0;
            return;
        }
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        } else if index < self.active {
            self.active -= 1;
        }
    }
}

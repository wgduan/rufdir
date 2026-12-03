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
    pub(crate) fn new_tab_like_active(&mut self) {
        if self.active_tab().source == TabSource::Drives {
            self.tabs.push(Tab::drives());
        } else {
            let path = self.active_tab().path.clone();
            self.tabs.push(Tab::new(path));
        }
        self.active = self.tabs.len() - 1;
    }

    pub(crate) fn close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        } else if index < self.active {
            self.active -= 1;
        }
    }
}

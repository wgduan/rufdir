//! 分栏：一组标签页与其活动标签。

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

    /// 用一组已建好的标签构造分栏（按配置文件恢复时用）。
    pub(crate) fn from_tabs(mut tabs: Vec<Tab>, active: usize) -> Self {
        if tabs.is_empty() {
            tabs.push(Tab::drives());
        }
        let active = active.min(tabs.len() - 1);
        Self { tabs, active }
    }

    /// 新建标签并继承当前标签的位置；当前是驱动器列表时新标签也是驱动器列表。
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

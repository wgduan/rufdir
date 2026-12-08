//! Quick-filter input: rising-edge key polling, filter lifetime and file-list navigation keys.

use crate::prelude::*;
use crate::*;

/// Physical navigation-key state forwarded from the shortcut handler while the filter input is focused.
pub(crate) struct FilterNavKeys {
    pub(crate) up_down: bool,
    pub(crate) down_down: bool,
    pub(crate) up_pressed: bool,
    pub(crate) down_pressed: bool,
    pub(crate) page_up_pressed: bool,
    pub(crate) page_down_pressed: bool,
    pub(crate) home_pressed: bool,
    pub(crate) end_pressed: bool,
    pub(crate) return_pressed: bool,
    pub(crate) shift: bool,
    pub(crate) ctrl: bool,
    pub(crate) alt: bool,
}

impl FilterNavKeys {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        up_down: bool,
        down_down: bool,
        up_pressed: bool,
        down_pressed: bool,
        page_up_pressed: bool,
        page_down_pressed: bool,
        home_pressed: bool,
        end_pressed: bool,
        return_pressed: bool,
        shift: bool,
        ctrl: bool,
        alt: bool,
    ) -> Self {
        Self {
            up_down,
            down_down,
            up_pressed,
            down_pressed,
            page_up_pressed,
            page_down_pressed,
            home_pressed,
            end_pressed,
            return_pressed,
            shift,
            ctrl,
            alt,
        }
    }
}

/// True when the query was opened in a different directory than the active tab's current path.
pub(crate) fn filter_dir_changed(filter_dir: Option<&PathBuf>, current: &Path) -> bool {
    filter_dir.map_or(true, |dir| dir.as_path() != current)
}

impl FileExplorerApp {
    /// First just-pressed letter/digit since the last frame. Ctrl/Alt combinations are ignored.
    pub(crate) fn poll_filter_keys<F: Fn(i32) -> bool>(
        &mut self,
        down: &F,
        shift_held: bool,
    ) -> Option<char> {
        let mut typed = None;
        for index in 0..36usize {
            let virtual_key = if index < 10 {
                0x30 + index as i32
            } else {
                0x41 + (index - 10) as i32
            };
            let pressed = down(virtual_key);
            if pressed && !self.prev_alnum[index] && typed.is_none() {
                typed = Some(if index < 10 {
                    char::from(b'0' + index as u8)
                } else {
                    let letter = char::from(b'A' + (index - 10) as u8);
                    if shift_held {
                        letter
                    } else {
                        letter.to_ascii_lowercase()
                    }
                });
            }
            self.prev_alnum[index] = pressed;
        }
        typed
    }

    /// Drop filter state without touching egui focus.
    pub(crate) fn clear_filter_state(&mut self) {
        if self.filter_open {
            crate::debug_log!("filter: close (query={:?})", self.filter_query);
        }
        self.filter_open = false;
        self.filter_query.clear();
        self.filter_dir = None;
        self.filter_focus_pending = false;
    }

    /// Close the filter and surrender egui focus so no stale TextEdit keeps the navigation keys.
    pub(crate) fn close_filter(&mut self, ctx: &egui::Context) {
        self.clear_filter_state();
        ctx.memory_mut(|mem| {
            if mem.focused() == Some(filter_edit_id()) {
                mem.surrender_focus(filter_edit_id());
            }
        });
    }

    /// Navigating to another directory invalidates the query; clear it before the new list is drawn.
    /// Called once per frame before other shortcuts, so every navigation path is covered.
    pub(crate) fn sync_filter_with_directory(&mut self, ctx: &egui::Context) {
        if !self.filter_open {
            return;
        }
        let path = self.panes[self.active_pane].active_tab().path.clone();
        if filter_dir_changed(self.filter_dir.as_ref(), &path) {
            crate::debug_log!("filter: directory changed to {}, clearing", path.display());
            self.close_filter(ctx);
        }
    }

    /// The filter TextEdit keeps ownership of text keys, but file-list navigation still works.
    /// Dialogs, the address bar and drags keep their usual exclusive behaviour.
    pub(crate) fn filter_navigation_allowed(&self, filter_edit_focused: bool) -> bool {
        filter_edit_focused
            && self.filter_open
            && !self.path_edit_focused
            && !Self::address_bar_editing(&self.panes)
            && self.pending_permanent_delete.is_none()
            && self.pending_transfer.is_none()
            && self.pending_rename.is_none()
            && self.favorite_rename.is_none()
            && !self.config_open
            && !self.about_open
            && self.drag_payload.is_none()
            && self.native_drag_rx.is_none()
    }

    /// Apply this frame's typed character (if any) to the filter. Returns true when Esc was
    /// consumed, so the shortcut handler does not also cancel a cut or close a dialog.
    pub(crate) fn update_filter_input(
        &mut self,
        ctx: &egui::Context,
        typed: Option<char>,
        filter_edit_focused: bool,
        alt: bool,
        ctrl: bool,
        esc_pressed: bool,
    ) -> bool {
        if esc_pressed && self.filter_open {
            self.close_filter(ctx);
            return true;
        }
        if (self.path_edit_focused || Self::address_bar_editing(&self.panes)) && self.filter_open {
            self.close_filter(ctx);
        }
        let blocked = self.path_edit_focused
            || Self::address_bar_editing(&self.panes)
            || self.pending_permanent_delete.is_some()
            || self.pending_transfer.is_some()
            || self.pending_rename.is_some()
            || self.favorite_rename.is_some()
            || self.config_open
            || self.about_open
            || self.drag_payload.is_some()
            || self.native_drag_rx.is_some();
        if !blocked && !alt && !ctrl {
            if let Some(character) = typed {
                if !self.filter_open {
                    self.filter_open = true;
                    self.filter_dir = Some(self.panes[self.active_pane].active_tab().path.clone());
                    self.filter_query.clear();
                    self.filter_query.push(character);
                    self.filter_focus_pending = true;
                    crate::debug_log!("filter: opened in pane {}", self.active_pane);
                } else if !filter_edit_focused {
                    // Clicking the file list drops focus; keep appending and refocus the input.
                    self.filter_query.push(character);
                    self.filter_focus_pending = true;
                }
                crate::debug_log!("filter query: {:?}", self.filter_query);
            }
        }
        false
    }

    /// Consume Up/Down, PageUp/PageDown and Enter for the active file list while typing a filter.
    /// Other keys stay with the TextEdit. Returns true when a navigation action was taken.
    pub(crate) fn handle_filter_navigation(&mut self, keys: FilterNavKeys) -> bool {
        if keys.ctrl || keys.alt {
            return false;
        }
        if keys.return_pressed && !keys.shift {
            self.open_selected_item();
            return true;
        }
        if keys.page_up_pressed || keys.page_down_pressed {
            self.move_selection_page(if keys.page_up_pressed { -1 } else { 1 }, keys.shift);
            self.arrow_repeat = None;
            return true;
        }
        if keys.home_pressed || keys.end_pressed {
            self.move_selection_edge(keys.home_pressed, keys.shift);
            return true;
        }
        let (delta, repeat) = crate::app::navigation::arrow_repeat_step(
            self.arrow_repeat,
            keys.up_down,
            keys.down_down,
            keys.up_pressed,
            keys.down_pressed,
            Instant::now(),
        );
        self.arrow_repeat = repeat;
        if let Some(delta) = delta {
            self.move_selection(delta, keys.shift);
            return true;
        }
        false
    }
}

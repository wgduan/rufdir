//! Tab drag completion: reorder inside a pane or move the tab to another pane.

use crate::prelude::*;
use crate::*;

impl FileExplorerApp {
    /// Resolve the drop when the pointer is released. The zones were rebuilt while the panes
    /// were drawn this frame, so the hit test uses the current layout.
    pub(crate) fn finish_tab_drag(&mut self, ctx: &egui::Context) {
        let (released, pointer_down, escape) = ctx.input(|input| {
            (
                input.pointer.primary_released(),
                input.pointer.primary_down(),
                input.key_pressed(egui::Key::Escape),
            )
        });
        let Some(drag) = self.tab_drag else {
            return;
        };
        if escape {
            self.tab_drag = None;
            return;
        }
        if !released {
            // A lost button-up (e.g. the window lost focus) must not leave a drag stuck.
            if !pointer_down {
                self.tab_drag = None;
            }
            return;
        }
        self.tab_drag = None;
        let Some(pos) = ctx.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        let Some(target) = resolve_tab_drop(&self.tab_drop_zones, pos) else {
            return;
        };
        if self.move_tab(drag, target.pane, target.insert) {
            if drag.pane == target.pane {
                self.set_info(crate::tr("Tab order updated").to_string());
            } else {
                self.set_info(crate::tr("Tab moved to the other pane").to_string());
            }
        }
    }

    /// Remove a tab from its source pane and insert it at the requested slot.
    pub(crate) fn move_tab(&mut self, from: TabDrag, to_pane: usize, insert: usize) -> bool {
        let moved = move_tab_in_panes(&mut self.panes, from, to_pane, insert);
        if moved {
            self.active_pane = to_pane;
        }
        moved
    }
}

/// Pane-level tab move, kept separate from app state so it can be unit tested directly.
pub(crate) fn move_tab_in_panes(
    panes: &mut [FilePane],
    from: TabDrag,
    to_pane: usize,
    insert: usize,
) -> bool {
    if from.pane >= panes.len() || to_pane >= panes.len() {
        return false;
    }
    // Preview tabs are transient and follow the originating pane's focus; moving them would
    // leave that focus tracking pointing at the wrong pane.
    if panes[from.pane]
        .tabs
        .get(from.index)
        .map_or(true, |tab| tab.source == TabSource::Preview)
    {
        return false;
    }
    if from.pane == to_pane {
        let pane = &mut panes[from.pane];
        if from.index >= pane.tabs.len() || pane.tabs.len() <= 1 {
            return false;
        }
        let active = pane.active;
        let tab = pane.tabs.remove(from.index);
        let mut slot = insert.min(pane.tabs.len());
        if from.index < slot {
            slot -= 1;
        }
        if slot == from.index {
            pane.tabs.insert(slot, tab);
            return false;
        }
        pane.tabs.insert(slot, tab);
        pane.active = reorder_active(active, from.index, slot);
        return true;
    }

    let source = &mut panes[from.pane];
    if from.index >= source.tabs.len() {
        return false;
    }
    // The last ordinary tab must stay: a pane always needs one real location.
    if source.tabs.len() == 1 && source.tabs[from.index].source != TabSource::Preview {
        return false;
    }
    let tab = source.tabs.remove(from.index);
    if source.tabs.is_empty() {
        source.tabs.push(Tab::drives());
        source.active = 0;
    } else if source.active >= source.tabs.len() {
        source.active = source.tabs.len() - 1;
    } else if from.index < source.active {
        source.active -= 1;
    }
    let target = &mut panes[to_pane];
    let slot = insert.min(target.tabs.len());
    target.tabs.insert(slot, tab);
    target.active = slot;
    true
}

/// Keep the previously active tab active after a same-pane reorder.
pub(crate) fn reorder_active(active: usize, from: usize, to: usize) -> usize {
    if active == from {
        return to;
    }
    if from < active && to >= active {
        return active - 1;
    }
    if to < active && from > active {
        return active + 1;
    }
    active
}

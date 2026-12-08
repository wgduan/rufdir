//! Home/End navigation: jump to the first or last visible row of the active file list.

use crate::prelude::*;

const VK_HOME: i32 = 0x24;
const VK_END: i32 = 0x23;

/// Previous-frame physical state of the Home/End keys, used for rising-edge detection.
#[derive(Default)]
pub(crate) struct EdgeNavState {
    prev_home_down: bool,
    prev_end_down: bool,
}

impl EdgeNavState {
    /// Poll the physical keys and return whether Home / End was just pressed this frame.
    pub(crate) fn poll<F: Fn(i32) -> bool>(&mut self, down: &F) -> (bool, bool) {
        let home = down(VK_HOME);
        let end = down(VK_END);
        let pressed = (home && !self.prev_home_down, end && !self.prev_end_down);
        self.prev_home_down = home;
        self.prev_end_down = end;
        pressed
    }
}

/// Selection after Home/End. `to_start` targets the first visible row, otherwise the last.
/// Shift extends (or shrinks) the range from the existing anchor, like Shift+Arrow.
pub(crate) fn edge_selection(
    visible: &[usize],
    selected: &BTreeSet<usize>,
    anchor: Option<usize>,
    to_start: bool,
    shift: bool,
) -> (BTreeSet<usize>, Option<usize>, usize) {
    if visible.is_empty() {
        return (selected.clone(), anchor, 0);
    }
    let target_pos = if to_start { 0 } else { visible.len() - 1 };
    let target = visible[target_pos];
    if !shift {
        let mut next = BTreeSet::new();
        next.insert(target);
        return (next, Some(target), target);
    }
    let position = |index: usize| visible.iter().position(|&item| item == index);
    let anchor_pos = anchor.and_then(position);
    let focus_pos = selected.iter().filter_map(|&index| position(index)).max();
    let (base_pos, next_anchor) = match (anchor_pos, focus_pos) {
        (Some(a), _) => (a, anchor),
        (None, Some(f)) => (f, Some(visible[f])),
        (None, None) => (0, Some(visible[0])),
    };
    let (start, end) = if base_pos <= target_pos {
        (base_pos, target_pos)
    } else {
        (target_pos, base_pos)
    };
    let next: BTreeSet<usize> = visible[start..=end].iter().copied().collect();
    (next, next_anchor, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_end_press_is_a_rising_edge() {
        use std::cell::Cell;
        let mut state = EdgeNavState::default();
        let home = Cell::new(false);
        let end = Cell::new(false);
        let down = |vk: i32| match vk {
            VK_HOME => home.get(),
            VK_END => end.get(),
            _ => false,
        };
        assert_eq!(state.poll(&down), (false, false));
        home.set(true);
        assert_eq!(state.poll(&down), (true, false));
        assert_eq!(state.poll(&down), (false, false));
        home.set(false);
        end.set(true);
        assert_eq!(state.poll(&down), (false, true));
        assert_eq!(state.poll(&down), (false, false));
    }
}

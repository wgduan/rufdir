//! Rising-edge polling for the quick-filter input keys, split out of the shortcut handler.

use crate::*;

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
}

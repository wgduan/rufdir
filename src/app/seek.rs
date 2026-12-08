//! Keyboard seeking for video and audio previews.
//!
//! Left/Right jump five seconds on a fresh press. Holding a key waits briefly and then keeps
//! seeking in smaller steps, which feels like a steady rewind/fast-forward instead of jumping
//! through the whole file in a fraction of a second.

use crate::prelude::*;
use crate::*;

const VK_LEFT: i32 = 0x25;
const VK_RIGHT: i32 = 0x27;

pub(crate) const SEEK_STEP_SECS: f64 = 5.0;
pub(crate) const SEEK_REPEAT_STEP_SECS: f64 = 1.0;
pub(crate) const SEEK_REPEAT_DELAY: Duration = Duration::from_millis(300);
pub(crate) const SEEK_REPEAT_INTERVAL: Duration = Duration::from_millis(100);

/// State of a held Left/Right key. `delta` is -1 for rewind and 1 for forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SeekRepeat {
    pub(crate) delta: i32,
    pub(crate) next_at: Instant,
}

/// Decide whether this frame should seek and what repeat state follows it.
pub(crate) fn seek_repeat_step(
    state: Option<SeekRepeat>,
    left_down: bool,
    right_down: bool,
    left_pressed: bool,
    right_pressed: bool,
    now: Instant,
) -> (Option<f64>, Option<SeekRepeat>) {
    if left_pressed {
        return (
            Some(-SEEK_STEP_SECS),
            Some(SeekRepeat {
                delta: -1,
                next_at: now + SEEK_REPEAT_DELAY,
            }),
        );
    }
    if right_pressed {
        return (
            Some(SEEK_STEP_SECS),
            Some(SeekRepeat {
                delta: 1,
                next_at: now + SEEK_REPEAT_DELAY,
            }),
        );
    }
    let Some(state) = state else {
        return (None, None);
    };
    let held = if state.delta < 0 {
        left_down
    } else {
        right_down
    };
    if !held {
        return (None, None);
    }
    if now < state.next_at {
        return (None, Some(state));
    }
    let seconds = f64::from(state.delta) * SEEK_REPEAT_STEP_SECS;
    (
        Some(seconds),
        Some(SeekRepeat {
            delta: state.delta,
            next_at: now + SEEK_REPEAT_INTERVAL,
        }),
    )
}

/// Left/Right presses owned by media seeking. They are removed before egui's focus pass so a
/// previously focused seek slider cannot also handle them.
pub(crate) fn is_media_seek_key(event: &egui::Event) -> bool {
    match event {
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } if !modifiers.ctrl && !modifiers.alt && !modifiers.shift => {
            matches!(key, egui::Key::ArrowLeft | egui::Key::ArrowRight)
        }
        _ => false,
    }
}

impl FileExplorerApp {
    /// Drop a pending repeat when focus moves to a text field or dialog, so releasing a key there
    /// cannot resume seeking on the next frame.
    pub(crate) fn clear_media_seek_state(&mut self) {
        self.prev_left_down = false;
        self.prev_right_down = false;
        self.seek_repeat = None;
    }

    /// Poll Left/Right from the same physical keyboard state as the other shortcuts.
    /// Returns `true` when a seek was applied, so the caller can end this frame early.
    pub(crate) fn handle_media_seek_keys(
        &mut self,
        down: &impl Fn(i32) -> bool,
        blocked: bool,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) -> bool {
        let left_down = down(VK_LEFT);
        let right_down = down(VK_RIGHT);
        let left_pressed = left_down && !self.prev_left_down;
        let right_pressed = right_down && !self.prev_right_down;
        self.prev_left_down = left_down;
        self.prev_right_down = right_down;

        if blocked || ctrl || alt || shift || self.preview_arrow_held || self.video_player.is_none()
        {
            self.seek_repeat = None;
            return false;
        }

        let (delta, repeat) = seek_repeat_step(
            self.seek_repeat,
            left_down,
            right_down,
            left_pressed,
            right_pressed,
            Instant::now(),
        );
        self.seek_repeat = repeat;
        let Some(delta) = delta else {
            return false;
        };
        let (position, duration) = self.video_player.as_ref().map_or((0.0, 0.0), |player| {
            (player.position_secs(), player.duration_secs())
        });
        let target = (position + delta).min(duration.max(0.0)).max(0.0);
        crate::debug_log!(
            "media seek: {:.2}s + {:.2}s -> {:.2}s (duration {:.2}s)",
            position,
            delta,
            target,
            duration
        );
        if let Some(player) = self.video_player.as_mut() {
            if !player.seek_secs(target) {
                crate::error_log!("media seek to {:.2}s failed", target);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{
        is_media_seek_key, seek_repeat_step, SeekRepeat, SEEK_REPEAT_DELAY, SEEK_REPEAT_INTERVAL,
        SEEK_REPEAT_STEP_SECS, SEEK_STEP_SECS,
    };
    use crate::prelude::Instant;

    fn event(key: egui::Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn fresh_press_seeks_five_seconds_then_repeats_smaller() {
        let now = Instant::now();
        let (first, state) = seek_repeat_step(None, true, false, true, false, now);
        assert_eq!(first, Some(-SEEK_STEP_SECS));
        let state = state.expect("repeat state");
        assert_eq!(state.delta, -1);
        assert_eq!(state.next_at, now + SEEK_REPEAT_DELAY);

        let (waiting, kept) = seek_repeat_step(Some(state), true, false, false, false, now);
        assert_eq!(waiting, None);
        assert_eq!(kept, Some(state));

        let (repeated, next) = seek_repeat_step(
            Some(state),
            true,
            false,
            false,
            false,
            now + SEEK_REPEAT_DELAY,
        );
        assert_eq!(repeated, Some(-SEEK_REPEAT_STEP_SECS));
        assert_eq!(
            next,
            Some(SeekRepeat {
                delta: -1,
                next_at: now + SEEK_REPEAT_DELAY + SEEK_REPEAT_INTERVAL,
            })
        );
    }

    #[test]
    fn reversing_direction_seeks_immediately() {
        let now = Instant::now();
        let state = Some(SeekRepeat {
            delta: -1,
            next_at: now + SEEK_REPEAT_DELAY,
        });
        let (delta, next) = seek_repeat_step(state, true, true, false, true, now);
        assert_eq!(delta, Some(SEEK_STEP_SECS));
        assert_eq!(next.map(|item| item.delta), Some(1));
    }

    #[test]
    fn releasing_key_clears_repeat() {
        let now = Instant::now();
        let state = Some(SeekRepeat {
            delta: 1,
            next_at: now + SEEK_REPEAT_DELAY,
        });
        let (delta, next) = seek_repeat_step(state, false, false, false, false, now);
        assert_eq!(delta, None);
        assert_eq!(next, None);
    }

    #[test]
    fn only_unmodified_media_keys_are_consumed() {
        assert!(is_media_seek_key(&event(
            egui::Key::ArrowLeft,
            true,
            egui::Modifiers::NONE
        )));
        assert!(is_media_seek_key(&event(
            egui::Key::ArrowRight,
            true,
            egui::Modifiers::NONE
        )));
        assert!(!is_media_seek_key(&event(
            egui::Key::ArrowLeft,
            false,
            egui::Modifiers::NONE
        )));
        assert!(!is_media_seek_key(&event(
            egui::Key::ArrowRight,
            true,
            egui::Modifiers::CTRL
        )));
        assert!(!is_media_seek_key(&event(
            egui::Key::ArrowRight,
            true,
            egui::Modifiers::SHIFT
        )));
    }
}

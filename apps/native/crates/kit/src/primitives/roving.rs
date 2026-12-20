//! A radio group's keys, as Radix's `RadioGroup` takes them over its `RovingFocusGroup` (`loop`): one stop in the tab
//! order; the arrows along its orientation move focus to the next option that can be chosen, round from the last to
//! the first, and choose it; Home and Page Up move to the first, End and Page Down to the last, without choosing; Enter
//! does nothing, as WAI-ARIA has it. Segmented and Choices share it.

use gpui_kit::{App, FocusHandle, KeyDownEvent, Window};

use crate::primitives::handlers::On;

/// Which arrows move: Left and Right, or Up and Down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Orientation {
    Horizontal,
    Vertical,
}

/// What every option needs of the group.
#[derive(Clone)]
pub(crate) struct Roving {
    /// Each option's focus, in order.
    pub focuses: Vec<FocusHandle>,
    /// The options that can be chosen, by index.
    pub enabled: Vec<usize>,
    pub choose: On<usize>,
    pub orientation: Orientation,
}

/// Where a key moves from `at` among `count` options that can be chosen, and whether it chooses as it goes.
pub(crate) fn step(
    key: &str,
    orientation: Orientation,
    at: usize,
    count: usize,
) -> Option<(usize, bool)> {
    let (next, back) = match orientation {
        Orientation::Horizontal => ("right", "left"),
        Orientation::Vertical => ("down", "up"),
    };
    match key {
        key if key == next => Some(((at + 1) % count, true)),
        key if key == back => Some(((at + count - 1) % count, true)),
        "home" | "pageup" => Some((0, false)),
        "end" | "pagedown" => Some((count - 1, false)),
        _ => None,
    }
}

impl Roving {
    /// The option `index`'s keys.
    pub fn key(&self, index: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        let key = &event.keystroke;
        if key.modifiers.modified() {
            return;
        }
        if key.key == "enter" {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        let Some(at) = self.enabled.iter().position(|enabled| *enabled == index) else {
            return;
        };
        let Some((next, chooses)) = step(&key.key, self.orientation, at, self.enabled.len()) else {
            return;
        };
        let next = self.enabled[next];
        self.focuses[next].focus(window, cx);
        if chooses {
            (self.choose)(next, window, cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::{Orientation, step};

    #[test]
    fn the_arrows_along_it_move_round_and_choose_and_the_ends_only_move() {
        assert_eq!(step("down", Orientation::Vertical, 2, 3), Some((0, true)));
        assert_eq!(step("up", Orientation::Vertical, 0, 3), Some((2, true)));
        assert_eq!(step("right", Orientation::Vertical, 0, 3), None);
        assert_eq!(
            step("right", Orientation::Horizontal, 1, 3),
            Some((2, true))
        );
        assert_eq!(step("down", Orientation::Horizontal, 1, 3), None);
        assert_eq!(step("end", Orientation::Horizontal, 0, 3), Some((2, false)));
        assert_eq!(
            step("pageup", Orientation::Vertical, 2, 3),
            Some((0, false))
        );
    }
}

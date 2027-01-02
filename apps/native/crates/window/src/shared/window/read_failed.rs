//! What a screen shows where it couldn't read what it draws (the renderer's `shared/window/ReadFailed.tsx`): the problem
//! on its own, and Try again, which reads again whatever failed. A read that failed can work a moment later, as the
//! runtime comes back.

use althar_client::Reads;
use althar_contract::Lane;
use althar_kit::primitives::{Button, ButtonSize, Problem};
use althar_words::words;
use gpui_kit::SharedString;

/// Said by a screen whose first read failed, `error` being why.
pub fn read_failed(id: &'static str, error: impl Into<SharedString>, reads: &Reads) -> Problem {
    let again = reads.clone();
    Problem::new(id, error.into()).banner(true).action(
        Button::new((id, 0usize), words().app.shared.read_failed.again)
            .size(ButtonSize::Small)
            // Busy at once, from the press, while what failed is read again.
            .busy(reads.reading_failed())
            .on_click(move |_, window, _| {
                again.refetch_failed(Lane::Immediate);
                window.refresh();
            }),
    )
}

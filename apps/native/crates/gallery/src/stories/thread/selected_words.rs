//! `thread/SelectedWords`: `<SelectedWords within onQuote? onAsk? />`. It draws nothing until words are selected in
//! its conversation, which a story's frame doesn't do (the browser's selection, which has no native counterpart
//! ready: `kit-thread`'s module doc says what the host gives it), so in a story it is nothing.

use althar_kit::css::El;
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/SelectedWords/SelectedWords.tsx",
        "SelectedWords",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
}

pub fn part(_: &Props, _: &mut Window, _: &mut App) -> El {
    El::new().style("display", "none")
}

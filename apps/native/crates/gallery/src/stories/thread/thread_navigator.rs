//! `thread/ThreadNavigator`: `<ThreadNavigator scroll />`. Its stops come from the thread whose scroller it is given
//! (`scroll`, a ref a story can't pass as data), so a story's own is the thread it sits in, which this builder
//! doesn't have: it draws nothing, as the web's does until the thread overflows its view.

use althar_kit::css::El;
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/ThreadNavigator/ThreadNavigator.tsx",
        "ThreadNavigator",
        |props, window, cx| part(props, window, cx).into_any_element(),
    );
}

pub fn part(_: &Props, _: &mut Window, _: &mut App) -> El {
    El::new().style("display", "none")
}

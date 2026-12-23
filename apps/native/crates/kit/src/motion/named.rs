//! Where a page names what it is of: its heading says so as it is drawn ([`names`]), so what goes to the page can carry
//! those words to it ([`named_at`]), as the finder's chosen row does. The web looks for a heading with the words in the
//! page (`document.querySelectorAll('h1, …')`); a GPUI window has no such page to look through.

use std::{collections::HashMap, time::Instant};

use gpui_kit::{App, Bounds, Global, IntoElement, Pixels, Styled as _, Window, WindowId, canvas};

/// The most headings a window remembers: a screen draws a few.
const MOST: usize = 24;

/// Each heading a window drew: its words, where it was, and when.
#[derive(Default)]
struct Names(HashMap<WindowId, Vec<(String, Bounds<Pixels>, Instant)>>);

impl Global for Names {}

/// The words as they are compared: whatever the case, and however spaced.
fn squash(words: &str) -> String {
    let words: Vec<&str> = words.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// Put in a heading, says it names `words` where it is drawn. It takes no room.
pub fn names(words: impl AsRef<str>) -> impl IntoElement {
    let words = squash(words.as_ref());
    canvas(
        move |bounds, window, cx| {
            let now = super::now(cx);
            let windows = &mut cx.default_global::<Names>().0;
            let drawn = windows
                .entry(window.window_handle().window_id())
                .or_default();
            drawn.retain(|(one, ..)| *one != words);
            drawn.push((words, bounds, now));
            if drawn.len() > MOST {
                drawn.remove(0);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Where the window's page names `words`, where it has drawn it since `since`.
pub fn named_at(words: &str, since: Instant, window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
    let words = squash(words);
    let drawn = cx.try_global::<Names>()?;
    let drawn = drawn.0.get(&window.window_handle().window_id())?;
    (drawn.iter())
        .find(|(one, _, at)| *one == words && *at >= since)
        .map(|(_, bounds, _)| *bounds)
}

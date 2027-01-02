//! Where a page names what it is of: its heading says so as it is drawn ([`names`]), so what goes to the page can carry
//! those words to it ([`named_at`]), as the finder's chosen row does. The web looks for a heading with the words in the
//! page (`document.querySelectorAll('h1, …')`); a GPUI window has no such page to look through.

use std::{collections::HashMap, time::Instant};

use gpui_kit::{
    App, Bounds, Global, IntoElement, Notes, Pixels, Styled as _, Window, WindowId, canvas_again,
};

/// The most headings a window remembers: a screen draws a few.
const MOST: usize = 24;

/// Each heading a window drew: its words, where it was, and when.
#[derive(Default)]
struct Names {
    drawn: HashMap<WindowId, Vec<(String, Bounds<Pixels>, Instant)>>,
    /// Emptied where one is looked for in vain: one copied from the last frame says again where it is.
    notes: Notes,
}

impl Global for Names {}

impl Names {
    fn say(window: WindowId, words: String, bounds: Bounds<Pixels>, cx: &mut App) {
        let now = super::now(cx);
        let drawn = cx.default_global::<Self>().drawn.entry(window).or_default();
        drawn.retain(|(one, ..)| *one != words);
        drawn.push((words, bounds, now));
        if drawn.len() > MOST {
            drawn.remove(0);
        }
    }
}

/// The words as they are compared: whatever the case, and however spaced.
fn squash(words: &str) -> String {
    let words: Vec<&str> = words.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// Put in a heading, says it names `words` where it is drawn. It takes no room.
pub fn names(words: impl AsRef<str>) -> impl IntoElement {
    let words = squash(words.as_ref());
    canvas_again(
        move |bounds, window, cx| {
            window.stands_here();
            let of = window.window_handle().window_id();
            Names::say(of, words.clone(), bounds, cx);
            let notes = cx.default_global::<Names>().notes.clone();
            let words = words.clone();
            window.note(&notes, move |cx| {
                Names::say(of, words.clone(), bounds, cx);
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Where the window's page names `words`, where it has drawn it since `since`; one copied since is found by the next frame.
pub fn named_at(words: &str, since: Instant, window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
    let words = squash(words);
    let names = cx.try_global::<Names>()?;
    let found = (names.drawn.get(&window.window_handle().window_id()))
        .and_then(|drawn| (drawn.iter()).find(|(one, _, at)| *one == words && *at >= since))
        .map(|(_, bounds, _)| *bounds);
    if found.is_none() {
        names.notes.empty();
    }
    found
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{Context, InteractiveElement as _, ParentElement as _, Render, div, px};

    use super::*;
    use crate::{css::kept, harness::app};

    struct Page(usize);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Page>) -> impl IntoElement {
            div()
                .size_full()
                .child(format!("{}", self.0))
                .child(kept("heading", (), |_, _| {
                    div()
                        .id("named")
                        .h(px(20.))
                        .child("Checkout")
                        .child(names("Checkout"))
                }))
        }
    }

    #[test]
    fn a_heading_copied_from_the_last_frame_is_found_where_it_stands() {
        let mut cx = app();
        let (page, cx) = cx.add_window_view(|_, _| Page(0));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(1));
        let since = cx.update(|_, cx| crate::motion::now(cx));
        let look = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| named_at("checkout", since, window, cx))
        };
        assert_eq!(look(cx), None, "drawn before");
        // The page is drawn again, its heading as it was: looked for in vain once, it says where it is.
        page.update(cx, |page, cx| {
            page.0 += 1;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(look(cx).is_some_and(|at| at.size.height == px(20.)));
    }
}

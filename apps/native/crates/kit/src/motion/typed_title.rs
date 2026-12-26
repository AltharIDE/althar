//! A task an agent renames (`lib/motion/typedTitle.ts`): its title backspaces, then types the new one, as someone at
//! the keyboard would, on every surface that shows it live (its header, its cards). The surfaces take a plain string,
//! so this hands them the string as far as it has got, with a caret while it goes.
//!
//! Only an agent's rename plays: the caller says which title an agent gave the task last (`by_agent`, from the
//! rename's own record), and a title that is not that one, as the person's own in this window or another, shows at
//! once. So does anything under reduced motion, a title first drawn (read from blank), or a card that only arrives in
//! a lane.
//!
//! The web steps it with timers; here what shows is worked out from the time since the rename began, the same steps at
//! the same times, drawn on the frames the window draws while it plays. It counts in UTF-16 units, as the web does, so
//! a character of two units takes two steps; what shows is cut at a whole character.

use std::time::{Duration, Instant};

use gpui_kit::{App, ElementId, SharedString, Window};

const LEAD: u64 = 120;
const ERASE: u64 = 16;
const BEAT: u64 = 160;
const TYPE: u64 = 34;
const CARET: char = '▏';

/// What shows `elapsed` after a rename from `from` to `to` began: the text so far, and whether it is still going (a
/// caret shows while it is).
pub fn typed(from: &str, to: &str, elapsed: Duration) -> (String, bool) {
    let ms = elapsed.as_millis() as u64;
    let erased = units(from);
    let typed = units(to);
    if ms < LEAD {
        return (from.to_owned(), true);
    }
    let erasing = (ms - LEAD) / ERASE + 1;
    if erasing <= erased.len() as u64 {
        let left = erased.len() - erasing as usize;
        return (text_of(&erased[..left]), true);
    }
    let start = LEAD + ERASE * erased.len() as u64 + BEAT;
    if ms < start {
        return (String::new(), true);
    }
    let count = ((ms - start) / TYPE + 1) as usize;
    if count >= typed.len() {
        return (to.to_owned(), false);
    }
    (text_of(&typed[..count]), true)
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// Units as text, cut before a character they'd split.
fn text_of(units: &[u16]) -> String {
    let cut = match units.last() {
        Some(last) if (0xd800..=0xdbff).contains(last) => &units[..units.len() - 1],
        _ => units,
    };
    String::from_utf16_lossy(cut)
}

/// What a title keeps between frames: the title it was last given, and the rename playing, from what it began at and
/// when.
struct Typing {
    title: SharedString,
    from: String,
    since: Option<Instant>,
}

/// `title` as it is to be drawn (`useTypedTitle`): it changes by itself while an agent's rename plays (`by_agent` is
/// that title), and is `title` itself at rest. Call it as the surface renders; it asks for the frames it needs while a
/// rename plays.
pub fn typed_title(
    id: impl Into<ElementId>,
    title: &SharedString,
    by_agent: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> SharedString {
    let now = cx.background_executor().now();
    let reduced = cx.reduce_motion();
    let state = window.use_keyed_state(id.into(), cx, |_, _| Typing {
        title: title.clone(),
        from: title.to_string(),
        since: None,
    });
    let shown = state.update(cx, |it, _| {
        // What is drawn now, without the caret: where a rename starts from, even if another comes before it ends.
        let drawn = match it.since {
            Some(since) => typed(&it.from, &it.title, now.saturating_duration_since(since)).0,
            None => it.title.to_string(),
        };
        if it.title != *title {
            it.title = title.clone();
            // Already showing it, nothing to type from, not the agent's rename, or less motion: shown at once.
            if drawn == title.as_ref()
                || drawn.is_empty()
                || by_agent != Some(title.as_ref())
                || reduced
            {
                it.since = None;
            } else {
                it.from = drawn;
                it.since = Some(now);
            }
        }
        match it.since {
            Some(since) => {
                let (text, going) =
                    typed(&it.from, &it.title, now.saturating_duration_since(since));
                if !going {
                    it.since = None;
                }
                going.then(|| format!("{text}{CARET}"))
            }
            None => None,
        }
    });
    match shown {
        Some(text) => {
            window.request_animation_frame();
            text.into()
        }
        None => title.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{
        Context, IntoElement, Render, TestAppContext, TestDispatcher, VisualTestContext, div,
    };

    use super::*;

    #[test]
    fn backspaces_then_types_as_the_web_steps_it() {
        let at = |ms: u64| {
            let (text, going) = typed("Fix login", "Repair sessions", Duration::from_millis(ms));
            if going {
                format!("{text}{CARET}")
            } else {
                text
            }
        };
        assert_eq!(at(0), "Fix login▏");
        assert_eq!(at(120 + 16 * 4), "Fix ▏");
        assert_eq!(at(120 + 16 * 4 + 16 * 5 + 160), "R▏");
        assert_eq!(at(120 + 16 * 4 + 16 * 5 + 160 + 34 * 13), "Repair session▏");
        assert_eq!(at(120 + 16 * 4 + 16 * 5 + 160 + 34 * 14), "Repair sessions");
    }

    struct Title {
        title: SharedString,
        by: Option<&'static str>,
        shown: Rc<RefCell<String>>,
    }

    impl Render for Title {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            *self.shown.borrow_mut() =
                typed_title("title", &self.title, self.by, window, cx).to_string();
            div()
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn after(ms: u64, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(Duration::from_millis(ms));
        frame(cx);
    }

    fn mount(
        title: &str,
        by: Option<&'static str>,
    ) -> (
        gpui_kit::Entity<Title>,
        &'static mut VisualTestContext,
        Rc<RefCell<String>>,
    ) {
        let app = Box::leak(Box::new(TestAppContext::build(
            TestDispatcher::new(0),
            None,
        )));
        let shown = Rc::new(RefCell::new(String::new()));
        let title: SharedString = title.to_owned().into();
        let (view, cx) = app.add_window_view(|_, _| Title {
            title,
            by,
            shown: shown.clone(),
        });
        frame(cx);
        (view, cx, shown)
    }

    fn rename(
        view: &gpui_kit::Entity<Title>,
        title: &'static str,
        by: Option<&'static str>,
        cx: &mut VisualTestContext,
    ) {
        cx.update(|_, cx| {
            view.update(cx, |it, _| {
                it.title = title.into();
                it.by = by;
            })
        });
        frame(cx);
    }

    #[test]
    fn is_the_title_where_nothing_is_renamed() {
        let (_, _, shown) = mount("Fix login", None);
        assert_eq!(*shown.borrow(), "Fix login");
    }

    #[test]
    fn types_in_an_agents_rename() {
        let (view, cx, shown) = mount("Fix login", None);
        rename(&view, "Repair sessions", Some("Repair sessions"), cx);
        after(120 + 16 * 4, cx);
        assert_eq!(*shown.borrow(), "Fix ▏");
        after(16 * 5 + 160, cx);
        assert_eq!(*shown.borrow(), "R▏");
        after(34 * 13, cx);
        assert_eq!(*shown.borrow(), "Repair session▏");
        after(34, cx);
        assert_eq!(*shown.borrow(), "Repair sessions");
    }

    #[test]
    fn shows_the_persons_own_rename_at_once() {
        let (view, cx, shown) = mount("Fix login", None);
        rename(&view, "Mine", Some("Repair sessions"), cx);
        assert_eq!(*shown.borrow(), "Mine");
        rename(&view, "Mine too", None, cx);
        assert_eq!(*shown.borrow(), "Mine too");
    }

    #[test]
    fn shows_a_rename_at_once_with_less_motion() {
        let (view, cx, shown) = mount("Fix login", None);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        rename(&view, "Repair sessions", Some("Repair sessions"), cx);
        assert_eq!(*shown.borrow(), "Repair sessions");
    }

    #[test]
    fn starts_the_next_rename_from_what_is_drawn() {
        let (view, cx, shown) = mount("Fix login", None);
        rename(&view, "Repair sessions", Some("Repair sessions"), cx);
        after(120 + 16 * 4, cx);
        rename(&view, "Third", Some("Third"), cx);
        after(120 + 16 * 5 + 160 + 34 * 4, cx);
        assert_eq!(*shown.borrow(), "Third");
    }

    #[test]
    fn shows_a_title_at_once_as_it_first_arrives_from_blank() {
        let (view, cx, shown) = mount("", Some("Fix login"));
        rename(&view, "Fix login", Some("Fix login"), cx);
        assert_eq!(*shown.borrow(), "Fix login");
    }
}

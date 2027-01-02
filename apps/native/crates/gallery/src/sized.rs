//! Every story as a part that is sized a step at a time, as a window's edge or what divides it sizes what is beside it: drawn
//! of what it was built of for the width before, it is what it is built anew at each.

use std::{rc::Rc, sync::Arc};

use althar_kit::{ActiveTheme as _, Appearance, css, text::Typed as _, theme::Theme};
use gpui_kit::{
    Context, IntoElement, ParentElement as _, Pixels, PlatformTextSystem, Render, Styled as _,
    TestAppContext, TestDispatcher, VisualTestContext, Window, div, px, size,
};

use crate::{
    data::Data,
    frame::frame_width,
    stories,
    tree::{Drawing, Frame, Node, Scope},
};

/// How wide the part is, from one step to the next: a little, and far enough for what it holds to be laid out otherwise;
/// down, and up again.
const WIDTHS: [(f32, f32); 7] = [
    (-3., -6.),
    (-31., -58.),
    (-120., -180.),
    (-260., -340.),
    (-420., -433.),
    (-300., -210.),
    (-90., -2.),
];

struct Sized {
    drawing: Rc<Drawing>,
    width: Pixels,
}

impl Render for Sized {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let drawing = self.drawing.clone();
        let story = css::kept("story", (), move |_, cx| {
            let held = Node::story(&Scope::root(drawing.clone()));
            let held = held.into_iter().map(IntoElement::into_any_element);
            (div().relative().root_type(cx.theme()).children(held)).into_any_element()
        });
        div().child(div().w(self.width).child(story))
    }
}

/// Draws the part as wide as it is to be, with nothing else of it changed.
fn step(part: &gpui_kit::Entity<Sized>, width: Pixels, cx: &mut VisualTestContext) {
    part.update(cx, |part, cx| {
        part.width = width;
        cx.notify();
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// What is stale of the story at any width, and how often it was drawn again.
fn sizes(
    data: &Data,
    story: &crate::data::Story,
    letters: Arc<dyn PlatformTextSystem>,
) -> (Vec<String>, usize) {
    let mut tree = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, letters);
    tree.update(|cx| {
        althar_kit::init(cx);
        stories::prepare(cx);
        cx.set_reduce_motion(true);
        Theme::set(Appearance::Light, cx);
    });
    crate::capture::new_page();
    let viewport = size(px(900.), px(900.));
    let width = frame_width(story.layout, viewport.width);
    let frame = Frame { width, viewport };
    let Ok(drawing) = stories::drawing(data, story, frame, Appearance::Light) else {
        return Default::default();
    };
    let drawing = Rc::new(drawing);
    let (part, cx) = tree.add_window_view(|_, _| Sized { drawing, width });
    cx.simulate_resize(viewport);
    for _ in 0..12 {
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
        });
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
    }
    let mut stale = Vec::new();
    for (first, then) in WIDTHS {
        step(&part, width + px(first), cx);
        step(&part, width + px(then), cx);
        if let Some(what) = cx.update(|window, cx| window.stale_in_frame(cx)) {
            stale.push(format!("{} at {then}: {what}", story.id));
        }
    }
    let again = cx.update(|window, _| window.drawn_again());
    tree.quit();
    (stale, again)
}

/// The board's stories and the thread's turns; all of them with `SIZED_STORIES='*'`, which takes ten minutes, or any.
const STORIES: [&str; 3] = ["board-*", "thread-turn--*", "thread-thread--*"];

#[test]
fn a_story_sized_is_what_it_is_built_anew_at_each_width() {
    let only = match std::env::var("SIZED_STORIES") {
        Ok(only) => vec![only],
        Err(_) => STORIES.map(String::from).to_vec(),
    };
    let data = Data::new();
    let letters = gpui_kit::platform::current_platform(true).text_system();
    let (mut stale, mut again, mut all) = (Vec::new(), 0, 0);
    for story in stories::select(&data, &only).unwrap() {
        if !stories::lacks(&data, &story).is_empty() {
            continue;
        }
        let (of, went) = sizes(&data, &story, letters.clone());
        stale.extend(of);
        all += 1;
        again += usize::from(went > 0);
        if went == 0 {
            println!("{} isn't drawn again", story.id);
        }
    }
    println!("{again} of {all} stories were drawn again");
    assert!(stale.is_empty(), "{}", stale.join("\n"));
    assert!(again * 2 > all, "{again} of {all} stories were drawn again");
}

/// Whose story is drawn for each frame by what stands in for the app around it, which looks at its clock so: the part itself asks for
/// none.
const BY_ITS_STORY: [&str; 3] = [
    "composer-composer--narrow-foot",
    "composer-composer--dictation-first-time",
    "screens-launch--waiting",
];

/// Once it has come in, what stands still asks for no frame: one that says something changed each time it is drawn is drawn
/// without end, which no picture of it shows. With less motion, as here, nothing moves for ever.
#[test]
fn a_story_at_rest_is_drawn_no_more() {
    let only = match std::env::var("SIZED_STORIES") {
        Ok(only) => vec![only],
        Err(_) => STORIES.map(String::from).to_vec(),
    };
    let data = Data::new();
    let letters = gpui_kit::platform::current_platform(true).text_system();
    let (mut restless, mut all) = (Vec::new(), 0);
    for story in stories::select(&data, &only).unwrap() {
        if !stories::lacks(&data, &story).is_empty() {
            continue;
        }
        let Some(drawn) = drawn_at_rest(&data, &story, letters.clone()) else {
            continue;
        };
        all += 1;
        // A clock that says another second, or a caret that blinks, is drawn now and then.
        if drawn > FRAMES / 4 && !BY_ITS_STORY.contains(&story.id.as_str()) {
            restless.push(format!("{}: {drawn} of {FRAMES} frames", story.id));
        }
    }
    println!("{all} stories at rest");
    assert!(all > 0 && restless.is_empty(), "{}", restless.join("\n"));
}

/// How many frames of a display of 60 Hz it is watched for.
const FRAMES: usize = 40;

/// How many of them it has its views drawn in, three seconds after it came.
fn drawn_at_rest(
    data: &Data,
    story: &crate::data::Story,
    letters: Arc<dyn PlatformTextSystem>,
) -> Option<usize> {
    let mut tree = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, letters);
    tree.update(|cx| {
        althar_kit::init(cx);
        stories::prepare(cx);
        cx.set_reduce_motion(true);
        Theme::set(Appearance::Light, cx);
    });
    crate::capture::new_page();
    let viewport = size(px(900.), px(900.));
    let width = frame_width(story.layout, viewport.width);
    let frame = Frame { width, viewport };
    let drawing = stories::drawing(data, story, frame, Appearance::Light).ok()?;
    let drawing = Rc::new(drawing);
    let (_, cx) = tree.add_window_view(|_, _| Sized { drawing, width });
    cx.simulate_resize(viewport);
    // As the system asks for a frame: what waited for it runs, and the window is drawn where anything in it changed.
    let passes = |frames: usize, ms: u64, cx: &mut VisualTestContext| {
        for _ in 0..frames {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(ms));
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
            });
            cx.run_until_parked();
        }
    };
    passes(60, 50, cx);
    let before = cx.update(|window, _| window.drawing_frame());
    passes(FRAMES, 16, cx);
    let after = cx.update(|window, _| window.drawing_frame());
    tree.quit();
    Some(after - before)
}

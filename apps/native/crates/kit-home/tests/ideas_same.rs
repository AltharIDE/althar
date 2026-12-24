//! One idea becoming the next as the scene moves its words shows what drawing them anew for each frame does, and draws its
//! view a few times for it and not for every frame. Alone in its file: how loops are drawn is the whole process's.
//!
//! On Linux alone, whose headless platform has the letters it needs.

#![cfg(target_os = "linux")]

use std::{cell::Cell, rc::Rc, time::Duration};

use althar_kit::foundations::loops;
use althar_kit_home::{Ideas, IdeasProps};
use gpui_kit::{
    Bounds, Context, IntoElement, ParentElement as _, Render, ScaledPixels, Styled as _,
    TestAppContext, TestDispatcher, Window, div, px,
};

const EVERY: u32 = 5000;
const FRAME: Duration = Duration::from_millis(40);

struct Page {
    drawn: Rc<Cell<usize>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.drawn.set(self.drawn.get() + 1);
        let pool = ["tidy my desktop", "make room on my desktop"];
        let props = IdeasProps {
            ideas: pool.map(Into::into).to_vec().into(),
            resting: true,
            every: EVERY,
            start: Some(0),
        };
        div()
            .w(px(640.))
            .child(Ideas::new("ideas", props).on_take(|_, _, _| {}))
    }
}

#[test]
fn the_scene_moves_the_words_as_drawing_them_anew_does() {
    // The app's own letters: a test's have no glyph to find.
    let letters = gpui_kit::platform::current_platform(true).text_system();
    let mut app = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, letters);
    app.update(althar_kit::init);
    let mut frames = [Vec::new(), Vec::new()];
    for (anew, frames) in [true, false].into_iter().zip(&mut frames) {
        loops::sample(anew);
        let drawn = Rc::new(Cell::new(0));
        let page = drawn.clone();
        let (view, cx) = app.add_window_view(|_, _| Page { drawn: page });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.executor()
            .advance_clock(Duration::from_millis(EVERY as u64));
        cx.run_until_parked();
        // The frame after the one the idea turned in, which found where its words stand.
        cx.executor().advance_clock(FRAME);
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let before = drawn.get();
        for _ in 0..45 {
            if anew {
                view.update(cx, |_, cx| cx.notify());
                cx.run_until_parked();
            }
            frames.push(cx.update(|window, cx| {
                window.advance_scene(cx);
                window.painted_glyph_bounds()
            }));
            cx.executor().advance_clock(FRAME);
            cx.run_until_parked();
        }
        if !anew {
            assert_eq!(
                drawn.get() - before,
                1,
                "drawn once more, as its words stand"
            );
        }
    }
    loops::sample(false);
    let [anew, moved] = frames;
    assert!(anew.iter().any(|frame| *frame != anew[0]), "the words move");
    // "make room on" comes in, the last of the three this long into it: until each does it shows nowhere, and the scene
    // doesn't move what doesn't show.
    let (letters, begun) = (10, Duration::from_millis(280 + 2 * 45));
    for (at, (anew, moved)) in anew.iter().zip(&moved).enumerate() {
        let apart = |glyph: &Bounds<ScaledPixels>| {
            let sides = |one: &Bounds<ScaledPixels>| {
                [one.left(), one.top(), one.right(), one.bottom()].map(|side| side.as_f32())
            };
            let from = |other| {
                let pairs = sides(glyph).into_iter().zip(sides(other));
                pairs.map(|(a, b)| (a - b).abs()).fold(0f32, f32::max)
            };
            moved.iter().map(from).fold(f32::MAX, f32::min)
        };
        // A pixel of the page is two here. Drawn anew, a letter is set to a part of one; moved, it is where it is.
        let elsewhere: Vec<_> = anew.iter().filter(|glyph| apart(glyph) > 2.).collect();
        let unseen = match FRAME * (at as u32 + 1) <= begun {
            true => letters,
            false => 0,
        };
        assert!(
            elsewhere.len() <= unseen,
            "frame {at}: the scene has none where these are: {elsewhere:?}"
        );
    }
}

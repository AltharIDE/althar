//! An overlay the scene pops shows what drawing it anew for each frame does, as the gallery's captures still draw it, and
//! draws nothing for it. Alone in its file: how motion is drawn is the whole process's.
#![cfg(feature = "test-support")]

use std::{cell::Cell, rc::Rc, time::Duration};

use althar_kit::{
    foundations::loops,
    primitives::{Button, Dialog, HoverCard, Menu, MenuItem, Popover, Select, SelectOption},
};
use gpui_kit::{
    AnyElement, Bounds, Context, IntoElement, ParentElement as _, Render, ScaledPixels,
    Styled as _, TestAppContext, VisualTestContext, Window, div, px, rgb,
};

const EACH: Duration = Duration::from_millis(8);

/// A page of its own colours behind what opens on it.
struct Page {
    what: usize,
    open: Rc<Cell<bool>>,
    drawn: usize,
}

/// Each overlay, open or shut as asked.
fn overlay(what: usize, open: bool) -> AnyElement {
    let words = "It is open";
    let inside = || {
        div()
            .p(px(10.))
            .child("What it says")
            .child(div().opacity(0.5).bg(rgb(0xff0000)).child("Faint"))
    };
    match what {
        0 => Popover::new("over", Button::new("button", "Open"), words)
            .open(open)
            .entrance(24., -6.)
            .child(inside())
            .into_any_element(),
        1 => Menu::new("over", Button::new("button", "Open"), words)
            .open(open)
            .child(MenuItem::new("The first"))
            .child(MenuItem::new("The second").disabled(true))
            .into_any_element(),
        2 => {
            let options = [("one", "The first"), ("two", "The second")];
            let options = options.map(|(value, label)| SelectOption {
                value: value.into(),
                label: label.into(),
                disabled: false,
            });
            let select = Select::new("over", options.to_vec(), Some("one".into()));
            select.open(open).into_any_element()
        }
        3 => HoverCard::new("over", Button::new("button", "Open"), inside(), words)
            .open(open)
            .into_any_element(),
        _ if !open => div().into_any_element(),
        _ => Dialog::new("over", words, |_, _| {})
            .child(inside())
            .actions([Button::new("go", "Go").into_any_element()])
            .into_any_element(),
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.drawn += 1;
        div()
            .size_full()
            .p(px(40.))
            .bg(rgb(0xffffff))
            .child(div().w(px(90.)).h(px(300.)).absolute().bg(rgb(0x00ffff)))
            .child(overlay(self.what, self.open.get()))
    }
}

/// What a frame shows: the box round each stretch of boxes, how many letters there are and the box round them, and how opaque
/// what is under what fades is laid back over it.
#[derive(Debug, Default)]
struct Shown {
    boxes: Vec<[f32; 4]>,
    letters: Vec<[f32; 4]>,
    laid_back: Vec<f32>,
    ink: f32,
}

fn sides(at: Bounds<ScaledPixels>) -> [f32; 4] {
    [at.left(), at.top(), at.right(), at.bottom()].map(|side| side.as_f32())
}

fn shown(cx: &mut VisualTestContext) -> Shown {
    cx.update(|window, cx| {
        window.advance_scene(cx);
        let quads = window.painted_quads();
        // By colour: one between two pixels is drawn in parts.
        let mut boxes: Vec<(gpui_kit::Hsla, Bounds<ScaledPixels>)> = Vec::new();
        let mut ink = 0f32;
        for quad in quads {
            let Some(solid) = quad.background.as_solid().filter(|solid| solid.a > 0.004) else {
                continue;
            };
            let at = quad.bounds.intersect(&quad.content_mask.bounds);
            if at.is_empty() {
                continue;
            }
            ink = ink.max(solid.a * f32::from(u8::from(solid.a < 1.)));
            let same = |of: &gpui_kit::Hsla| {
                gpui_kit::Hsla { a: 1., ..*of } == gpui_kit::Hsla { a: 1., ..solid }
            };
            match boxes.iter_mut().find(|(of, _)| same(of)) {
                Some((_, whole)) => *whole = whole.union(&at),
                None => boxes.push((solid, at)),
            }
        }
        Shown {
            boxes: boxes.into_iter().map(|(_, at)| sides(at)).collect(),
            letters: window
                .painted_glyph_bounds()
                .into_iter()
                .map(sides)
                .collect(),
            laid_back: window.laid_back(),
            ink,
        }
    })
}

/// The window's next frame, drawn if something asked for it.
fn frame(cx: &mut VisualTestContext) -> Shown {
    cx.executor().advance_clock(EACH);
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    cx.run_until_parked();
    shown(cx)
}

fn ways(
    what: usize,
    by_scene: bool,
    less: bool,
    app: &mut TestAppContext,
) -> (Vec<Shown>, [usize; 2]) {
    loops::sample(!by_scene);
    app.update(|cx| cx.set_reduce_motion(less));
    let open = Rc::new(Cell::new(false));
    let asked = open.clone();
    let (view, cx) = app.add_window_view(move |_, _| Page {
        what,
        open: asked,
        drawn: 0,
    });
    let mut frames = Vec::new();
    let mut drew = [0; 2];
    for (way, drew) in [true, false].into_iter().zip(&mut drew) {
        for _ in 0..4 {
            frame(cx);
        }
        open.set(way);
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        // Where it goes is known once it was laid out, and drawn there from the frame after.
        for _ in 0..2 {
            frames.push(frame(cx));
        }
        let before = view.read_with(cx, |page, _| page.drawn);
        let lasts = if way { 200 } else { 140 };
        for _ in 2..lasts / EACH.as_millis() as usize {
            frames.push(frame(cx));
        }
        *drew = view.read_with(cx, |page, _| page.drawn) - before;
        for _ in 0..6 {
            frame(cx);
        }
        frames.push(frame(cx));
    }
    loops::sample(false);
    (frames, drew)
}

#[gpui_kit::test]
fn what_the_scene_pops_shows_what_drawing_it_anew_does(app: &mut TestAppContext) {
    app.update(althar_kit::init);
    for what in 0..5 {
        for less in [false, true] {
            let (anew, often) = ways(what, false, less, app);
            let (moved, drew) = ways(what, true, less, app);
            // A card no pointer opened is there at once.
            let each = [if what == 3 { 0 } else { 23 }, 15];
            assert_eq!(
                often, each,
                "{what}: how often its page is drawn for it anew"
            );
            // A select's field eases its colour for half as long, and is drawn for that.
            let own = if what == 2 && !less { 12 } else { 0 };
            assert_eq!(
                drew,
                [own, own],
                "{what}: how often with the scene popping it"
            );
            for (at, (anew, moved)) in anew.iter().zip(&moved).enumerate() {
                let says = format!("{what}, less {less}, frame {at}:\n{anew:?}\n{moved:?}");
                assert_eq!(anew.boxes.len(), moved.boxes.len(), "{says}");
                assert_eq!(anew.letters.len(), moved.letters.len(), "{says}");
                let sides = anew.boxes.iter().zip(&moved.boxes);
                for (anew, moved) in sides.chain(anew.letters.iter().zip(&moved.letters)) {
                    let apart = anew.iter().zip(moved).map(|(a, b)| (a - b).abs());
                    assert!(
                        apart.fold(0f32, f32::max) <= 2.,
                        "{anew:?} {moved:?} in {says}"
                    );
                }
                let faded = |shown: &Shown| shown.laid_back.first().copied().unwrap_or(0.);
                assert!((faded(anew) - faded(moved)).abs() < 0.01, "{says}");
                assert!((anew.ink - moved.ink).abs() < 0.01, "{says}");
            }
        }
    }
}

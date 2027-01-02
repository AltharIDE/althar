//! What the scene moves shows what drawing it anew for each frame does, as the gallery's captures still draw it. Alone in
//! its file: how loops are drawn is the whole process's.

use std::time::Duration;

use althar_kit::{
    css::{Module, el},
    foundations::{TaskStatus, TrackStep, loops},
    primitives::{LiveDot, Skeleton, StepTrack, TaskGlyph, TrackItem},
};
use gpui_kit::{
    Context, IntoElement, ParentElement as _, Quad, Render, Styled as _, TestAppContext, Window,
    div, px,
};

struct All;

impl Render for All {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        static LIGHTBOX: Module = Module::new("thread/SmallChange/SmallChange.module.css");
        let steps = vec![TrackItem {
            label: "Build".into(),
            state: TrackStep::Now,
        }];
        let line = || div().w(px(120.)).h(px(24.));
        div()
            .child(line().child(LiveDot::new("ping").ping(true)))
            .child(line().child(LiveDot::new("signal").ping(true).signal(true)))
            .child(line().child(LiveDot::new("pulse").pulse(true)))
            .child(line().child(Skeleton::new("skeleton")))
            .child(line().child(TaskGlyph::new("glyph", TaskStatus::Running)))
            .child(line().child(StepTrack::new("track", steps)))
            .child(
                el(&LIGHTBOX, "stop")
                    .attr("data-at", "now")
                    .child(el(&LIGHTBOX, "knot").id("knot")),
            )
    }
}

/// What shows of each box, and its colour's opacity: a gradient's as none. GPUI cuts a rounded box in parts by its corners,
/// so those one after another of one colour are taken together.
fn seen(quads: &[Quad]) -> Vec<([f32; 4], f32)> {
    let mut all: Vec<([f32; 4], f32)> = Vec::new();
    for quad in quads {
        let at = quad.bounds.intersect(&quad.content_mask.bounds);
        let ink = quad.background.as_solid().map_or(0., |ink| ink.a) + quad.border_color.a;
        let gradient = quad.background.as_solid().is_none() && !quad.background.is_transparent();
        if at.is_empty() || (ink <= 0.004 && !gradient) {
            continue;
        }
        let [left, top, right, bottom] =
            [at.left(), at.top(), at.right(), at.bottom()].map(|side| side.as_f32());
        match all.last_mut() {
            Some((whole, last)) if (*last - ink).abs() < 1e-4 => {
                *whole = [
                    whole[0].min(left),
                    whole[1].min(top),
                    whole[2].max(right),
                    whole[3].max(bottom),
                ];
            }
            _ => all.push(([left, top, right, bottom], ink)),
        }
    }
    all
}

#[gpui_kit::test]
fn the_scene_shows_what_drawing_it_anew_does(cx: &mut TestAppContext) {
    cx.update(althar_kit::init);
    // Every 90 ms of three seconds, each round's start and end among them.
    let mut frames = [Vec::new(), Vec::new()];
    for (drawn_anew, frames) in [true, false].into_iter().zip(&mut frames) {
        loops::sample(drawn_anew);
        let (view, cx) = cx.add_window_view(|_, _| All);
        cx.run_until_parked();
        for _ in 0..34 {
            if drawn_anew {
                view.update(cx, |_, cx| cx.notify());
                cx.run_until_parked();
            }
            frames.push(cx.update(|window, cx| {
                window.advance_scene(cx);
                seen(&window.painted_quads())
            }));
            cx.executor().advance_clock(Duration::from_millis(90));
        }
    }
    loops::sample(false);
    let [anew, moved] = frames;
    for (at, (anew, moved)) in anew.iter().zip(&moved).enumerate() {
        assert_eq!(anew.len(), moved.len(), "frame {at}: {anew:?}\n{moved:?}");
        for ((anew, ink), (moved, by_scene)) in anew.iter().zip(moved) {
            // Drawn anew, a box is laid to the pixel; moved, it is where it is, as a browser's compositor has it.
            let apart = anew.iter().zip(moved).map(|(a, b)| (a - b).abs());
            let apart = apart.fold(0f32, f32::max);
            assert!(apart <= 1., "frame {at}: {anew:?} {moved:?}");
            assert!(
                (ink - by_scene).abs() < 0.01,
                "frame {at}: {ink} {by_scene}"
            );
        }
    }
}

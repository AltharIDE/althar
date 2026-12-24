//! What loops for ever is moved by the scene: its view is drawn once, however long it runs, and shows what drawing it
//! anew would have.

use std::{cell::Cell, rc::Rc, time::Duration};

use althar_kit::{
    css::{Module, el},
    foundations::{Light, Moving, ProjectInk, ProjectMark, TaskStatus, TrackStep},
    primitives::{LiveDot, Skeleton, Spinner, StepTrack, TaskGlyph, TrackItem},
};
use gpui_kit::{
    AnyElement, App, Context, IntoElement, LoopPose, ParentElement as _, Quad, Render, Styled as _,
    TestAppContext, VisualTestContext, Window, div, point, px, rgb,
};

type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

struct Shown {
    draw: Draw,
    drawn: Rc<Cell<usize>>,
}

impl Render for Shown {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drawn.set(self.drawn.get() + 1);
        div().size_full().child((self.draw)(window, cx))
    }
}

/// A window showing `draw`, and how many times it was drawn.
fn shown(
    cx: &mut TestAppContext,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> (Rc<Cell<usize>>, &mut VisualTestContext) {
    cx.update(althar_kit::init);
    let drawn = Rc::new(Cell::new(0));
    let count = drawn.clone();
    let (_, cx) = cx.add_window_view(|_, _| Shown {
        draw: Box::new(draw),
        drawn: count,
    });
    cx.run_until_parked();
    (drawn, cx)
}

/// Runs `ms` on, the display's frames with it, and gives what the scene then shows and how long it needs no frame for.
fn after(cx: &mut VisualTestContext, ms: u64) -> (Vec<Quad>, Option<Duration>) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        let next = window.advance_scene(cx);
        (window.painted_quads(), next)
    })
}

/// `breathe`, there and back between whole and 0.55, as Skeleton's CSS has it.
#[gpui_kit::test]
fn a_css_animation_for_ever_draws_its_view_once(cx: &mut TestAppContext) {
    static SKELETON: Module = Module::new("primitives/Skeleton/Skeleton.module.css");
    let (drawn, cx) = shown(cx, |_, _| {
        el(&SKELETON, "skeleton")
            .id("skeleton")
            .style("width", "40px")
            .style("height", "10px")
            .style("background", "#f00")
            .into_any_element()
    });
    // Its first frames settle what it asks of its state; from then on, none.
    after(cx, 0);
    let before = drawn.get();
    let opacity = |quads: &[Quad]| {
        let red = quads.iter().filter_map(|quad| quad.background.as_solid());
        red.filter(|colour| colour.s > 0.9)
            .map(|colour| colour.a)
            .next()
            .expect("the skeleton is painted")
    };
    let (quads, next) = after(cx, 0);
    assert!((opacity(&quads) - 1.).abs() < 0.01, "{}", opacity(&quads));
    assert!(next.is_some());
    assert!((opacity(&after(cx, 1600).0) - 0.55).abs() < 0.01);
    assert!((opacity(&after(cx, 1600).0) - 1.).abs() < 0.01);
    let half = opacity(&after(cx, 800).0);
    assert!(half > 0.56 && half < 0.99, "{half}");
    assert_eq!(drawn.get(), before);
}

/// The sheen of the step under way glides within its bar, which clips it, and rests past its end.
#[gpui_kit::test]
fn a_running_steps_sheen_draws_nothing_round_it(cx: &mut TestAppContext) {
    let (drawn, cx) = shown(cx, |_, _| {
        let steps = vec![TrackItem {
            label: "Build".into(),
            state: TrackStep::Now,
        }];
        let track = StepTrack::new("track", steps).status(TaskStatus::Running);
        div().w(px(200.)).child(track).into_any_element()
    });
    after(cx, 0);
    let before = drawn.get();
    // The light's two halves are the only gradients there.
    let light = |quads: &[Quad]| -> Vec<(f32, bool)> {
        let halves = quads.iter().filter(|quad| {
            quad.background.as_solid().is_none() && !quad.background.is_transparent()
        });
        halves
            .map(|quad| {
                let seen = quad.bounds.intersect(&quad.content_mask.bounds);
                (quad.bounds.origin.x.as_f32(), !seen.is_empty())
            })
            .collect()
    };
    let start = light(&after(cx, 0).0);
    assert_eq!(start.len(), 2, "{start:?}");
    assert!(start.iter().all(|(_, seen)| !seen), "{start:?}");
    let middle = light(&after(cx, 1100).0);
    assert!(
        middle[0].0 > start[0].0 && middle.iter().any(|(_, seen)| *seen),
        "{middle:?}"
    );
    let (quads, next) = after(cx, 1400);
    assert!(light(&quads).iter().all(|(_, seen)| !seen));
    // At rest for the last 30% of its round, it needs no frame till the next one starts.
    assert!(
        next.is_some_and(|next| next > Duration::from_millis(500)),
        "{next:?}"
    );
    assert_eq!(drawn.get(), before);
}

/// The arc round a running project's mark, a picture for each place, one shown at a time.
#[gpui_kit::test]
fn a_running_projects_arc_draws_nothing_round_it(cx: &mut TestAppContext) {
    let (drawn, cx) = shown(cx, |_, _| {
        ProjectMark::new("althar", ProjectInk::Teal)
            .running(true)
            .into_any_element()
    });
    after(cx, 0);
    let before = drawn.get();
    for _ in 0..20 {
        assert!(after(cx, 90).1.is_some());
    }
    assert_eq!(drawn.get(), before);
}

/// Those the kit draws by hand: a ring, a breath, a wash, a wheel.
#[gpui_kit::test]
fn the_kits_own_loops_draw_nothing_round_them(cx: &mut TestAppContext) {
    let (drawn, cx) = shown(cx, |_, _| {
        div()
            .child(LiveDot::new("ping").ping(true))
            .child(LiveDot::new("pulse").pulse(true))
            .child(Skeleton::new("skeleton"))
            .child(TaskGlyph::new("glyph", TaskStatus::Running))
            .child(Spinner::new("spinner"))
            .into_any_element()
    });
    after(cx, 0);
    let before = drawn.get();
    let first = after(cx, 100).0;
    let next = after(cx, 100);
    assert!(next.1.is_some());
    let mut both = first.iter().zip(&next.0);
    assert!(both.any(|(a, b)| a.bounds != b.bounds));
    for _ in 0..20 {
        after(cx, 90);
    }
    assert_eq!(drawn.get(), before);
}

/// With less motion nothing loops, and nothing asks for a frame.
#[gpui_kit::test]
fn with_less_motion_it_stands_still(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (_, cx) = shown(cx, |_, _| {
        let mark = ProjectMark::new("althar", ProjectInk::Teal).running(true);
        let steps = vec![TrackItem {
            label: "Build".into(),
            state: TrackStep::Now,
        }];
        div()
            .child(mark)
            .child(StepTrack::new("track", steps).status(TaskStatus::Running))
            .into_any_element()
    });
    after(cx, 0);
    assert_eq!(after(cx, 100).1, None);
}

/// A light over words is their copy, seen through a window that glides as the copy moves back as far: the copy stands
/// where it is, and only what cuts it moves.
#[gpui_kit::test]
fn a_window_glides_over_what_stands_still(cx: &mut TestAppContext) {
    let (drawn, cx) = shown(cx, |window, cx| {
        let glide = |id: &'static str, share: f32, window: &mut Window, cx: &mut App| {
            let pose = move |at: f32| LoopPose {
                share: point(share * at, 0.),
                ..LoopPose::default()
            };
            Moving::of(id, Duration::from_secs(1), pose, window, cx).expect("nothing holds loops")
        };
        let sweep = glide("sweep", 1., window, cx);
        let stay = glide("stay", -0.5, window, cx);
        let copy = div()
            .absolute()
            .top_0()
            .left_0()
            .w(px(100.))
            .h(px(10.))
            .bg(rgb(0xff0000));
        let pane = div()
            .absolute()
            .top_0()
            .left_0()
            .w(px(50.))
            .h(px(10.))
            .overflow_hidden()
            .child(stay.draw(copy));
        let words = div().relative().w(px(100.)).h(px(10.));
        words.child(sweep.draw(pane)).into_any_element()
    });
    after(cx, 0);
    let before = drawn.get();
    let seen = |quads: &[Quad]| {
        let red = |quad: &&Quad| quad.background.as_solid().is_some_and(|it| it.s > 0.9);
        let quad = quads.iter().find(red).expect("the copy is painted");
        let (at, cut) = (quad.bounds.origin.x, quad.content_mask.bounds);
        (at.as_f32(), cut.left().as_f32(), cut.right().as_f32())
    };
    assert_eq!(seen(&after(cx, 0).0), (0., 0., 100.));
    let scale = cx.update(|window, _| window.scale_factor());
    let (at, left, right) = seen(&after(cx, 500).0);
    let near = |a: f32, b: f32| assert!((a - b * scale).abs() < 0.1, "{a} {b}");
    near(at, 0.);
    near(left, 25.);
    near(right, 75.);
    assert_eq!(drawn.get(), before);
}

/// Home stands still but for its light: a window left open there shows 20 frames a second, not the 30 of what turns.
#[gpui_kit::test]
fn the_light_drifts_in_fewer_frames_than_what_turns_and_draws_nothing_round_it(
    cx: &mut TestAppContext,
) {
    let (drawn, cx) = shown(cx, |_, _| {
        let light = Light::new("light").height(0.7);
        div().size_full().child(light).into_any_element()
    });
    // It drifts in the active window alone.
    cx.update(|window, _| window.activate_window());
    // Risen, each column on its own beat.
    for _ in 0..400 {
        after(cx, 20);
    }
    let before = drawn.get();
    let (_, next) = after(cx, 3000);
    assert_eq!(next, Some(Duration::from_millis(42)));
    assert_eq!(drawn.get(), before);
}

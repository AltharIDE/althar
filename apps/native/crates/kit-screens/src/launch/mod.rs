//! `screens/Launch`: how the window opens: Althar's light rises off its bottom and the mark comes up out of it, held a
//! moment to be seen; then the light sinks back, the veil's paper goes, and what is behind arrives piece by piece
//! ([`arrive`]). It plays once a window. `quick` opens at once, with the mark set and gone in a fade: where there is
//! something to come back to, or where motion is reduced (which it also follows on its own).
//!
//! - What it opens onto is the window's own, drawn from the start with this over it: here is the veil alone, put last in
//!   what holds both. The web makes what is behind inert until it opens; here a press or a key while the light rises is
//!   the veil's, and skips to the mark set. Opening at once, the veil lets every press and key through from its first
//!   frame, so a window with projects takes them as soon as it is drawn.
//! - The web draws the mark on a canvas, a frame at a time; here each frame is an SVG of the same circles.

mod timeline;

use std::fmt::Write as _;
use std::time::Instant;

use althar_kit::foundations::LightFrame;
use althar_kit::foundations::halftone_mark::{BORE, DOTS};
use althar_kit::foundations::picture::{Picture, css};
use althar_kit::motion::arrive;
use althar_kit::observe::ObservePart as _;
use althar_kit::theme::{ActiveTheme as _, colour};
use gpui_kit::{
    AnyElement, App, ElementId, Hsla, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ParentElement as _, RenderOnce, Styled as _, Window, canvas, div,
    prelude::FluentBuilder as _, px,
};

use timeline::{
    PARTICLES, SET, SETTLE, SETTLED, Speck, THROUGH, dot_at, light_at, paper_at, particle_at,
    point_at, quick, quick_at,
};

/// What the mark covers, in its 24 grid: the section, with room below for the dots to rise from and fall to.
const REGION: (f64, f64, f64, f64) = (1., 4.5, 22., 30.);
/// The smallest a dot is drawn, in px, so the pale tip still holds in a small window.
const LEAST_DOT: f64 = 0.6;

/// The veil a window opens under. See the [module docs](self).
#[derive(IntoElement)]
pub struct Launch {
    id: ElementId,
    ready: bool,
    quick: bool,
    over: Option<Box<dyn Fn()>>,
}

impl Launch {
    pub fn new(id: impl Into<ElementId>) -> Launch {
        Launch {
            id: id.into(),
            ready: false,
            quick: false,
            over: None,
        }
    }

    /// What it opens onto is ready: once the mark is up, it opens.
    pub fn ready(mut self, ready: bool) -> Launch {
        self.ready = ready;
        self
    }

    /// Told once it has gone, and in each frame drawn after.
    pub fn on_over(mut self, over: impl Fn() + 'static) -> Launch {
        self.over = Some(Box::new(over));
        self
    }

    /// Open with the mark already set, and fade.
    pub fn quick(mut self, quick: bool) -> Launch {
        self.quick = quick;
        self
    }
}

/// Where the opening is, from frame to frame.
struct Playing {
    began: Instant,
    /// How it opens, as it was when it began: what it opens onto may say otherwise since.
    quick: bool,
    /// How far a skip has moved time on, in ms.
    shift: f64,
    skipped: bool,
    ready: Option<Instant>,
    /// When it opened: in the opening's own time, or, opening at once, in ms since it began.
    opened: Option<f64>,
    done: bool,
    /// Its pictures were let go.
    gone: bool,
}

/// What a frame of it shows.
struct Frame {
    t: f64,
    opened: Option<f64>,
    /// It opened in this frame, playing.
    opens: bool,
}

impl Playing {
    fn frame(&mut self, ready: bool, now: Instant) -> Option<Frame> {
        let ms = |from: Instant| now.saturating_duration_since(from).as_secs_f64() * 1000.;
        if self.done {
            return None;
        }
        if ready {
            self.ready.get_or_insert(now);
        }
        let settled = self.ready.is_some_and(|at| ms(at) >= SETTLE);
        let since = ms(self.began);
        if self.skipped {
            self.shift = self.shift.max(SET - since);
        }
        let (t, earliest, lasts) = match self.quick {
            true => (since, quick::HOLD, quick::FADE),
            false => (since + self.shift, SET, THROUGH),
        };
        let mut opens = false;
        if self.opened.is_none() && settled && t >= earliest {
            self.opened = Some(t);
            opens = !self.quick;
        }
        self.done = self.opened.is_some_and(|opened| t - opened >= lasts);
        (!self.done).then_some(Frame {
            t,
            opened: self.opened,
            opens,
        })
    }
}

impl RenderOnce for Launch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = cx.background_executor().now();
        let at_once = self.quick || cx.reduce_motion();
        let playing = window.use_keyed_state(self.id.clone(), cx, |_, _| Playing {
            began: now,
            quick: at_once,
            shift: 0.,
            skipped: false,
            ready: None,
            opened: None,
            done: false,
            gone: false,
        });
        let (frame, at_once) = playing.update(cx, |playing, _| {
            // Known to have something to come back to only once it is ready, it opens at once from there.
            playing.quick |= at_once && playing.opened.is_none();
            (playing.frame(self.ready, now), playing.quick)
        });
        let theme = cx.theme().tokens;
        let (paper, live) = (colour(theme.n_2), colour(theme.live));
        let viewport = window.viewport_size();
        let size = (f32::from(viewport.width), f32::from(viewport.height));
        let Some(frame) = frame else {
            // Over: what it drew is let go, as it isn't drawn again.
            if !playing.update(cx, |playing, _| std::mem::replace(&mut playing.gone, true)) {
                LightFrame::let_go(cx);
                Picture::let_go([drawing(SETTLED, None, size, live).0.as_str()], cx);
            }
            if let Some(over) = &self.over {
                over();
            }
            return div().absolute().into_any_element();
        };
        // At once, the mark is set and nothing moves until what is behind it is ready, which draws it again.
        if !at_once || self.ready || frame.opened.is_some() {
            window.request_animation_frame();
        }
        if frame.opens {
            arrive::opens(window, cx);
        }
        let veil = div().absolute().inset_0().overflow_hidden();
        if at_once {
            let shown = (frame.opened).map_or(1., |opened| quick_at(frame.t - opened));
            return veil
                .opacity(shown as f32)
                .bg(paper)
                .child(mark(SETTLED, None, size, live))
                .part("veil")
                .into_any_element();
        }
        let light = light_at(frame.t, frame.opened);
        veil.child(
            div()
                .absolute()
                .inset_0()
                .bg(paper)
                .opacity(paper_at(frame.t, frame.opened) as f32)
                .part("paper"),
        )
        .child(LightFrame {
            columns: light.columns,
            strength: light.strength as f32,
            grain: light.grain as f32,
        })
        .child(mark(frame.t, frame.opened, size, live))
        // Until it opens, what is behind can't be used: a press or a key skips to the mark set.
        .when(frame.opened.is_none(), |veil| {
            let (pressed, typed) = (playing.clone(), playing);
            veil.occlude()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    pressed.update(cx, |playing, _| playing.skipped = true);
                })
                .child(
                    canvas(
                        |_, _, _| {},
                        move |_, (), window, _| {
                            window.on_key_event(move |_: &KeyDownEvent, phase, _, cx| {
                                if phase.capture() {
                                    typed.update(cx, |playing, _| playing.skipped = true);
                                    cx.stop_propagation();
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_0(),
                )
        })
        .into_any_element()
    }
}

/// The mark as it is at `t`, a little above the middle of a window of `size`: its dots, the point's particles, and the
/// point.
fn mark(t: f64, opened: Option<f64>, size: (f32, f32), live: Hsla) -> AnyElement {
    let (svg, (left, top, wide, high)) = drawing(t, opened, size, live);
    // Set, it is one picture, kept; coming up and falling back, each frame's is its own.
    let picture = match t >= SETTLED && opened.is_none() {
        true => Picture::new(svg),
        false => Picture::moving(svg),
    };
    div()
        .absolute()
        .left(px(left as f32))
        .top(px(top as f32))
        .w(px(wide as f32))
        .h(px(high as f32))
        .child(picture)
        .into_any_element()
}

/// [`mark`]'s document, and where it goes in the window: its left, top, width and height.
fn drawing(
    t: f64,
    opened: Option<f64>,
    size: (f32, f32),
    live: Hsla,
) -> (String, (f64, f64, f64, f64)) {
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    // Px per grid unit.
    let k = (width.min(height) * 0.0088).clamp(4.5, 8.5);
    let (x, y, wide, high) = REGION;
    let mut body = String::new();
    let mut draw = |speck: Option<Speck>, least: f64| {
        if let Some(at) = speck {
            let _ = write!(
                body,
                r#"<circle cx="{:.3}" cy="{:.3}" r="{:.3}" fill-opacity="{:.3}"/>"#,
                at.x,
                at.y,
                at.r.max(least),
                at.alpha
            );
        }
    };
    for dot in DOTS.iter() {
        draw(dot_at(dot, t, opened), LEAST_DOT / k);
    }
    for i in 0..PARTICLES.len() {
        draw(particle_at(i, t), 0.);
    }
    draw(point_at(t, opened), 0.);
    let (w, h) = (wide * k, high * k);
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x} {y} {wide} {high}" width="{w}" height="{h}"><g fill="{}">{body}</g></svg>"#,
        css(live)
    );
    let left = width / 2. + (x - BORE.x) * k;
    let top = height * 0.43 + (y - BORE.y) * k;
    (svg, (left, top, w, h))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn at_once_it_asks_for_no_frame_until_what_it_opens_onto_is_ready() {
        use std::{cell::Cell, rc::Rc};

        let (ready, drawn) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
        let (now, draws) = (ready.clone(), drawn.clone());
        let mut app = althar_kit::harness::app();
        let cx = althar_kit::harness::open(&mut app, move |_, _| {
            draws.set(draws.get() + 1);
            Launch::new("launch")
                .quick(true)
                .ready(now.get())
                .into_any_element()
        });
        // The frames it asks for, as the screen shows them.
        let asked = |frames: usize, cx: &mut gpui_kit::VisualTestContext| {
            let before = drawn.get();
            for _ in 0..frames {
                cx.executor().advance_clock(Duration::from_millis(16));
                cx.update(|window, cx| window.simulate_next_frame(cx));
                cx.run_until_parked();
            }
            drawn.get() - before
        };
        asked(3, cx);
        assert_eq!(asked(5, cx), 0, "nothing in it moves");
        ready.set(true);
        cx.update(|window, _| window.refresh());
        assert!(asked(5, cx) >= 5, "it opens");
    }

    fn playing(quick: bool) -> (Playing, impl Fn(u64) -> Instant) {
        let began = Instant::now();
        let playing = Playing {
            began,
            quick,
            shift: 0.,
            skipped: false,
            ready: None,
            opened: None,
            done: false,
            gone: false,
        };
        (playing, move |ms| began + Duration::from_millis(ms))
    }

    #[test]
    fn it_opens_once_the_mark_is_set_and_what_is_behind_is_ready_and_is_over_after() {
        let (mut it, at) = playing(false);
        assert!(
            it.frame(false, at(0))
                .is_some_and(|one| one.opened.is_none())
        );
        // Set, but nothing to open onto; then ready, but not yet drawn.
        assert!(
            it.frame(false, at(2000))
                .is_some_and(|one| one.opened.is_none())
        );
        assert!(
            it.frame(true, at(2100))
                .is_some_and(|one| one.opened.is_none())
        );
        assert!(it.frame(true, at(2230)).is_some_and(|one| one.opens));
        assert!(it.frame(true, at(2300)).is_some_and(|one| !one.opens));
        assert!(it.frame(true, at(3200)).is_none());
    }

    #[test]
    fn a_press_skips_to_the_mark_set() {
        let (mut it, at) = playing(false);
        it.frame(true, at(0));
        assert!(
            it.frame(true, at(200))
                .is_some_and(|one| one.opened.is_none())
        );
        it.skipped = true;
        let opened = it.frame(true, at(216)).expect("opening");
        assert!(opened.opens && opened.t >= SET);
    }

    #[test]
    fn at_once_it_holds_a_moment_and_fades() {
        let (mut it, at) = playing(true);
        assert!(
            it.frame(true, at(0))
                .is_some_and(|one| one.opened.is_none())
        );
        let opened = it.frame(true, at(170)).expect("opening");
        assert!(opened.opened.is_some() && !opened.opens);
        assert!(it.frame(true, at(400)).is_none());
    }
}

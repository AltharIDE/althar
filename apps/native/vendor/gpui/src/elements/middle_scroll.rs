//! The middle button's scroll, as Chromium has it on Windows (`AutoscrollController`): pressed over what scrolls, the
//! content goes the way the pointer is from there, the faster the further. Let go where it was pressed, it goes on until
//! the next press; let go further off, it ends there.

use std::time::Instant;

use super::scrollbars::ScrolledByKey;
use crate::{
    Along as _, App, Axis, CursorStyle, MouseButton, Pixels, PlatformInput, Point, Window, point,
    px,
};

/// Nearer to where it was pressed, it stands still.
const STILL: f32 = 15.;

/// One scroll by the middle button.
pub(crate) struct MiddleScroll {
    scrolls: ScrolledByKey,
    from: Point<Pixels>,
    /// How far it has scrolled, to a fraction, and where the box was put by it.
    at: Point<f32>,
    put: Point<Pixels>,
    last: Instant,
    /// Whether the button is still down, and whether the pointer went further off while it was.
    down: bool,
    went: bool,
}

/// How fast it goes along an axis with the pointer so far off, in pixels a millisecond.
fn speed(off: Pixels) -> f32 {
    let off = f32::from(off);
    match off.abs() <= STILL {
        true => 0.,
        false => off.abs().powf(2.2) * 0.000008 * off.signum(),
    }
}

impl MiddleScroll {
    /// The cursor meanwhile: the ways it can go.
    pub(crate) fn cursor(&self) -> CursorStyle {
        match self.scrolls.reach() {
            Some(reach) if reach.y <= px(0.) => CursorStyle::ResizeLeftRight,
            _ => CursorStyle::ResizeUpDown,
        }
    }

    /// On by so many milliseconds, with the pointer there. Whether there is still a box to scroll.
    fn step(&mut self, pointer: Point<Pixels>, ms: f32, window: &mut Window, cx: &mut App) -> bool {
        let Some(reach) = self.scrolls.reach() else {
            return false;
        };
        let stands = self.scrolls.offset();
        if stands != self.put {
            // Something else moved it since.
            self.at = point(-f32::from(stands.x), -f32::from(stands.y));
        }
        let off = pointer - self.from;
        let to = |axis: Axis| {
            let max = f32::from(reach.along(axis));
            (self.at.along(axis) + speed(off.along(axis)) * ms).clamp(0., max)
        };
        let to = point(to(Axis::Horizontal), to(Axis::Vertical));
        if to != self.at {
            self.at = to;
            self.scrolls.put(point(px(-to.x), px(-to.y)), window, cx);
        }
        self.put = self.scrolls.offset();
        true
    }
}

impl Window {
    /// What a scroll by the middle button makes of an event, before anything else hears it. Whether it keeps it.
    pub(crate) fn middle_scroll_hears(&mut self, event: &PlatformInput, cx: &mut App) -> bool {
        let Some(scroll) = &mut self.middle_scroll else {
            return false;
        };
        let (ends, keeps) = match event {
            // The press that ends it is nobody else's.
            PlatformInput::MouseDown(_) => (true, true),
            PlatformInput::KeyDown(key) if key.keystroke.key == "escape" => (true, true),
            PlatformInput::MouseUp(up) if up.button == MouseButton::Middle && scroll.down => {
                scroll.down = false;
                (scroll.went, false)
            }
            PlatformInput::MouseMove(moved) => {
                let off = moved.position - scroll.from;
                let far = |off: Pixels| f32::from(off).abs() > STILL;
                scroll.went |= scroll.down && (far(off.x) || far(off.y));
                (false, false)
            }
            _ => (false, false),
        };
        if ends {
            self.end_middle_scroll(cx);
        }
        keeps
    }

    pub(crate) fn end_middle_scroll(&mut self, cx: &mut App) {
        if self.middle_scroll.take().is_some() {
            self.reset_cursor_style(cx);
        }
    }

    /// A press of the middle button nothing kept to itself: what is under it scrolls by it, where the system has that.
    pub(crate) fn middle_scroll_starts(&mut self, from: Point<Pixels>, cx: &mut App) {
        let scrolls = cx.middle_button_scrolls().then(|| {
            let mut pressed = self.scrolls_by_key.pressed_in().iter();
            pressed
                .find(|scrolls| {
                    (scrolls.reach()).is_some_and(|reach| reach.x > px(0.) || reach.y > px(0.))
                })
                .cloned()
        });
        let Some(scrolls) = scrolls.flatten() else {
            return;
        };
        let put = scrolls.offset();
        self.middle_scroll = Some(MiddleScroll {
            scrolls,
            from,
            at: point(-f32::from(put.x), -f32::from(put.y)),
            put,
            last: Instant::now(),
            down: true,
            went: false,
        });
        self.reset_cursor_style(cx);
        self.middle_scroll_goes_on();
    }

    fn middle_scroll_goes_on(&self) {
        self.on_next_frame(|window, cx| {
            let Some(mut scroll) = window.middle_scroll.take() else {
                return;
            };
            let now = Instant::now();
            // A frame that came late doesn't throw it far.
            let ms = (now - scroll.last).as_secs_f32().min(0.1) * 1000.;
            scroll.last = now;
            let goes = scroll.step(window.mouse_position(), ms, window, cx);
            window.middle_scroll = Some(scroll);
            match goes {
                true => window.middle_scroll_goes_on(),
                false => window.end_middle_scroll(cx),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Context, FocusHandle, InteractiveElement as _, IntoElement, Modifiers, ParentElement as _,
        Render, ScrollHandle, ScrollbarColor, ScrollbarSize, Scrollbars,
        StatefulInteractiveElement as _, Styled as _, TestAppContext, VisualTestContext, black,
        div,
    };

    /// It takes the focus as it is pressed, as a conversation does.
    struct Tall(ScrollHandle, FocusHandle);

    impl Render for Tall {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("tall")
                .w(px(200.))
                .h(px(200.))
                .overflow_y_scroll()
                .track_focus(&self.1)
                .track_scroll(&self.0)
                .child(div().h(px(4000.)))
        }
    }

    #[test]
    fn it_goes_the_faster_the_further() {
        assert_eq!(speed(px(15.)), 0.);
        assert!(speed(px(40.)) > 0. && speed(px(80.)) > 4. * speed(px(40.)));
        assert_eq!(speed(px(-80.)), -speed(px(80.)));
    }

    #[crate::test]
    fn the_middle_button_scrolls_what_it_is_pressed_over(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_middle_button_scrolls(true);
            cx.set_scrollbars(Some(Scrollbars {
                look: None,
                size: ScrollbarSize::Thin,
                color: ScrollbarColor {
                    thumb: black(),
                    track: black(),
                },
            }));
        });
        let handle = ScrollHandle::new();
        let (_, cx) = cx.add_window_view({
            let handle = handle.clone();
            move |_, cx| Tall(handle, cx.focus_handle())
        });
        cx.run_until_parked();
        let at = |y: f32| point(px(50.), px(y));
        let (middle, none) = (MouseButton::Middle, Modifiers::default());
        let step = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                if let Some(mut scroll) = window.middle_scroll.take() {
                    let pointer = window.mouse_position();
                    assert!(scroll.step(pointer, 1000., window, cx));
                    window.middle_scroll = Some(scroll);
                }
            });
            handle.offset().y
        };
        let scrolls =
            |cx: &mut VisualTestContext| cx.update(|window, _| window.middle_scroll.is_some());

        // Let go where it was pressed, it goes on.
        cx.simulate_mouse_down(at(50.), middle, none);
        cx.simulate_mouse_up(at(50.), middle, none);
        assert_eq!(step(cx), px(0.));
        cx.simulate_mouse_move(at(150.), None, none);
        let down = step(cx);
        assert!(down < px(-100.), "{down:?}");
        assert!(step(cx) < down);
        // Until the next press, which presses nothing.
        cx.simulate_mouse_down(at(150.), MouseButton::Left, none);
        cx.simulate_mouse_up(at(150.), MouseButton::Left, none);
        assert!(!scrolls(cx));
        let stands = handle.offset().y;

        // Dragged off, it ends as the button is let go.
        cx.simulate_mouse_down(at(150.), middle, none);
        cx.simulate_mouse_move(at(50.), middle, none);
        assert!(step(cx) > stands);
        cx.simulate_mouse_up(at(50.), middle, none);
        assert!(!scrolls(cx));

        // Escape ends it; and where the system hasn't it, there is none.
        cx.simulate_mouse_down(at(50.), middle, none);
        assert!(scrolls(cx));
        cx.simulate_keystrokes("escape");
        assert!(!scrolls(cx));
        cx.update(|_, cx| cx.set_middle_button_scrolls(false));
        cx.simulate_mouse_down(at(50.), middle, none);
        assert!(!scrolls(cx));
    }
}

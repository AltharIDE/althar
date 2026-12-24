//! A line to type, as an `<input>` keeps it (`styles/base.css`): what is typed starts at the side its first letter reads
//! from, Arabic and Hebrew at the right, and one longer than its place shows from its start again once it is left. What
//! is drawn around it is its consumer's; [`super::Field`] is the kit's own.

use gpui_kit::{
    App, ElementId, Entity, Focusable as _, IntoElement, RenderOnce, TextAlign, Window,
    base::input::{Input, InputState},
    point, px,
};
use unicode_bidi::{Direction, get_base_direction};

/// The line `state` keeps ([module docs](self)).
#[derive(IntoElement)]
pub struct LineInput {
    line: Entity<InputState>,
    centred: bool,
    unchecked: bool,
}

impl LineInput {
    pub fn new(state: &Entity<InputState>) -> LineInput {
        LineInput {
            line: state.clone(),
            centred: false,
            unchecked: false,
        }
    }

    /// In the middle of its place, whichever way it reads (`text-align: center`).
    pub fn centred(mut self, centred: bool) -> LineInput {
        self.centred = centred;
        self
    }

    /// Whether its spelling is checked (`spellCheck`), as a browser checks it unless it is told not to.
    pub fn spell_check(mut self, checked: bool) -> LineInput {
        self.unchecked = !checked;
        self
    }
}

impl RenderOnce for LineInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let LineInput {
            line,
            centred,
            unchecked,
        } = self;
        let focus = line.read(cx).focus_handle(cx);
        let align = match get_base_direction(line.read(cx).value().as_ref()) {
            _ if centred => TextAlign::Center,
            Direction::Rtl => TextAlign::Right,
            _ => TextAlign::Left,
        };
        line.update(cx, |line, cx| line.set_text_align(align, cx));
        let has = focus.is_focused(window);
        crate::spelling::follow(&line, !unchecked, has, window, cx);
        let had = window.use_keyed_state(
            ElementId::from(("line-focus", line.entity_id())),
            cx,
            |_, _| false,
        );
        if *had.read(cx) != has {
            had.update(cx, |had, _| *had = has);
            if !has {
                line.update(cx, |line, cx| {
                    line.set_scroll_offset(point(px(0.), px(0.)), cx)
                });
            }
        }
        Input::new(&line)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{EntityInputHandler as _, ParentElement as _, Styled as _, div};

    use super::*;
    use crate::primitives::{
        Field,
        harness::{app, frame, keys, open},
    };

    /// A line starts at the side its first letter reads from, as `unicode-bidi: plaintext` has an `<input>`'s, and shows
    /// from its start again once it is left.
    #[test]
    fn a_line_starts_where_it_reads_from_and_shows_its_start_once_it_is_left() {
        let mut app = app();
        let line: Rc<RefCell<Option<gpui_kit::Entity<InputState>>>> = Rc::default();
        let cx = open(&mut app, {
            let line = line.clone();
            move |window, cx| {
                let state = window.use_keyed_state("line", cx, InputState::new);
                *line.borrow_mut() = Some(state.clone());
                div()
                    .w(px(120.))
                    .child(LineInput::new(&state))
                    .child(Field::new("next"))
                    .into_any_element()
            }
        });
        let line = line.borrow().clone().unwrap();
        let write = |words: &str, cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| {
                line.update(cx, |line, cx| {
                    line.focus(window, cx);
                    line.set_value(words.to_owned(), window, cx);
                })
            });
            frame(cx);
            frame(cx);
            cx.update(|window, cx| {
                line.update(cx, |line, cx| {
                    let at = line.bounds_for_range(0..1, Default::default(), window, cx);
                    f32::from(at.expect("drawn").origin.x)
                })
            })
        };
        // Its first letter at the place's start, and at its end where it reads from the right.
        assert_eq!(write("Payments", cx), 0.);
        assert!(write("מוצר", cx) > 100.);
        assert!(write("2 מוצר", cx) > 100.);
        write("", cx);
        cx.simulate_input("A name that goes on for much longer than its place");
        frame(cx);
        frame(cx);
        let along = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| f32::from(line.read(cx).scroll_offset().x))
        };
        assert!(along(cx) < -50., "typed, it shows its end: {}", along(cx));
        keys("tab", cx);
        frame(cx);
        frame(cx);
        assert_eq!(along(cx), 0.);
    }
}

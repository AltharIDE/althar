//! `primitives/Heading`: a heading at the rank it is given.

use gpui_kit::{
    App, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, div,
};

use crate::css::el::collapsed;
use crate::motion::named::names;
use crate::observe::Observe;

/// A heading's rank. Components that title themselves take one as `heading_level`, since only the page knows where
/// they sit in its outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HeadingLevel {
    H1 = 1,
    H2,
    H3,
    H4,
    H5,
    H6,
}

impl HeadingLevel {
    /// One rank down, for a component's inner headings, stopping at 6.
    pub fn below(self) -> HeadingLevel {
        match self {
            HeadingLevel::H1 => HeadingLevel::H2,
            HeadingLevel::H2 => HeadingLevel::H3,
            HeadingLevel::H3 => HeadingLevel::H4,
            HeadingLevel::H4 => HeadingLevel::H5,
            HeadingLevel::H5 | HeadingLevel::H6 => HeadingLevel::H6,
        }
    }

    /// The rank as a number, 1 to 6, as `aria-level` says it.
    pub fn rank(self) -> usize {
        self as usize
    }

    /// What a browser gives a bare `<hN>` (Chromium's html.css): its font size, times its parent's, and its margin
    /// above and below, times its own size. Bold at every rank.
    fn browser_look(self) -> (f32, f32) {
        match self {
            HeadingLevel::H1 => (2., 0.67),
            HeadingLevel::H2 => (1.5, 0.83),
            HeadingLevel::H3 => (1.17, 1.),
            HeadingLevel::H4 => (1., 1.33),
            HeadingLevel::H5 => (0.83, 1.67),
            HeadingLevel::H6 => (0.67, 2.33),
        }
    }
}

/// A heading at the rank it is given. Its look comes from how it is styled, not its rank: a heading with no style of
/// its own looks as a browser draws a bare `<hN>`, as the web kit's does, and every part that uses one sets its own.
/// Its name, for a screen reader, is its words.
#[derive(IntoElement)]
pub struct Heading {
    id: ElementId,
    level: HeadingLevel,
    text: SharedString,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
    /// Where focus can be sent, as the web's `tabIndex={-1}` and a ref: never a stop of Tab's.
    focus: Option<FocusHandle>,
}

impl Heading {
    pub fn new(
        id: impl Into<ElementId>,
        level: HeadingLevel,
        text: impl Into<SharedString>,
    ) -> Heading {
        Heading {
            id: id.into(),
            level,
            // Its spaces, tabs and line breaks are each a space, as in any element that says nothing of them.
            text: collapsed(&text.into()),
            style: StyleRefinement::default(),
            focus: None,
        }
    }

    /// The heading takes focus where it is sent there through this handle, as the web's `tabIndex={-1}` with a ref:
    /// a part that opens out lands focus on its title, so a screen reader says where it is.
    pub fn focus(mut self, focus: &FocusHandle) -> Heading {
        self.focus = Some(focus.clone());
        self
    }
}

impl Styled for Heading {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Heading {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let (size, margin) = self.level.browser_look();
        let rem = window.rem_size();
        // An em is the parent's size for the font, and the heading's own for its margins: its own as the consumer
        // sets it, where it does.
        let font_size = match self.style.text.font_size {
            Some(own) => own.to_pixels(rem),
            None => window.text_style().font_size.to_pixels(rem) * size,
        };
        let mut heading = div()
            .id(self.id)
            .role(Role::Heading)
            .aria_level(self.level.rank())
            .aria_label(self.text.clone())
            .text_size(font_size)
            .font_weight(FontWeight::BOLD)
            .my(font_size * margin);
        heading.style().refine(&self.style);
        if let Some(focus) = &self.focus {
            heading = heading.track_focus(focus);
        }
        heading.child(names(&self.text)).child(self.text).observe()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui_kit::{IntoElement, accesskit};

    use super::{Heading, HeadingLevel};
    use crate::{
        control::focus_handle,
        harness::{app, frame, keys, nodes, open},
    };

    const LEVELS: [HeadingLevel; 6] = [
        HeadingLevel::H1,
        HeadingLevel::H2,
        HeadingLevel::H3,
        HeadingLevel::H4,
        HeadingLevel::H5,
        HeadingLevel::H6,
    ];

    /// It is a heading at the rank it is given, named by its words.
    #[test]
    fn is_a_heading_at_the_rank_it_is_given() {
        for level in LEVELS {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                Heading::new("title", level, "Checkout retries").into_any_element()
            });
            let heading = nodes(cx)
                .into_iter()
                .find(|node| node.node.role() == accesskit::Role::Heading)
                .expect("a heading");
            assert_eq!(heading.node.level(), Some(level.rank()));
            assert_eq!(heading.node.label(), Some("Checkout retries"));
        }
    }

    /// A tab or a line break in a name is a space, so that it is one line, as wide as its words.
    #[test]
    fn a_tab_or_a_line_break_in_it_is_a_space() {
        let heading = Heading::new("title", HeadingLevel::H2, "Checkout\tretries\n once");
        assert_eq!(heading.text, "Checkout retries once");
    }

    /// One rank down for inner headings, stopping at 6.
    #[test]
    fn steps_one_rank_down_stopping_at_six() {
        let below: Vec<usize> = LEVELS.iter().map(|level| level.below().rank()).collect();
        assert_eq!(below, [2, 3, 4, 5, 6, 6]);
    }

    /// As the web's `tabIndex={-1}` with a ref: focus lands on it where it is sent, and Tab never stops there.
    #[test]
    fn it_takes_focus_where_it_is_sent_and_is_no_stop_of_tabs() {
        let mut app = app();
        let kept = std::rc::Rc::new(std::cell::RefCell::new(None));
        let keep = kept.clone();
        let cx = open(&mut app, move |window, cx| {
            let focus = focus_handle(&"title-focus".into(), window, cx);
            *keep.borrow_mut() = Some(focus.clone());
            Heading::new("title", HeadingLevel::H2, "Agents")
                .focus(&focus)
                .into_any_element()
        });
        let focus = kept.borrow().clone().unwrap();
        keys("tab", cx);
        assert!(!cx.update(|window, _| focus.is_focused(window)));
        cx.update(|window, cx| focus.focus(window, cx));
        frame(cx);
        assert!(cx.update(|window, _| focus.is_focused(window)));
        // Still the heading it was, for a screen reader to say.
        assert!(
            nodes(cx)
                .iter()
                .any(|node| node.node.role() == accesskit::Role::Heading)
        );
    }
}

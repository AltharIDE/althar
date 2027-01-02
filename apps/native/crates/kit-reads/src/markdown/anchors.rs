//! A link to a heading of the file it is in (`[Setup](#get-started)`), which brings the heading into view.
//!
//! The web asks the page for the heading and has it `scrollIntoView`. Here each heading notes, as it is drawn, where it
//! stands and what it is seen through, and the link turns the wheel over itself by the way between the two: whatever
//! scrolls the file scrolls it, and stops at its end, with no host to tell the text what that is.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, Window, point, px,
};

/// GitHub's name for a heading, as a link on its page names it: `## Get started` is `#get-started`.
pub fn slug(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .filter(|letter| {
            letter.is_alphanumeric() || letter.is_whitespace() || matches!(letter, '_' | '-')
        })
        .map(|letter| match letter.is_whitespace() {
            true => '-',
            false => letter,
        })
        .collect()
}

struct Stands {
    slug: String,
    bounds: Bounds<Pixels>,
    /// What it is seen through: the box that scrolls it, in the window.
    through: Bounds<Pixels>,
}

/// The headings of a text, where each was last drawn, in its order.
#[derive(Clone, Default)]
pub struct Anchors(Rc<RefCell<Vec<Stands>>>);

impl Anchors {
    /// The text is drawn anew.
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// `heading`, of `words`, noting where it stands as it is drawn.
    pub fn stand(&self, words: &str, heading: impl IntoElement) -> Heading {
        Heading {
            anchors: self.clone(),
            slug: slug(words),
            child: heading.into_any_element(),
        }
    }

    /// Brings the first heading `wanted` names to the top of what scrolls it, from a link pressed at `from`.
    pub fn bring(&self, wanted: &str, from: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let wanted = wanted.to_lowercase();
        let by = (self.0.borrow().iter())
            .find(|stands| stands.slug == wanted)
            .map(|stands| stands.through.top() - stands.bounds.top());
        let Some(by) = by.filter(|by| *by != px(0.)) else {
            return;
        };
        // Once the press is over: what it is part of is still being told of it.
        window.defer(cx, move |window, cx| {
            let scrolled = ScrollEvent {
                position: from,
                delta: ScrollDelta::Pixels(point(px(0.), by)),
                ..Default::default()
            };
            window.dispatch_event(PlatformInput::Scroll(scrolled), cx);
        });
    }
}

pub struct Heading {
    anchors: Anchors,
    slug: String,
    child: AnyElement,
}

impl Element for Heading {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.anchors.0.borrow_mut().push(Stands {
            slug: std::mem::take(&mut self.slug),
            bounds,
            through: window.content_mask().bounds,
        });
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        InteractiveElement as _, Modifiers, ParentElement as _, ScrollHandle,
        StatefulInteractiveElement as _, Styled as _, VisualTestContext, accesskit::Role, div,
    };

    use super::*;
    use crate::{
        harness::{app, frame, nodes, open},
        markdown::{Markdown, MarkdownFile},
    };

    #[test]
    fn names_a_heading_as_github_does() {
        assert_eq!(slug(" Get started "), "get-started");
        assert_eq!(slug("What’s new, in 2.0?"), "whats-new-in-20");
        assert_eq!(slug("snake_case & Größe"), "snake_case--größe");
    }

    const FILE: &str = "[To the end](#the-%65nd) and [Setup](#get-started) and [nowhere](#gone)";

    /// A file 200px tall that scrolls, `gap` paragraphs above each heading, and how far down it is.
    fn drawn(app: &mut gpui_kit::TestAppContext) -> (&mut VisualTestContext, ScrollHandle) {
        let gap = "\n\nWords.".repeat(20);
        let source = format!("{FILE}{gap}\n\n## Get *started*{gap}\n\n## the end");
        let scroll = ScrollHandle::new();
        let held = scroll.clone();
        let cx = open(app, move |_, _| {
            div()
                .id("page")
                .w(px(400.))
                .h(px(200.))
                .overflow_y_scroll()
                .track_scroll(&held)
                .child(Markdown::new("file", source.clone()).file(MarkdownFile {
                    ..MarkdownFile::default()
                }))
                .into_any_element()
        });
        (cx, scroll)
    }

    fn press(name: &str, cx: &mut VisualTestContext) {
        let at = nodes(cx)
            .into_iter()
            .find(|node| {
                node.node.role() == Role::Link && node.node.label().unwrap_or_default() == name
            })
            .expect("the link")
            .bounds
            .center();
        cx.simulate_click(at, Modifiers::default());
        frame(cx);
    }

    fn top_of(name: &str, cx: &mut VisualTestContext) -> f32 {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.label().unwrap_or_default() == name)
            .map(|node| f32::from(node.bounds.top()))
            .expect("the heading")
    }

    #[test]
    fn a_link_brings_the_heading_it_names_to_the_top() {
        let mut app = app();
        let (cx, scroll) = drawn(&mut app);
        assert!(top_of("Get started", cx) > 200.);
        press("Setup", cx);
        assert!(scroll.offset().y < px(0.));
        let top = top_of("Get started", cx);
        assert!((top - f32::from(scroll.bounds().top())).abs() < 1., "{top}");
    }

    #[test]
    fn it_stops_at_the_end_and_goes_nowhere_for_a_heading_that_is_not_there() {
        let mut app = app();
        let (cx, scroll) = drawn(&mut app);
        press("nowhere", cx);
        assert_eq!(scroll.offset().y, px(0.));
        // Its address is written as addresses are, `%65` for an `e`.
        press("To the end", cx);
        assert_eq!(scroll.offset().y, -scroll.max_offset().y);
        assert!(top_of("the end", cx) < 200.);
    }
}

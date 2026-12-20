//! Storybook's frame, as the kit's preview sets it up (`packages/ui/.storybook/preview.tsx`): the page background
//! (`--n-2`) over the whole viewport, the story laid out as its `layout` says, inside the decorator's `.ch-root`, whose
//! type everything inherits.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    ActiveTheme,
    text::{ROOT_TRACKING, Tracks, Typed},
    theme::colour,
};
use gpui_kit::{
    AnyElement, App, Bounds, Context, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, ParentElement, Pixels, Render, Styled, Window, div, px,
};

use crate::stories::{Frame, Layout, Story};

/// `.sb-main-padded` and `#storybook-root`'s padding when centred: `1rem`.
const PADDING: f32 = 16.;

/// The window's one view: a story in its frame.
pub struct StoryView {
    story: &'static Story,
    /// Where the story's root (the decorator's `.ch-root`) was laid out, in the last frame.
    root: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl StoryView {
    pub fn new(story: &'static Story, root: Rc<Cell<Option<Bounds<Pixels>>>>) -> StoryView {
        StoryView { story, root }
    }
}

impl Render for StoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let viewport = window.viewport_size();
        let padding = match self.story.layout {
            Layout::Padded | Layout::Centered => px(PADDING),
            Layout::Fullscreen => px(0.),
        };
        let frame = Frame {
            width: viewport.width - padding * 2.,
        };
        let story = (self.story.render)(&frame, window, cx);
        // The decorator: `<div className="ch-root"><Story /></div>`.
        let ch_root = Measured {
            inner: div()
                .root_type(&theme)
                .child(story)
                .tracking(ROOT_TRACKING)
                .into_any_element(),
            bounds: self.root.clone(),
        };
        let page = div().size_full().bg(colour(theme.tokens.n_2));
        match self.story.layout {
            Layout::Padded => page.p(padding).child(ch_root),
            // `.sb-main-centered`: a flex column filling the frame, `#storybook-root` in its middle by `margin: auto`.
            Layout::Centered => page
                .flex()
                .items_center()
                .justify_center()
                .child(div().p(padding).child(ch_root)),
            Layout::Fullscreen => page.child(ch_root),
        }
    }
}

/// An element that keeps where it was laid out, for `case.json`'s `root`.
struct Measured {
    inner: AnyElement,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Element for Measured {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.inner.request_layout(window, cx), ())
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
        self.bounds.set(Some(bounds));
        self.inner.prepaint(window, cx);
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
        self.inner.paint(window, cx);
    }
}

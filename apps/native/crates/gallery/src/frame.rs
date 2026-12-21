//! Storybook's frame, as the kit's preview sets it up (`packages/ui/.storybook/preview.tsx`): the page background
//! (the `page` background global, `--n-2`) over the whole viewport, the story laid out as its `layout` says, inside the
//! preview's decorator's `.ch-root`, whose type everything inherits; the story's decorators around it, and what is
//! forced across the whole story (`parameters.pseudo` with no `[data-force]`) put around it all.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    ActiveTheme, forced,
    text::{Typed, inline::Inline},
    theme::colour,
};
use gpui_kit::{
    AnyElement, App, Bounds, Context, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, ParentElement, Pixels, Render, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::{
    data::Layout,
    tree::{CellForcer, Drawing, Node, Scope, html},
};

/// `.sb-main-padded` and `#storybook-root`'s padding when centred: `1rem`.
pub const PADDING: f32 = 16.;

/// How wide the frame lets a story laid out so be, in a viewport this wide.
pub fn frame_width(layout: Layout, viewport: Pixels) -> Pixels {
    match layout {
        Layout::Padded | Layout::Centered => viewport - px(PADDING) * 2.,
        Layout::Fullscreen => viewport,
    }
}

/// The window's one view: a story in its frame.
pub struct StoryView {
    drawing: Rc<Drawing>,
    layout: Layout,
    /// Where the story's top-level elements were laid out, together, in the last frame.
    root: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl StoryView {
    pub fn new(
        drawing: Rc<Drawing>,
        layout: Layout,
        root: Rc<Cell<Option<Bounds<Pixels>>>>,
    ) -> StoryView {
        StoryView {
            drawing,
            layout,
            root,
        }
    }
}

impl Render for StoryView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        let padding = match self.layout {
            Layout::Padded | Layout::Centered => px(PADDING),
            Layout::Fullscreen => px(0.),
        };
        // A frame forces states afresh, knowing how many parts the one before made.
        self.drawing.counts.borrow_mut().next_frame();
        self.root.set(None);
        let scope = Scope::root(self.drawing.clone());
        let story = Node::story(&scope);
        // Inline-level components alone in it lie in a line, as wide as they are.
        let inline = !story.is_empty()
            && story
                .iter()
                .all(|node| node.element().is_some_and(html::is_inline));
        let story = story.into_iter().map(|node| Measured {
            inner: node.into_any_element(),
            union: self.root.clone(),
        });
        // The decorator: `<div className="ch-root"><Story /></div>`.
        // Inline-level, they are atoms of a line on the root's strut, on its baseline as Chromium sets them.
        let ch_root = div().root_type(&theme);
        let ch_root = match inline {
            true => ch_root.child(story.fold(Inline::new(), |line, node| line.atom(node))),
            false => ch_root.children(story),
        };
        let rules = self.drawing.pseudo.for_cell(None);
        let ch_root: AnyElement = match rules.is_empty() {
            true => ch_root.into_any_element(),
            false => forced::scope(
                Rc::new(CellForcer::new(
                    "story".into(),
                    rules,
                    self.drawing.counts.clone(),
                )),
                ch_root,
            )
            .into_any_element(),
        };
        // First, so it hears the pointer before anything does, and stops it while a play has the page deaf to it.
        let page = div()
            .size_full()
            .bg(colour(theme.tokens.n_2))
            .child(crate::plays::deafness());
        match self.layout {
            Layout::Padded => page.p(padding).child(ch_root),
            // `.sb-main-centered`: a flex column filling the frame, `#storybook-root` in its middle by `margin: auto`.
            // Auto margins, not centring: a story taller or wider than the frame starts at its top and left, as
            // Chromium gives an auto margin no room where there is none.
            Layout::Centered => {
                let mut root = div().p(padding).child(ch_root);
                let margin = &mut root.style().margin;
                margin.top = Some(gpui_kit::Length::Auto);
                margin.bottom = Some(gpui_kit::Length::Auto);
                margin.left = Some(gpui_kit::Length::Auto);
                margin.right = Some(gpui_kit::Length::Auto);
                page.flex().flex_col().child(root)
            }
            Layout::Fullscreen => page.child(ch_root),
        }
    }
}

/// One of the story's top-level elements, adding where it was laid out to the story's root (`case.json`'s `root`:
/// the union of their border boxes).
struct Measured {
    inner: AnyElement,
    union: Rc<Cell<Option<Bounds<Pixels>>>>,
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
        self.union.set(Some(match self.union.get() {
            Some(union) => union.union(&bounds),
            None => bounds,
        }));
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

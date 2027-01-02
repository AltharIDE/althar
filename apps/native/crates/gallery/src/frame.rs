//! Storybook's frame, as the kit's preview sets it up (`packages/ui/.storybook/preview.tsx`): the page background
//! (the `page` background global, `--n-2`) over the whole viewport, the story laid out as its `layout` says, inside the
//! preview's decorator's `.ch-root`, whose type everything inherits; the story's decorators around it, and what is
//! forced across the whole story (`parameters.pseudo` with no `[data-force]`) put around it all.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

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

/// How long after the story's first frame the forced states apply at the soonest: the seventh frame, at 1/60 s
/// each. storybook-addon-pseudo-states rewrites the stylesheets when Storybook says the story is rendered, which it
/// says 100 ms after the story is drawn, or, where a finite animation still runs then (an open popover's entrance),
/// once every such animation has finished; what is forced is styled at the frame after.
const PSEUDO_AFTER: Duration = Duration::from_micros(116_666);
/// Storybook waits for animations no longer than this.
const PSEUDO_AT_LAST: Duration = Duration::from_secs(5);

thread_local! {
    /// How many frames the story's view itself asked for as it drew its last frame, its forced states still held.
    static HELD_ASKS: Cell<usize> = const { Cell::new(0) };
    /// Whether anything but the view, or a script's own motion, asked for the frame being drawn: an animation that
    /// still runs.
    static ANIMATING: Cell<bool> = const { Cell::new(false) };
    /// How far up the page is moved under the window ([`raise`]).
    static RAISED: Cell<Pixels> = const { Cell::new(px(0.)) };
    /// Whether the story's states are forced in the frame last drawn.
    static FORCES: Cell<bool> = const { Cell::new(false) };
}

/// Whether the story's states are forced by now: on the web, what is on the page has changed as they come on.
pub fn forces() -> bool {
    FORCES.get()
}

/// Moves the page up under the window by `by`, for a play to press what is past the window's foot, as user-event
/// presses an element wherever it is; back at 0.
pub fn raise(by: Pixels) {
    RAISED.set(by);
}

/// Whether the page is moved now, so nothing it draws is where it stands.
pub fn raised() -> bool {
    RAISED.get() != px(0.)
}

/// Told by whoever draws the story's frames, before each: how many things asked for it (`simulate_next_frame`). How
/// many of them are animations that end.
pub fn frame_asked(asked: usize) -> usize {
    let own = HELD_ASKS.replace(0) + althar_kit::observe::asked_by_script();
    let animations = asked.saturating_sub(own);
    ANIMATING.set(animations > 0);
    animations
}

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
    /// When its first frame was drawn, on the app's clock.
    opened: Option<Instant>,
    /// Whether its forced states apply by now.
    forced: bool,
    /// Since when nothing but the view asks for frames: what ran has ended.
    still: Option<Instant>,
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
            opened: None,
            forced: false,
            still: None,
        }
    }
}

impl Render for StoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        // storybook-addon-pseudo-states forces its states once Storybook says the story is rendered
        // (`PSEUDO_AFTER`): on the conformance's clock they are styled at the frame after 100 ms, or after the
        // animations running then have finished, and what they force eases in from there, as on the web.
        let now = cx.background_executor().now();
        let opened = *self.opened.get_or_insert(now);
        let open = now.duration_since(opened);
        // What is forced shows a frame after the one the last animation ended at, however often that one is drawn.
        let ended = match ANIMATING.get() {
            true => {
                self.still = None;
                false
            }
            false => now > *self.still.get_or_insert(now),
        };
        self.forced |= open >= PSEUDO_AFTER && (ended || open >= PSEUDO_AT_LAST);
        let held = !self.forced;
        self.drawing.pseudo.held.set(held);
        FORCES.set(!held && !self.drawing.pseudo.rules.is_empty());
        if held && !self.drawing.pseudo.rules.is_empty() {
            // All of the next, parts kept from the last one too: a row of a list drawn only as it changes isn't told that
            // it is forced, as it is of a real pointer.
            window.on_next_frame(|window, _| window.refresh());
            window.request_animation_frame();
            HELD_ASKS.set(2);
        }
        let padding = match self.layout {
            Layout::Padded | Layout::Centered => px(PADDING),
            Layout::Fullscreen => px(0.),
        };
        // A frame forces states afresh, knowing how many parts the one before made.
        {
            let mut counts = self.drawing.counts.borrow_mut();
            counts.next_frame();
            if !self.drawing.pseudo.rules.is_empty() {
                // The one before is this window's own: whoever draws it may begin no frame, as what takes its picture
                // doesn't, and another app's window may have its id.
                althar_kit::observe::begin_frame(window);
                counts.dom = althar_kit::observe::last_dom(window);
            }
        }
        self.root.set(None);
        let scope = Scope::root(self.drawing.clone());
        let story = Node::story(&scope);
        // The decorator: `<div className="ch-root"><Story /></div>`.
        // Inline-level components in it lie in a line, as wide as they are, between its blocks: atoms on the root's
        // strut, on its baseline as Chromium sets them.
        let mut held: Vec<AnyElement> = Vec::new();
        let mut line: Option<Inline> = None;
        for node in story {
            // A story's bare button too.
            let inline =
                (node.element()).is_some_and(|one| inline_root(one) || &*one.name == "button");
            let node = Measured {
                inner: node.into_any_element(),
                union: self.root.clone(),
            };
            match inline {
                true => line = Some(line.take().unwrap_or_default().atom(node)),
                false => {
                    held.extend(line.take().map(IntoElement::into_any_element));
                    held.push(node.into_any_element());
                }
            }
        }
        held.extend(line.map(IntoElement::into_any_element));
        let ch_root = div().root_type(&theme).children(held);
        let rules = self.drawing.pseudo.for_cell(None);
        let ch_root: AnyElement = match rules.is_empty() {
            true => ch_root.into_any_element(),
            false => forced::scope(
                Rc::new(
                    CellForcer::new("story".into(), rules, self.drawing.counts.clone())
                        .held(self.drawing.pseudo.held.get()),
                ),
                ch_root,
            )
            .into_any_element(),
        };
        // First, so it hears the pointer before anything does, and stops it while a play has the page deaf to it.
        let page = div()
            .size_full()
            .bg(colour(theme.tokens.n_2))
            .child(crate::plays::deafness())
            .when(raised(), |page| page.relative().top(-RAISED.get()));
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

/// Whether what a story draws at its root is inline-level: a kit component whose root is, or the story's own
/// component that renders only one (`Kept`, a switch that keeps what it is turned to).
fn inline_root(element: &crate::data::Element) -> bool {
    match &element.kind {
        crate::data::ElementKind::Local(Some(crate::data::Value::Element(renders))) => {
            html::is_inline(renders)
        }
        // A bare `<button>` of a story's own.
        _ => html::is_inline(element) || element.is_html() && &*element.name == "button",
    }
}

/// Has the renderer draw this frame too, where `GPUI_CHECK_KEPT_FRAME` asks it to hold what it draws over the frame before
/// to the frame drawn whole (vendor/README.md, 184): a story draws a picture of its last alone.
pub fn check_kept(window: &mut gpui_kit::Window) {
    static CHECKS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *CHECKS.get_or_init(|| std::env::var_os("GPUI_CHECK_KEPT_FRAME").is_some()) {
        // The window that reads a story has nothing to draw with.
        let _ = window.render_to_image();
    }
}

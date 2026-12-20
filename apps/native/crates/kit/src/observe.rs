//! What the conformance gallery reads of a frame (apps/native/conformance/README.md) beside the accessibility tree a
//! screen reader gets: each line of words [`Text`] painted, and for each part with a role, the box it was laid out in
//! and its node, keyed by the node's id in that tree.
//!
//! The gallery reads the tree itself from GPUI (`Window::debug_a11y_tree_json`), which leaves out what it can't print:
//! a node's box, and the states GPUI's divs can't set but a part of its own may write (disabled, required, invalid,
//! busy, modal, live, has-popup, current). Those the gallery takes from this record of the same node, found by its id.
//!
//! A part with a role calls [`Observe::observe`] last, which also registers it with gpui-base's `.test_support()`, so
//! gpui-kit's test queries and its driver find it too.
//!
//! Everything here records only with the `test-support` feature; without it `.observe()` is the element itself.
//!
//! [`Text`]: crate::text::Text

#[cfg(feature = "test-support")]
pub use recording::*;

use gpui_kit::{Bounds, Hsla, Pixels, Window, base::TestSupportExt};

/// What `.observe()` makes of an element: itself, unless the gallery is reading.
#[cfg(feature = "test-support")]
pub type ObservedPart<E> = recording::Observed<gpui_kit::base::ObservedElement<E>>;
#[cfg(not(feature = "test-support"))]
pub type ObservedPart<E> = gpui_kit::base::ObservedElement<E>;

/// Marks a part with a role for the gallery and for gpui-kit's tests: call it last, on an element with an id.
pub trait Observe: TestSupportExt {
    fn observe(self) -> ObservedPart<Self> {
        #[cfg(feature = "test-support")]
        {
            recording::Observed {
                inner: self.test_support(),
            }
        }
        #[cfg(not(feature = "test-support"))]
        {
            self.test_support()
        }
    }
}

impl<E: TestSupportExt> Observe for E {}

/// Records a line of words [`Text`] painted: its words, its line box (as wide as the words are drawn, as tall as the
/// line), the font's ascent and descent, and its ink. Nothing without `test-support`.
///
/// [`Text`]: crate::text::Text
pub(crate) fn record_line(
    words: &str,
    bounds: Bounds<Pixels>,
    ascent: Pixels,
    descent: Pixels,
    color: Hsla,
    window: &Window,
) {
    #[cfg(feature = "test-support")]
    recording::record_line(words, bounds, ascent, descent, color, window);
    #[cfg(not(feature = "test-support"))]
    let _ = (words, bounds, ascent, descent, color, window);
}

#[cfg(feature = "test-support")]
mod recording {
    use std::{
        cell::RefCell,
        collections::HashMap,
        hash::{Hash, Hasher},
    };

    use gpui_kit::{
        App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId, LayoutId,
        Pixels, Window, accesskit, px,
    };

    /// A part's accessibility node, as GPUI builds it for a screen reader, and where it was painted.
    #[derive(Clone, Debug)]
    pub struct Node {
        /// The node's id in the window's AccessKit tree, as `debug_a11y_tree_json` writes it (`accesskit_id`).
        pub id: u64,
        /// The ids of the identified elements it sits in, and its own last: how deep it is, and in what.
        pub path: Vec<ElementId>,
        pub node: accesskit::Node,
        /// Its border box, in the window's logical pixels.
        pub bounds: Bounds<Pixels>,
        /// Whether any of it shows inside the window and its clip.
        pub visible: bool,
    }

    /// One laid-out line of words, as it was painted.
    #[derive(Clone, Debug)]
    pub struct Line {
        /// The line's words, without the spaces a wrap leaves at its end.
        pub text: String,
        /// The line's box: as wide as its words are drawn, letter-spacing included, and as tall as the line height,
        /// in the window's logical pixels.
        pub bounds: Bounds<Pixels>,
        /// The font's ascent and descent at this size: the glyphs' box sits centred in the line box, this tall.
        pub ascent: Pixels,
        pub descent: Pixels,
        /// The words' ink, as their style gives it.
        pub color: Hsla,
        /// Whether any of it shows inside the window and its clip.
        pub visible: bool,
    }

    #[derive(Default)]
    struct Frame {
        nodes: Vec<Node>,
        lines: Vec<Line>,
    }

    thread_local! {
        static FRAMES: RefCell<HashMap<u64, Frame>> = RefCell::new(HashMap::new());
    }

    fn key(window: &Window) -> u64 {
        window.window_handle().window_id().as_u64()
    }

    /// Forgets what the window drew before: call it before the frame to read.
    pub fn begin_frame(window: &Window) {
        FRAMES.with(|frames| frames.borrow_mut().remove(&key(window)));
    }

    /// The nodes the window painted since [`begin_frame`], in the order they were painted: the tree's order, parents
    /// first.
    pub fn nodes(window: &Window) -> Vec<Node> {
        FRAMES.with(|frames| {
            frames
                .borrow()
                .get(&key(window))
                .map(|frame| frame.nodes.clone())
                .unwrap_or_default()
        })
    }

    /// The lines of words the window painted since [`begin_frame`], in the order they were painted.
    pub fn lines(window: &Window) -> Vec<Line> {
        FRAMES.with(|frames| {
            frames
                .borrow()
                .get(&key(window))
                .map(|frame| frame.lines.clone())
                .unwrap_or_default()
        })
    }

    /// The id GPUI gives the element's node in the AccessKit tree: its path's hash, which is all a `GlobalElementId`
    /// hashes (gpui's `GlobalElementId::accesskit_node_id`, which is the crate's own).
    fn node_id(id: &GlobalElementId) -> u64 {
        struct Taken(u64);
        impl Hasher for Taken {
            fn write(&mut self, _: &[u8]) {
                unreachable!("a GlobalElementId hashes as its path's hash alone")
            }
            fn write_u64(&mut self, hash: u64) {
                self.0 = hash;
            }
            fn finish(&self) -> u64 {
                self.0
            }
        }
        let mut taken = Taken(0);
        id.hash(&mut taken);
        taken.0
    }

    fn shows(bounds: Bounds<Pixels>, window: &Window) -> bool {
        let clipped = bounds
            .intersect(&window.content_mask().bounds)
            .intersect(&Bounds::new(Default::default(), window.viewport_size()));
        clipped.size.width > px(0.) && clipped.size.height > px(0.)
    }

    pub(super) fn record_line(
        words: &str,
        bounds: Bounds<Pixels>,
        ascent: Pixels,
        descent: Pixels,
        color: Hsla,
        window: &Window,
    ) {
        if words.is_empty() {
            return;
        }
        let line = Line {
            text: words.to_owned(),
            bounds,
            ascent,
            descent,
            color,
            visible: shows(bounds, window),
        };
        FRAMES.with(|frames| {
            frames
                .borrow_mut()
                .entry(key(window))
                .or_default()
                .lines
                .push(line)
        });
    }

    /// A part as the gallery reads it: everything goes to the part, and its node is recorded as it is laid out.
    pub struct Observed<E> {
        pub(super) inner: E,
    }

    impl<E: Element> Element for Observed<E> {
        type RequestLayoutState = E::RequestLayoutState;
        /// The inner part's, and which of the frame's nodes is this part's.
        type PrepaintState = (E::PrepaintState, Option<usize>);

        fn id(&self) -> Option<ElementId> {
            self.inner.id()
        }

        fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
            self.inner.source_location()
        }

        fn request_layout(
            &mut self,
            id: Option<&GlobalElementId>,
            inspector: Option<&InspectorElementId>,
            window: &mut Window,
            cx: &mut App,
        ) -> (LayoutId, Self::RequestLayoutState) {
            self.inner.request_layout(id, inspector, window, cx)
        }

        fn prepaint(
            &mut self,
            id: Option<&GlobalElementId>,
            inspector: Option<&InspectorElementId>,
            bounds: Bounds<Pixels>,
            layout: &mut Self::RequestLayoutState,
            window: &mut Window,
            cx: &mut App,
        ) -> Self::PrepaintState {
            // Recorded before the part's children prepaint, so a parent comes before what it holds.
            let index = match (id, self.inner.a11y_role()) {
                (Some(id), Some(role)) => {
                    let mut node = accesskit::Node::new(role);
                    self.inner.write_a11y_info(&mut node);
                    let path = id.to_vec();
                    FRAMES.with(|frames| {
                        let mut frames = frames.borrow_mut();
                        let frame = frames.entry(key(window)).or_default();
                        frame.nodes.push(Node {
                            id: node_id(id),
                            path,
                            node,
                            bounds,
                            visible: false,
                        });
                        Some(frame.nodes.len() - 1)
                    })
                }
                _ => None,
            };
            (
                self.inner
                    .prepaint(id, inspector, bounds, layout, window, cx),
                index,
            )
        }

        fn paint(
            &mut self,
            id: Option<&GlobalElementId>,
            inspector: Option<&InspectorElementId>,
            bounds: Bounds<Pixels>,
            layout: &mut Self::RequestLayoutState,
            prepaint: &mut Self::PrepaintState,
            window: &mut Window,
            cx: &mut App,
        ) {
            if let Some(index) = prepaint.1 {
                let visible = shows(bounds, window);
                FRAMES.with(|frames| {
                    if let Some(node) = frames
                        .borrow_mut()
                        .get_mut(&key(window))
                        .and_then(|f| f.nodes.get_mut(index))
                    {
                        node.visible = visible;
                    }
                });
            }
            self.inner
                .paint(id, inspector, bounds, layout, &mut prepaint.0, window, cx);
        }

        fn a11y_role(&self) -> Option<gpui_kit::Role> {
            self.inner.a11y_role()
        }

        fn write_a11y_info(&self, node: &mut accesskit::Node) {
            self.inner.write_a11y_info(node);
        }

        fn a11y_synthetic_children(
            &mut self,
            prepaint: &mut Self::PrepaintState,
            builder: &mut gpui_kit::A11ySubtreeBuilder,
        ) {
            self.inner.a11y_synthetic_children(&mut prepaint.0, builder);
        }
    }
}

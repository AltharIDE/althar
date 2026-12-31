use crate::{
    AbsoluteLength, App, Bounds, DefiniteLength, Edges, GridTemplate, Length, PathHash, Pixels,
    Point, Size, Style, Window, size,
    util::{
        border_width_to_device_pixel, ceil_to_layout_unit, round_to_device_pixel, to_layout_unit,
    },
};
use gpui_util::collections::{FxHashMap, FxHashSet};
use slotmap::{DefaultKey, KeyData, SecondaryMap};
use smallvec::SmallVec;
use std::{any::Any, fmt::Debug, ops::Range};
use taffy::{
    TaffyTree, TraversePartialTree as _,
    geometry::{Point as TaffyPoint, Rect as TaffyRect, Size as TaffySize},
    prelude::{max_content, min_content},
    style::AvailableSpace as TaffyAvailableSpace,
    tree::NodeId,
};

#[cfg(feature = "stacker")]
type StackSafe<T> = stacksafe::StackSafe<T>;
#[cfg(not(feature = "stacker"))]
type StackSafe<T> = T;

type NodeContext = StackSafe<Box<dyn Measure>>;

/// Lets a node hold any [`KeyedMeasure`] in a single allocation.
trait Measure: Any {
    /// `final_layout` is false when Taffy is only probing the node's size.
    fn measure(
        &mut self,
        known_dimensions: Size<Option<Pixels>>,
        available_space: Size<AvailableSpace>,
        final_layout: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Size<Pixels>;
}

/// Replaces `previous` in place when it already holds a `KeyedMeasure<K, F>`, returning
/// whether `reuse` said its cached sizes still apply. Returns `Err((key, measure))` when
/// the node held a measure of a different type and needs a fresh allocation.
///
/// Unlike the rest of a layout request, this reads the node's context, which with the
/// `stacker` feature may only be done from a stack-safe function.
#[cfg_attr(feature = "stacker", stacksafe::stacksafe)]
fn replace_measure_in_place<K, F>(
    previous: &mut NodeContext,
    mut key: K,
    reuse: fn(&mut K, &mut K) -> bool,
    measure: F,
) -> Result<bool, (K, F)>
where
    K: 'static,
    F: FnMut(
            &K,
            Size<Option<Pixels>>,
            Size<AvailableSpace>,
            bool,
            &mut Window,
            &mut App,
        ) -> Size<Pixels>
        + 'static,
{
    let previous: &mut Box<dyn Measure> = previous;
    let Some(previous) = (&mut **previous as &mut dyn Any).downcast_mut::<KeyedMeasure<K, F>>()
    else {
        return Err((key, measure));
    };
    let reused = reuse(&mut key, &mut previous.key);
    previous.key = key;
    previous.measure = measure;
    Ok(reused)
}

fn box_measure<K, F>(key: K, measure: F) -> NodeContext
where
    K: 'static,
    F: FnMut(
            &K,
            Size<Option<Pixels>>,
            Size<AvailableSpace>,
            bool,
            &mut Window,
            &mut App,
        ) -> Size<Pixels>
        + 'static,
{
    let measure: Box<dyn Measure> = Box::new(KeyedMeasure { key, measure });
    #[cfg(feature = "stacker")]
    let measure = StackSafe::new(measure);
    measure
}

/// A measure function and the key describing what its measured size depends on.
struct KeyedMeasure<K, F> {
    key: K,
    measure: F,
}

impl<K, F> Measure for KeyedMeasure<K, F>
where
    K: 'static,
    F: FnMut(
            &K,
            Size<Option<Pixels>>,
            Size<AvailableSpace>,
            bool,
            &mut Window,
            &mut App,
        ) -> Size<Pixels>
        + 'static,
{
    fn measure(
        &mut self,
        known_dimensions: Size<Option<Pixels>>,
        available_space: Size<AvailableSpace>,
        final_layout: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Size<Pixels> {
        (self.measure)(
            &self.key,
            known_dimensions,
            available_space,
            final_layout,
            window,
            cx,
        )
    }
}

pub struct TaffyLayoutEngine {
    taffy: TaffyTree,
    /// Kept outside of Taffy, whose context map hashes every access and marks a node dirty
    /// whenever its context is replaced.
    contexts: SecondaryMap<DefaultKey, NodeContext>,
    /// Keeps layout nodes alive from one frame to the next, so Taffy's layout cache can
    /// skip subtrees whose styles and children didn't change.
    cache: LayoutCache,
    absolute_layout_bounds: FxHashMap<LayoutId, Bounds<Pixels>>,
    /// Unrounded absolute border-box top-left per-node coordinate in device pixels.
    absolute_outer_origins: FxHashMap<LayoutId, Point<f32>>,
    computed_layouts: FxHashSet<LayoutId>,
    layout_bounds_scratch_space: Vec<LayoutId>,
    /// The nodes requested this frame, each with the path it was requested under, in request order.
    pub(crate) claims: Vec<crate::kept::LayoutClaim>,
}

/// Layout nodes requested by elements under one element ID path, in request order.
///
/// Elements without IDs are distinguished only by their order within the nearest ancestor
/// with one. Which node a request reuses only affects how much of Taffy's cache survives:
/// a reused node's style, children and measure function are always brought up to date.
#[derive(Default)]
struct LayoutScope {
    /// How many of `nodes` were requested this frame.
    requested: usize,
    nodes: SmallVec<[NodeId; 4]>,
}

struct CachedNode {
    /// What the node's Taffy style was converted from, compared before converting again.
    style: LayoutStyle,
    /// The last frame the node was requested in.
    frame: u64,
    /// Whether `stretch_auto_size_to_fill` changed the Taffy style since it was converted.
    stretched: bool,
}

#[derive(Default)]
struct LayoutCache {
    scopes: FxHashMap<PathHash, LayoutScope>,
    nodes: SecondaryMap<DefaultKey, CachedNode>,
    /// Nodes no element requested last frame, detached from the tree. A request that
    /// misses reuses one before allocating, and those still unused at the end of this
    /// frame are removed.
    free_nodes: Vec<NodeId>,
    frame: u64,
    /// Scale factor Taffy's cached device-pixel styles and measurements were computed at.
    scale_factor: Option<f32>,
}

fn node_key(id: NodeId) -> DefaultKey {
    KeyData::from_ffi(id.into()).into()
}

const EXPECT_MESSAGE: &str = "we should avoid taffy layout errors by construction if possible";

/// Where a node stands in the tree: in what, and between which.
pub(crate) struct Stood {
    parent: NodeId,
    before: Vec<NodeId>,
    after: Vec<NodeId>,
}

impl TaffyLayoutEngine {
    pub fn new() -> Self {
        let mut taffy = TaffyTree::new();
        taffy.disable_rounding();
        TaffyLayoutEngine {
            taffy,
            contexts: SecondaryMap::new(),
            cache: LayoutCache::default(),
            absolute_layout_bounds: FxHashMap::default(),
            absolute_outer_origins: FxHashMap::default(),
            computed_layouts: FxHashSet::default(),
            layout_bounds_scratch_space: Vec::new(),
            claims: Vec::new(),
        }
    }

    /// Drops every layout node kept from earlier frames, so the next frame builds its
    /// tree from scratch.
    pub(crate) fn clear_layout_cache(&mut self) {
        self.taffy.clear();
        self.contexts.clear();
        self.cache = LayoutCache::default();
        self.absolute_layout_bounds.clear();
        self.absolute_outer_origins.clear();
        self.computed_layouts.clear();
        self.claims.clear();
    }

    /// Clears the layout cache when the window's scale factor changes. Taffy stores styles
    /// and measured leaf sizes in device pixels, so none of the cached layouts apply at a
    /// different scale factor.
    pub(crate) fn clear_if_scale_factor_changed(&mut self, scale_factor: f32) {
        if self
            .cache
            .scale_factor
            .is_some_and(|previous| previous != scale_factor)
        {
            self.clear_layout_cache();
        }
        self.cache.scale_factor = Some(scale_factor);
    }

    /// Whether a node that was let go of still stands in another.
    #[cfg(test)]
    pub(crate) fn has_lost_nodes(&self) -> bool {
        let mut free = self.cache.free_nodes.iter();
        free.any(|&id| self.taffy.parent(id).is_some())
    }

    #[cfg(test)]
    pub(crate) fn node_count(&self) -> usize {
        self.taffy.total_node_count()
    }

    /// Ends the frame: nodes that weren't requested during it are evicted.
    pub fn clear(&mut self) {
        self.cache
            .evict_unrequested(&mut self.taffy, &mut self.contexts);
        self.absolute_layout_bounds.clear();
        self.absolute_outer_origins.clear();
        self.computed_layouts.clear();
        self.claims.clear();
    }

    pub fn request_layout(
        &mut self,
        scope: PathHash,
        style: &Style,
        rem_size: Pixels,
        scale_factor: f32,
        children: &[LayoutId],
    ) -> LayoutId {
        let id = self.acquire_node(scope, style, rem_size, scale_factor, children);
        if self.contexts.remove(node_key(id)).is_some() {
            self.taffy.mark_dirty(id).expect(EXPECT_MESSAGE);
        }
        id.into()
    }

    /// See [`Window::request_keyed_measure`].
    pub(crate) fn request_keyed_measure<K, F>(
        &mut self,
        scope: PathHash,
        style: &Style,
        rem_size: Pixels,
        scale_factor: f32,
        key: K,
        reuse: fn(&mut K, &mut K) -> bool,
        measure: F,
    ) -> LayoutId
    where
        K: 'static,
        F: FnMut(
                &K,
                Size<Option<Pixels>>,
                Size<AvailableSpace>,
                bool,
                &mut Window,
                &mut App,
            ) -> Size<Pixels>
            + 'static,
    {
        let id = self.acquire_node(scope, style, rem_size, scale_factor, &[]);
        let key_id = node_key(id);
        // A measure that measures the same as the node's previous one keeps the sizes
        // Taffy cached from it; any other must invalidate them. Updating a same-type
        // context in place avoids allocating and freeing a Box on steady-state frames.
        let reused = if let Some(previous) = self.contexts.get_mut(key_id) {
            match replace_measure_in_place(previous, key, reuse, measure) {
                Ok(reused) => reused,
                Err((key, measure)) => {
                    *previous = box_measure(key, measure);
                    false
                }
            }
        } else {
            self.contexts.insert(key_id, box_measure(key, measure));
            false
        };
        if !reused {
            self.taffy.mark_dirty(id).expect(EXPECT_MESSAGE);
        }
        id.into()
    }

    /// Keeps nodes requested in the last frame as they were laid out in it, as though each were requested again: false,
    /// with nothing kept, where one isn't there any more.
    pub(crate) fn keep(&mut self, claims: &[crate::kept::LayoutClaim]) -> bool {
        let cache = &mut self.cache;
        for (at, (scope, id)) in claims.iter().enumerate() {
            let kept = (cache.scopes.get_mut(scope)).is_some_and(|scope| {
                let there = scope.nodes.get(scope.requested) == Some(&id.0);
                scope.requested += usize::from(there);
                there
            });
            if !kept {
                for (scope, _) in &claims[..at] {
                    if let Some(scope) = cache.scopes.get_mut(scope) {
                        scope.requested -= 1;
                    }
                }
                return false;
            }
        }
        for (_, id) in claims {
            cache.nodes[node_key(id.0)].frame = cache.frame;
        }
        true
    }

    /// Lets go of nodes kept this frame ([`Self::keep`]), to be requested again in it.
    pub(crate) fn let_go(&mut self, claims: &[crate::kept::LayoutClaim]) {
        let cache = &mut self.cache;
        for (scope, id) in claims {
            if let Some(scope) = cache.scopes.get_mut(scope) {
                scope.requested = scope.requested.saturating_sub(1);
            }
            if let Some(node) = cache.nodes.get_mut(node_key(id.0)) {
                node.frame = cache.frame.wrapping_sub(1);
            }
        }
    }

    /// What `id` is in that is in nothing itself.
    pub(crate) fn top_of(&self, id: LayoutId) -> LayoutId {
        let mut top = id.0;
        while let Some(parent) = self.taffy.parent(top) {
            top = parent;
        }
        top.into()
    }

    /// Where `top` and each node in it is laid out, `but` for what is in that one.
    pub(crate) fn shapes_around(&self, top: LayoutId, but: LayoutId) -> Vec<[f32; 4]> {
        let mut shapes = Vec::new();
        let mut stack = vec![top];
        while let Some(id) = stack.pop() {
            shapes.push(self.shape_of(id));
            if id != but {
                stack.extend(self.taffy.child_ids(id.0).map(LayoutId::from));
            }
        }
        shapes
    }

    /// Where `id` was last laid out in what it is in, and the room it takes.
    pub(crate) fn shape_of(&self, id: LayoutId) -> [f32; 4] {
        self.taffy.layout(id.0).map_or([f32::NAN; 4], |layout| {
            [
                layout.location.x,
                layout.location.y,
                layout.size.width,
                layout.size.height,
            ]
        })
    }

    /// What `id` was laid out with, for [`Self::lay_out_in_place`]: read before its nodes are asked for again.
    pub(crate) fn laid_out_with(&self, id: LayoutId) -> Option<taffy::LayoutInput> {
        self.taffy.last_input(id.0)
    }

    /// Lays out `now` where `was` was laid out this frame, with what `was` was, `input`: its nodes are most often the same,
    /// asked for again. What is around it stays as it is laid out, and so does the room `now` has in it: the room it takes
    /// now, where it was laid out again.
    pub(crate) fn lay_out_in_place(
        &mut self,
        was: LayoutId,
        now: LayoutId,
        stood: Option<Stood>,
        input: Option<taffy::LayoutInput>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<[f32; 2]> {
        if was != now {
            self.put_in_place(stood, now);
            self.taffy.take_layout_of(now.0, was.0);
        }
        self.forget_bounds_under(now);
        if let Some(input) = input
            && self.taffy.dirty(now.0).expect(EXPECT_MESSAGE)
        {
            let scale_factor = window.scale_factor();
            let contexts = &mut self.contexts;
            let laid = self
                .taffy
                .layout_again_with_measure(now.0, input, |input, id, _, style| {
                    lay_out_leaf(contexts, input, id, style, scale_factor, window, cx)
                });
            return Some([laid.size.width, laid.size.height]);
        }
        None
    }

    /// Where `id` stands, for [`Self::put_in_place`]: read before its nodes are asked for again, as what then holds other
    /// things can have its root's node for one of them.
    pub(crate) fn stood(&self, id: LayoutId) -> Option<Stood> {
        let parent = self.taffy.parent(id.0)?;
        let mut children = self.taffy.child_ids(parent);
        let before = children.by_ref().take_while(|child| *child != id.0).collect();
        Some(Stood {
            parent,
            before,
            after: children.collect(),
        })
    }

    /// Has `now` stand where what it is in place of `stood`.
    pub(crate) fn put_in_place(&mut self, stood: Option<Stood>, now: LayoutId) {
        if let Some(stood) = stood {
            let children: Vec<NodeId> = (stood.before.into_iter())
                .chain([now.0])
                .chain(stood.after)
                .collect();
            self.taffy
                .set_children(stood.parent, &children)
                .expect(EXPECT_MESSAGE);
        }
    }

    /// Has the bounds of `id`, and of what is in it, worked out again.
    fn forget_bounds_under(&mut self, id: LayoutId) {
        let stack = &mut self.layout_bounds_scratch_space;
        stack.push(id);
        while let Some(id) = stack.pop() {
            self.absolute_layout_bounds.remove(&id);
            self.absolute_outer_origins.remove(&id);
            stack.extend(self.taffy.child_ids(id.into()).map(LayoutId::from));
        }
    }

    fn acquire_node(
        &mut self,
        scope: PathHash,
        style: &Style,
        rem_size: Pixels,
        scale_factor: f32,
        children: &[LayoutId],
    ) -> NodeId {
        // This is safe because LayoutId is repr(transparent) to taffy::tree::NodeId.
        let children = LayoutId::to_taffy_slice(children);
        let taffy = &mut self.taffy;
        let cache = &mut self.cache;

        let frame = cache.frame;
        let path = scope;
        let scope = cache.scopes.entry(scope).or_default();
        let ordinal = scope.requested;
        scope.requested += 1;
        let id = if let Some(&id) = scope.nodes.get(ordinal) {
            let node = &mut cache.nodes[node_key(id)];
            debug_assert_ne!(
                node.frame, frame,
                "layout node requested twice in one frame"
            );
            if node.stretched || !node.style.matches(style, rem_size, scale_factor) {
                node.style = LayoutStyle::new(style, rem_size, scale_factor);
                node.stretched = false;
                let taffy_style = node.style.to_taffy();
                if taffy.style(id).expect(EXPECT_MESSAGE) != &taffy_style {
                    taffy.set_style(id, taffy_style).expect(EXPECT_MESSAGE);
                }
            }
            if !taffy.child_ids(id).eq(children.iter().copied()) {
                taffy.set_children(id, children).expect(EXPECT_MESSAGE);
            }
            id
        } else {
            let style = LayoutStyle::new(style, rem_size, scale_factor);
            let taffy_style = style.to_taffy();
            let id = if let Some(id) = cache.free_nodes.pop() {
                taffy.set_style(id, taffy_style).expect(EXPECT_MESSAGE);
                let node = &mut cache.nodes[node_key(id)];
                node.style = style;
                node.stretched = false;
                id
            } else {
                let id = taffy.new_leaf(taffy_style).expect(EXPECT_MESSAGE);
                let node = CachedNode {
                    style,
                    frame,
                    stretched: false,
                };
                cache.nodes.insert(node_key(id), node);
                id
            };
            if !children.is_empty() {
                // Unlike `new_with_children`, this detaches children from their previous parents.
                taffy.set_children(id, children).expect(EXPECT_MESSAGE);
            }
            scope.nodes.push(id);
            id
        };

        cache.nodes[node_key(id)].frame = frame;
        self.claims.push((path, id.into()));
        id
    }

    /// Treats any `auto` dimension of the given node's style as filling `size`.
    ///
    /// This is applied to window roots before layout so they behave like the
    /// root element on the web, which stretches to fill the initial containing
    /// block (the viewport) unless given an explicit size. Explicitly styled
    /// dimensions are preserved.
    pub fn stretch_auto_size_to_fill(
        &mut self,
        id: LayoutId,
        size: Size<Pixels>,
        scale_factor: f32,
    ) {
        let style = self.taffy.style(id.0).expect(EXPECT_MESSAGE);
        let stretch_width = style.size.width.is_auto();
        let stretch_height = style.size.height.is_auto();
        if !stretch_width && !stretch_height {
            return;
        }
        // The next request for this node must restore its style, unless it is stretched
        // again; it may not be a root by then.
        if let Some(node) = self.cache.nodes.get_mut(node_key(id.0)) {
            node.stretched = true;
        }
        let mut style = style.clone();
        if stretch_width {
            style.size.width =
                taffy::style::Dimension::length(round_to_device_pixel(size.width.0, scale_factor));
        }
        if stretch_height {
            style.size.height =
                taffy::style::Dimension::length(round_to_device_pixel(size.height.0, scale_factor));
        }
        self.taffy.set_style(id.0, style).expect(EXPECT_MESSAGE);
    }

    // Used to understand performance
    #[allow(dead_code)]
    fn count_all_children(&self, parent: LayoutId) -> anyhow::Result<u32> {
        let mut count = 0;

        for child in self.taffy.children(parent.0)? {
            // Count this child.
            count += 1;

            // Count all of this child's children.
            count += self.count_all_children(LayoutId(child))?
        }

        Ok(count)
    }

    // Used to understand performance
    #[allow(dead_code)]
    fn max_depth(&self, depth: u32, parent: LayoutId) -> anyhow::Result<u32> {
        println!(
            "{parent:?} at depth {depth} has {} children",
            self.taffy.child_count(parent.0)
        );

        let mut max_child_depth = 0;

        for child in self.taffy.children(parent.0)? {
            max_child_depth = std::cmp::max(max_child_depth, self.max_depth(0, LayoutId(child))?);
        }

        Ok(depth + 1 + max_child_depth)
    }

    // Used to understand performance
    #[allow(dead_code)]
    fn get_edges(&self, parent: LayoutId) -> anyhow::Result<Vec<(LayoutId, LayoutId)>> {
        let mut edges = Vec::new();

        for child in self.taffy.children(parent.0)? {
            edges.push((parent, LayoutId(child)));

            edges.extend(self.get_edges(LayoutId(child))?);
        }

        Ok(edges)
    }

    #[cfg_attr(feature = "stacker", stacksafe::stacksafe)]
    pub fn compute_layout(
        &mut self,
        id: LayoutId,
        available_space: Size<AvailableSpace>,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Leaving this here until we have a better instrumentation approach.
        // println!("Laying out {} children", self.count_all_children(id)?);
        // println!("Max layout depth: {}", self.max_depth(0, id)?);

        // Output the edges (branches) of the tree in Mermaid format for visualization.
        // println!("Edges:");
        // for (a, b) in self.get_edges(id)? {
        //     println!("N{} --> N{}", u64::from(a), u64::from(b));
        // }
        //

        // A node computed as a root may still be attached to a parent from an earlier
        // frame that no element requested in this one. Its layout must not be relative to
        // that parent.
        let cache = &self.cache;
        if let Some(parent) = self.taffy.parent(id.0)
            && cache
                .nodes
                .get(node_key(parent))
                .is_none_or(|node| node.frame != cache.frame)
        {
            self.taffy.remove_child(parent, id.0).expect(EXPECT_MESSAGE);
        }

        if !self.computed_layouts.insert(id) {
            self.forget_bounds_under(id);
        }

        let scale_factor = window.scale_factor();

        let transform = |v: AvailableSpace| match v {
            AvailableSpace::Definite(pixels) => {
                AvailableSpace::Definite(Pixels(pixels.0 * scale_factor))
            }
            AvailableSpace::MinContent => AvailableSpace::MinContent,
            AvailableSpace::MaxContent => AvailableSpace::MaxContent,
        };
        let available_space = size(
            transform(available_space.width),
            transform(available_space.height),
        );
        let contexts = &mut self.contexts;
        self.taffy
            .compute_layout_with_measure(
                id.into(),
                available_space.into(),
                |input, id, _, style| {
                    lay_out_leaf(contexts, input, id, style, scale_factor, window, cx)
                },
            )
            .expect(EXPECT_MESSAGE);
    }

    // Layout units
    //
    // Boxes are laid out as Chromium lays them out, in its `LayoutUnit`s: 64ths of a device
    // pixel (layout_unit.h; the device scale is a zoom, as it is on a real display), and
    // snapped to whole pixels only as they're painted (`Window::paint_quad` and the rest, as
    // Chromium's `ToPixelSnappedRect`). Taffy works in device pixels, and:
    //
    //  - an authored length is truncated to a LayoutUnit, as `LayoutUnit(float)` takes one
    //    (`to_taffy`); a border's width is whole device pixels, rounded down and at least one,
    //    as Chromium computes it (`StyleBuilderConverter::ClampLineWidth`);
    //  - a measured leaf's size is rounded up to a LayoutUnit, as Chromium takes a shaped
    //    text's advance (`ShapeResult::SnappedWidth`, `LayoutUnit::FromFloatCeil`);
    //  - a flexed item's share of the free space is rounded to a LayoutUnit, as Chromium rounds
    //    it (`LayoutUnit::FromFloatRound`; taffy's `resolve_flexible_lengths`);
    //  - each box's offset from its parent and its size are truncated to LayoutUnits, as
    //    Chromium's integer arithmetic leaves a percentage or a centring (an odd LayoutUnit
    //    halved loses its half), and its window position is the sum of its
    //    ancestors' offsets, as Chromium's paint offset is.
    //
    // So a 10.5px line leaves the box after it at y 32.5, as Chromium does, rather than at 33,
    // and a story's boxes don't drift from Chromium's by a pixel every few rows.

    /// How far what a box holds scrolls each way: with the padding after it, and with nothing of what stands over its
    /// top or its left.
    pub fn scroll_range(&self, id: LayoutId, scale_factor: f32) -> Size<Pixels> {
        let range = self.taffy.scroll_range(id.into());
        size(
            Pixels(range.width / scale_factor),
            Pixels(range.height / scale_factor),
        )
    }

    /// The room a box's scrollbars took beside its content: the vertical one's width and the horizontal one's height.
    pub fn scrollbar_room(&self, id: LayoutId, scale_factor: f32) -> Size<Pixels> {
        let style = self.taffy.style(id.into()).expect(EXPECT_MESSAGE);
        let thick = Pixels(style.scrollbar_width / scale_factor);
        let room = |way: taffy::style::Overflow| {
            if way == taffy::style::Overflow::Scroll {
                thick
            } else {
                Pixels::ZERO
            }
        };
        size(room(style.overflow.y), room(style.overflow.x))
    }

    pub fn layout_bounds(&mut self, id: LayoutId, scale_factor: f32) -> Bounds<Pixels> {
        if let Some(layout) = self.absolute_layout_bounds.get(&id).cloned() {
            return layout;
        }

        let layout = self.taffy.layout(id.into()).expect(EXPECT_MESSAGE);
        let layout_location = layout.location;
        let layout_size = layout.size;
        let parent = self.taffy.parent(id.0);

        let location = Point::from(layout_location).map(to_layout_unit);
        let absolute_outer_origin = match parent {
            Some(parent_id) => {
                let parent_id = LayoutId::from(parent_id);
                self.layout_bounds(parent_id, scale_factor);
                let parent_origin = *self
                    .absolute_outer_origins
                    .get(&parent_id)
                    .expect("parent absolute outer origin should be cached");
                parent_origin + location
            }
            None => location,
        };
        self.absolute_outer_origins
            .insert(id, absolute_outer_origin);

        let size = Size::from(layout_size).map(to_layout_unit);
        let bounds = (Bounds::new(absolute_outer_origin, size) / scale_factor).map(Pixels);
        self.absolute_layout_bounds.insert(id, bounds);
        bounds
    }
}

/// Lays out a leaf by its measure, in device pixels.
fn lay_out_leaf(
    contexts: &mut SecondaryMap<DefaultKey, NodeContext>,
    input: taffy::LayoutInput,
    id: NodeId,
    style: &taffy::Style,
    scale_factor: f32,
    window: &mut Window,
    cx: &mut App,
) -> taffy::LayoutOutput {
    let node_context = contexts.get_mut(node_key(id));
    // The first baseline its measure reports, if it sets text
    // (`Window::report_first_baseline`): from its border box's top, in device
    // pixels, as Taffy aligns baselines.
    let mut first_baseline = None;
    let first_baseline_mut = &mut first_baseline;
    let mut output = taffy::compute_leaf_layout(
        input,
        style,
        |calc, basis| calc.resolve(basis),
        |known_dimensions, available_space| {
            let Some(node_context) = node_context else {
                return taffy::geometry::Size::default();
            };

            let known_dimensions = Size {
                width: known_dimensions.width.map(|e| Pixels(e / scale_factor)),
                height: known_dimensions.height.map(|e| Pixels(e / scale_factor)),
            };

            let available_space: Size<AvailableSpace> = available_space.into();
            let untransform = |ev: AvailableSpace| match ev {
                AvailableSpace::Definite(pixels) => {
                    AvailableSpace::Definite(Pixels(pixels.0 / scale_factor))
                }
                AvailableSpace::MinContent => AvailableSpace::MinContent,
                AvailableSpace::MaxContent => AvailableSpace::MaxContent,
            };
            let available_space = size(
                untransform(available_space.width),
                untransform(available_space.height),
            );

            let final_layout = input.run_mode == taffy::RunMode::PerformLayout;
            window.reported_first_baseline = None;
            let measured_size =
                node_context.measure(known_dimensions, available_space, final_layout, window, cx);
            *first_baseline_mut = window
                .reported_first_baseline
                .take()
                .map(|baseline| baseline.0 * scale_factor);
            measured_size_in_layout_units(measured_size, scale_factor).into()
        },
    );
    if let Some(baseline) = first_baseline {
        use taffy::ResolveOrZero;
        let width = input.parent_size.width;
        let padding: f32 = style
            .padding
            .top
            .resolve_or_zero(width, |calc, basis| calc.resolve(basis));
        let border: f32 = style
            .border
            .top
            .resolve_or_zero(width, |calc, basis| calc.resolve(basis));
        output.baselines = taffy::Baselines::from_first(Some(padding + border + baseline));
    }
    output
}

impl LayoutCache {
    fn evict_unrequested(
        &mut self,
        taffy: &mut TaffyTree,
        contexts: &mut SecondaryMap<DefaultKey, NodeContext>,
    ) {
        for id in self.free_nodes.drain(..) {
            self.nodes.remove(node_key(id));
            taffy.remove(id).expect(EXPECT_MESSAGE);
        }

        let free_nodes = &mut self.free_nodes;
        self.scopes.retain(|_, scope| {
            let requested = std::mem::take(&mut scope.requested);
            free_nodes.extend(scope.nodes.drain(requested..));
            requested > 0
        });

        // Every node an element requested this frame had its children set to nodes also
        // requested this frame, so an unrequested node's parent is unrequested too (or it
        // has none). Clearing their children therefore detaches all of them without
        // touching the live tree. Measure functions can hold on to anything, so they're
        // dropped now rather than when the node is reused or removed.
        for &id in &self.free_nodes {
            contexts.remove(node_key(id));
            if taffy.child_count(id) > 0 {
                taffy.set_children(id, &[]).expect(EXPECT_MESSAGE);
            }
        }
        debug_assert!(self.free_nodes.iter().all(|&id| taffy.parent(id).is_none()));
        self.frame += 1;
    }
}

/// A unique identifier for a layout node, generated when requesting a layout from Taffy
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(transparent)]
pub struct LayoutId(NodeId);

impl LayoutId {
    fn to_taffy_slice(node_ids: &[Self]) -> &[taffy::NodeId] {
        // SAFETY: LayoutId is repr(transparent) to taffy::tree::NodeId.
        unsafe { std::mem::transmute::<&[LayoutId], &[taffy::NodeId]>(node_ids) }
    }
}

impl std::hash::Hash for LayoutId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        u64::from(self.0).hash(state);
    }
}

impl From<NodeId> for LayoutId {
    fn from(node_id: NodeId) -> Self {
        Self(node_id)
    }
}

impl From<LayoutId> for NodeId {
    fn from(layout_id: LayoutId) -> NodeId {
        layout_id.0
    }
}

/// A measured leaf's size in device pixels, rounded up to LayoutUnits, as Chromium takes a
/// shaped text's advance (`ShapeResult::SnappedWidth`, `LayoutUnit::FromFloatCeil`).
fn measured_size_in_layout_units(size: Size<Pixels>, scale_factor: f32) -> Size<f32> {
    size.map(|d| ceil_to_layout_unit(d.0.max(0.0) * scale_factor))
}

fn border_widths_to_taffy(
    widths: &Edges<AbsoluteLength>,
    rem_size: Pixels,
    scale_factor: f32,
) -> TaffyRect<taffy::style::LengthPercentage> {
    let snap = |w: &AbsoluteLength| {
        taffy::style::LengthPercentage::length(border_width_to_device_pixel(
            w.to_pixels(rem_size).0,
            scale_factor,
        ))
    };
    TaffyRect {
        top: snap(&widths.top),
        right: snap(&widths.right),
        bottom: snap(&widths.bottom),
        left: snap(&widths.left),
    }
}

trait ToTaffy<Output> {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> Output;
}

// Conversion reads the copied fields, not `Style`, so a field can't affect layout
// without also being compared to decide whether to convert again.
macro_rules! layout_style {
    ($($field:ident: $field_type:ty),* $(,)?) => {
        /// The fields of a [`Style`] that affect layout, and what their lengths are
        /// resolved against.
        #[derive(Clone, Debug)]
        struct LayoutStyle {
            rem_size: Pixels,
            scale_factor: f32,
            $($field: $field_type,)*
        }

        impl LayoutStyle {
            fn new(style: &Style, rem_size: Pixels, scale_factor: f32) -> Self {
                Self {
                    rem_size,
                    scale_factor,
                    $($field: Clone::clone(&style.$field),)*
                }
            }

            fn matches(&self, style: &Style, rem_size: Pixels, scale_factor: f32) -> bool {
                self.rem_size == rem_size
                    && self.scale_factor == scale_factor
                    $(&& self.$field == style.$field)*
            }
        }
    };
}

layout_style! {
    display: crate::Display,
    overflow: Point<crate::Overflow>,
    scrollbar_width: AbsoluteLength,
    scrollbar_gutter: Option<crate::ScrollbarGutter>,
    contain_inline_size: bool,
    moved: Option<(Point<f32>, Point<Pixels>)>,
    position: crate::Position,
    box_sizing: crate::BoxSizing,
    inset: Edges<Length>,
    size: Size<Length>,
    min_size: Size<Length>,
    max_size: Size<Length>,
    aspect_ratio: Option<f32>,
    margin: Edges<Length>,
    padding: Edges<DefiniteLength>,
    border_widths: Edges<AbsoluteLength>,
    align_items: Option<crate::AlignItems>,
    align_self: Option<crate::AlignSelf>,
    align_content: Option<crate::AlignContent>,
    justify_content: Option<crate::JustifyContent>,
    gap: Size<DefiniteLength>,
    columns: Option<crate::Columns>,
    flex_direction: crate::FlexDirection,
    flex_wrap: crate::FlexWrap,
    flex_basis: Length,
    flex_grow: f32,
    flex_shrink: f32,
    grid_rows: Option<GridTemplate>,
    grid_cols: Option<GridTemplate>,
    grid_location: Option<crate::GridLocation>,
    grid_template_columns: Option<Vec<crate::GridTrack>>,
    grid_template_rows: Option<Vec<crate::GridTrack>>,
    grid_auto_columns: Option<Vec<crate::TrackSize>>,
    grid_auto_rows: Option<Vec<crate::TrackSize>>,
    grid_auto_flow: Option<crate::GridAutoFlow>,
    justify_items: Option<crate::JustifyItems>,
    justify_self: Option<crate::JustifySelf>,
}

impl LayoutStyle {
    fn to_taffy(&self) -> taffy::style::Style {
        use taffy::style_helpers::{auto, fit_content, fr, length, minmax, repeat};

        let rem_size = self.rem_size;
        let scale_factor = self.scale_factor;

        fn to_grid_line(
            placement: &Range<crate::GridPlacement>,
        ) -> taffy::Line<taffy::GridPlacement> {
            taffy::Line {
                start: placement.start.into(),
                end: placement.end.into(),
            }
        }

        fn to_grid_repeat<T: taffy::style::CheapCloneStr>(
            unit: &Option<GridTemplate>,
        ) -> Vec<taffy::GridTemplateComponent<T>> {
            unit.map(|template| {
                match template.min_size {
                    // grid-template-*: repeat(<number>, minmax(0, 1fr));
                    crate::GridTemplateMinSize::Zero => {
                        vec![repeat(
                            template.repeat,
                            vec![minmax(length(0.0_f32), fr(1.0_f32))],
                        )]
                    }
                    // grid-template-*: repeat(<number>, minmax(min-content, 1fr));
                    crate::GridTemplateMinSize::MinContent => {
                        vec![repeat(
                            template.repeat,
                            vec![minmax(min_content(), fr(1.0_f32))],
                        )]
                    }
                    // grid-template-*: repeat(<number>, minmax(0, max-content))
                    crate::GridTemplateMinSize::MaxContent => {
                        vec![repeat(
                            template.repeat,
                            vec![minmax(length(0.0_f32), max_content())],
                        )]
                    }
                }
            })
            .unwrap_or_default()
        }

        fn track(
            size: &crate::TrackSize,
            rem_size: Pixels,
            scale_factor: f32,
        ) -> taffy::style::TrackSizingFunction {
            let min = match size.min {
                crate::TrackMin::Fixed(length) => {
                    let length: taffy::style::LengthPercentage =
                        length.to_taffy(rem_size, scale_factor);
                    length.into()
                }
                crate::TrackMin::Auto => auto(),
                crate::TrackMin::MinContent => min_content(),
                crate::TrackMin::MaxContent => max_content(),
            };
            let max = match size.max {
                crate::TrackMax::Fixed(length) => {
                    let length: taffy::style::LengthPercentage =
                        length.to_taffy(rem_size, scale_factor);
                    length.into()
                }
                crate::TrackMax::Fr(share) => fr(share),
                crate::TrackMax::Auto => auto(),
                crate::TrackMax::MinContent => min_content(),
                crate::TrackMax::MaxContent => max_content(),
                crate::TrackMax::FitContent(limit) => {
                    fit_content(limit.to_taffy(rem_size, scale_factor))
                }
            };
            minmax(min, max)
        }

        // A track list as CSS writes it: each a track, or tracks repeated.
        fn tracks<T: taffy::style::CheapCloneStr>(
            list: &[crate::GridTrack],
            rem_size: Pixels,
            scale_factor: f32,
        ) -> Vec<taffy::style::GridTemplateComponent<T>> {
            list.iter()
                .map(|entry| match entry {
                    crate::GridTrack::Single(size) => taffy::style::GridTemplateComponent::Single(
                        track(size, rem_size, scale_factor),
                    ),
                    crate::GridTrack::Repeat(count, sizes) => {
                        taffy::style::GridTemplateComponent::Repeat(
                            taffy::style::GridTemplateRepetition {
                                count: match *count {
                                    crate::GridRepetition::Count(count) => {
                                        taffy::style::RepetitionCount::Count(count)
                                    }
                                    crate::GridRepetition::AutoFill => {
                                        taffy::style::RepetitionCount::AutoFill
                                    }
                                    crate::GridRepetition::AutoFit => {
                                        taffy::style::RepetitionCount::AutoFit
                                    }
                                },
                                tracks: sizes
                                    .iter()
                                    .map(|size| track(size, rem_size, scale_factor))
                                    .collect(),
                                line_names: Vec::new(),
                            },
                        )
                    }
                })
                .collect()
        }

        taffy::style::Style {
            display: self.display.into(),
            overflow: self.overflow.into(),
            scrollbar_width: self.scrollbar_width.to_taffy(rem_size, scale_factor),
            // Said by what draws them; a `scrollbar_width` given alone has its room at all times.
            auto_scrollbars: match self.scrollbar_gutter {
                None => TaffyPoint { x: false, y: false },
                Some(gutter) => TaffyPoint {
                    x: self.overflow.x == crate::Overflow::Scroll,
                    y: self.overflow.y == crate::Overflow::Scroll
                        && gutter == crate::ScrollbarGutter::Auto,
                },
            },
            contain: match self.contain_inline_size {
                true => taffy::style::Contain::INLINE_SIZE,
                false => taffy::style::Contain::NONE,
            },
            moved: match self.moved {
                Some((share, by)) => taffy::Point {
                    x: (share.x, f32::from(by.x) * scale_factor),
                    y: (share.y, f32::from(by.y) * scale_factor),
                },
                None => Default::default(),
            },
            position: self.position.into(),
            box_sizing: self.box_sizing.into(),
            inset: self.inset.to_taffy(rem_size, scale_factor),
            size: self.size.to_taffy(rem_size, scale_factor),
            min_size: self.min_size.to_taffy(rem_size, scale_factor),
            max_size: self.max_size.to_taffy(rem_size, scale_factor),
            aspect_ratio: self.aspect_ratio,
            margin: self.margin.to_taffy(rem_size, scale_factor),
            padding: self.padding.to_taffy(rem_size, scale_factor),
            border: border_widths_to_taffy(&self.border_widths, rem_size, scale_factor),
            align_items: self.align_items.map(Into::into).unwrap_or_default(),
            align_self: self.align_self.map(|x| x.into()),
            align_content: self.align_content.map(Into::into).unwrap_or_default(),
            justify_content: self.justify_content.map(Into::into).unwrap_or_default(),
            gap: self.gap.to_taffy(rem_size, scale_factor),
            columns: self.columns.map(|columns| taffy::Columns {
                count: columns.count,
                width: columns
                    .width
                    .map(|width| f32::from(width.to_pixels(rem_size)) * scale_factor),
            }),
            flex_direction: self.flex_direction.into(),
            flex_wrap: self.flex_wrap.into(),
            flex_basis: self.flex_basis.to_taffy(rem_size, scale_factor),
            flex_grow: self.flex_grow,
            flex_shrink: self.flex_shrink,
            grid_template_rows: match &self.grid_template_rows {
                Some(list) => tracks(list, rem_size, scale_factor),
                None => to_grid_repeat(&self.grid_rows),
            },
            grid_template_columns: match &self.grid_template_columns {
                Some(list) => tracks(list, rem_size, scale_factor),
                None => to_grid_repeat(&self.grid_cols),
            },
            grid_auto_rows: self
                .grid_auto_rows
                .iter()
                .flatten()
                .map(|size| track(size, rem_size, scale_factor))
                .collect(),
            grid_auto_columns: self
                .grid_auto_columns
                .iter()
                .flatten()
                .map(|size| track(size, rem_size, scale_factor))
                .collect(),
            grid_auto_flow: match self.grid_auto_flow.unwrap_or_default() {
                crate::GridAutoFlow::Row => taffy::style::GridAutoFlow::Row,
                crate::GridAutoFlow::Column => taffy::style::GridAutoFlow::Column,
                crate::GridAutoFlow::RowDense => taffy::style::GridAutoFlow::RowDense,
                crate::GridAutoFlow::ColumnDense => taffy::style::GridAutoFlow::ColumnDense,
            },
            justify_items: self.justify_items.map(Into::into).unwrap_or_default(),
            justify_self: self.justify_self.map(Into::into),
            grid_row: self
                .grid_location
                .as_ref()
                .map(|location| to_grid_line(&location.row))
                .unwrap_or_default(),
            grid_column: self
                .grid_location
                .as_ref()
                .map(|location| to_grid_line(&location.column))
                .unwrap_or_default(),
            ..Default::default()
        }
    }
}

impl ToTaffy<f32> for AbsoluteLength {
    /// A length in device pixels, truncated to a LayoutUnit as Chromium takes a CSS length.
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> f32 {
        to_layout_unit(self.to_pixels(rem_size).0 * scale_factor)
    }
}

/// `length` device pixels and a fraction of the containing block, as Taffy's tree reads one back (its
/// `resolve_calc_value`): the pixels in 64ths and the fraction in 2^24ths, in the bits over the three a
/// handle keeps for its tag. `None` for nothing at all, which a handle can't say.
fn calc_handle(length: f32, fraction: f32) -> Option<taffy::style::CalcHandle> {
    let length = (to_layout_unit(length) * 64.).trunc() as i64;
    let fraction = (f64::from(fraction) * f64::from(1 << 24)).round() as i64;
    let bits = (length << 33) | (fraction & ((1 << 33) - 1));
    (bits != 0).then(|| taffy::style::CalcHandle::from_bits((bits as u64) << 3))
}

impl ToTaffy<taffy::style::LengthPercentageAuto> for Length {
    fn to_taffy(
        &self,
        rem_size: Pixels,
        scale_factor: f32,
    ) -> taffy::prelude::LengthPercentageAuto {
        match self {
            Length::Definite(length) => length.to_taffy(rem_size, scale_factor),
            Length::Calc(length, fraction) => calc_handle(length.0 * scale_factor, *fraction)
                .map_or_else(
                    || taffy::prelude::LengthPercentageAuto::length(0.),
                    taffy::prelude::LengthPercentageAuto::calc,
                ),
            Length::Auto | Length::MaxContent | Length::MinContent | Length::FitContent => {
                taffy::prelude::LengthPercentageAuto::auto()
            }
        }
    }
}

impl ToTaffy<taffy::style::Dimension> for Length {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::prelude::Dimension {
        match self {
            Length::Definite(length) => length.to_taffy(rem_size, scale_factor),
            Length::Calc(length, fraction) => calc_handle(length.0 * scale_factor, *fraction)
                .map_or_else(
                    || taffy::prelude::Dimension::length(0.),
                    taffy::prelude::Dimension::calc,
                ),
            Length::Auto => taffy::prelude::Dimension::auto(),
            Length::MaxContent => taffy::prelude::Dimension::max_content(),
            Length::MinContent => taffy::prelude::Dimension::min_content(),
            Length::FitContent => taffy::prelude::Dimension::fit_content(),
        }
    }
}

impl ToTaffy<taffy::style::LengthPercentage> for DefiniteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::LengthPercentage {
        match self {
            DefiniteLength::Absolute(length) => length.to_taffy(rem_size, scale_factor),
            DefiniteLength::Fraction(fraction) => {
                taffy::style::LengthPercentage::percent(*fraction)
            }
        }
    }
}

impl ToTaffy<taffy::style::LengthPercentageAuto> for DefiniteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::LengthPercentageAuto {
        match self {
            DefiniteLength::Absolute(length) => length.to_taffy(rem_size, scale_factor),
            DefiniteLength::Fraction(fraction) => {
                taffy::style::LengthPercentageAuto::percent(*fraction)
            }
        }
    }
}

impl ToTaffy<taffy::style::Dimension> for DefiniteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::Dimension {
        match self {
            DefiniteLength::Absolute(length) => length.to_taffy(rem_size, scale_factor),
            DefiniteLength::Fraction(fraction) => taffy::style::Dimension::percent(*fraction),
        }
    }
}

impl ToTaffy<taffy::style::LengthPercentage> for AbsoluteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::LengthPercentage {
        taffy::style::LengthPercentage::length(self.to_taffy(rem_size, scale_factor))
    }
}

impl ToTaffy<taffy::style::LengthPercentageAuto> for AbsoluteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::LengthPercentageAuto {
        taffy::style::LengthPercentageAuto::length(self.to_taffy(rem_size, scale_factor))
    }
}

impl ToTaffy<taffy::style::Dimension> for AbsoluteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::Dimension {
        taffy::style::Dimension::length(self.to_taffy(rem_size, scale_factor))
    }
}

impl<T, T2> From<TaffyPoint<T>> for Point<T2>
where
    T: Into<T2>,
    T2: Clone + Debug + Default + PartialEq,
{
    fn from(point: TaffyPoint<T>) -> Point<T2> {
        Point {
            x: point.x.into(),
            y: point.y.into(),
        }
    }
}

impl<T, T2> From<Point<T>> for TaffyPoint<T2>
where
    T: Into<T2> + Clone + Debug + Default + PartialEq,
{
    fn from(val: Point<T>) -> Self {
        TaffyPoint {
            x: val.x.into(),
            y: val.y.into(),
        }
    }
}

impl<T, U> ToTaffy<TaffySize<U>> for Size<T>
where
    T: ToTaffy<U> + Clone + Debug + Default + PartialEq,
{
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> TaffySize<U> {
        TaffySize {
            width: self.width.to_taffy(rem_size, scale_factor),
            height: self.height.to_taffy(rem_size, scale_factor),
        }
    }
}

impl<T, U> ToTaffy<TaffyRect<U>> for Edges<T>
where
    T: ToTaffy<U> + Clone + Debug + Default + PartialEq,
{
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> TaffyRect<U> {
        TaffyRect {
            top: self.top.to_taffy(rem_size, scale_factor),
            right: self.right.to_taffy(rem_size, scale_factor),
            bottom: self.bottom.to_taffy(rem_size, scale_factor),
            left: self.left.to_taffy(rem_size, scale_factor),
        }
    }
}

impl<T, U> From<TaffySize<T>> for Size<U>
where
    T: Into<U>,
    U: Clone + Debug + Default + PartialEq,
{
    fn from(taffy_size: TaffySize<T>) -> Self {
        Size {
            width: taffy_size.width.into(),
            height: taffy_size.height.into(),
        }
    }
}

impl<T, U> From<Size<T>> for TaffySize<U>
where
    T: Into<U> + Clone + Debug + Default + PartialEq,
{
    fn from(size: Size<T>) -> Self {
        TaffySize {
            width: size.width.into(),
            height: size.height.into(),
        }
    }
}

/// The space available for an element to be laid out in
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq)]
pub enum AvailableSpace {
    /// The amount of space available is the specified number of pixels
    Definite(Pixels),
    /// The amount of space available is indefinite and the node should be laid out under a min-content constraint
    #[default]
    MinContent,
    /// The amount of space available is indefinite and the node should be laid out under a max-content constraint
    MaxContent,
}

impl AvailableSpace {
    /// Returns a `Size` with both width and height set to `AvailableSpace::MinContent`.
    ///
    /// This function is useful when you want to create a `Size` with the minimum content constraints
    /// for both dimensions.
    ///
    /// # Examples
    ///
    /// ```
    /// use gpui::AvailableSpace;
    /// let min_content_size = AvailableSpace::min_size();
    /// assert_eq!(min_content_size.width, AvailableSpace::MinContent);
    /// assert_eq!(min_content_size.height, AvailableSpace::MinContent);
    /// ```
    pub const fn min_size() -> Size<Self> {
        Size {
            width: Self::MinContent,
            height: Self::MinContent,
        }
    }
}

impl From<AvailableSpace> for TaffyAvailableSpace {
    fn from(space: AvailableSpace) -> TaffyAvailableSpace {
        match space {
            AvailableSpace::Definite(Pixels(value)) => TaffyAvailableSpace::Definite(value),
            AvailableSpace::MinContent => TaffyAvailableSpace::MinContent,
            AvailableSpace::MaxContent => TaffyAvailableSpace::MaxContent,
        }
    }
}

impl From<TaffyAvailableSpace> for AvailableSpace {
    fn from(space: TaffyAvailableSpace) -> AvailableSpace {
        match space {
            TaffyAvailableSpace::Definite(value) => AvailableSpace::Definite(Pixels(value)),
            TaffyAvailableSpace::MinContent => AvailableSpace::MinContent,
            TaffyAvailableSpace::MaxContent => AvailableSpace::MaxContent,
        }
    }
}

impl From<Pixels> for AvailableSpace {
    fn from(pixels: Pixels) -> Self {
        AvailableSpace::Definite(pixels)
    }
}

impl From<Size<Pixels>> for Size<AvailableSpace> {
    fn from(size: Size<Pixels>) -> Self {
        Size {
            width: AvailableSpace::Definite(size.width),
            height: AvailableSpace::Definite(size.height),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AnyElement, AnyWindowHandle, AppContext as _, Context, Element, ElementId, GlobalElementId,
        InspectorElementId, InteractiveElement as _, IntoElement, ParentElement as _, Render,
        Styled as _, TestAppContext, div, px,
        randomized_element_tree::{RandomizedElementTree, RandomizedElementTreeConfig},
        rems,
    };
    use std::{cell::Cell, rc::Rc};

    type Frame = Box<dyn Fn(&mut Window) -> AnyElement>;

    struct FrameView {
        frame: Rc<Cell<usize>>,
        frames: Rc<Vec<Frame>>,
    }

    impl Render for FrameView {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            (self.frames[self.frame.get()])(window)
        }
    }

    /// Draws each frame in a window that keeps its layout nodes and in one that rebuilds
    /// them, checking that every element with a debug selector has the same bounds in
    /// both.
    fn assert_frames_match_uncached(cx: &mut TestAppContext, frames: Vec<Frame>) {
        assert_frames_match_uncached_with(cx, frames, |_| {}, |_| ());
    }

    /// Like [`assert_frames_match_uncached`], running `before_cached` before and
    /// `after_cached` after each cached frame draw and returning the observations.
    fn assert_frames_match_uncached_with<T>(
        cx: &mut TestAppContext,
        frames: Vec<Frame>,
        mut before_cached: impl FnMut(&Window),
        mut after_cached: impl FnMut(&Window) -> T,
    ) -> Vec<T> {
        let frames = Rc::new(frames);
        let frame = Rc::new(Cell::new(0));
        let windows = [false, true].map(|rebuild| {
            let frames = frames.clone();
            let frame = frame.clone();
            let window = cx.open_window(size(px(800.), px(600.)), move |_, _| FrameView {
                frame,
                frames,
            });
            (AnyWindowHandle::from(window), rebuild)
        });
        let mut observations = Vec::new();
        for index in 0..frames.len() {
            frame.set(index);
            let [cached, uncached] = windows.map(|(window, rebuild)| {
                cx.update_window(window, |_, window, cx| {
                    if rebuild {
                        window.clear_layout_cache();
                    } else {
                        before_cached(window);
                    }
                    window.refresh();
                    window.draw(cx).clear(cx);
                    let observation = (!rebuild).then(|| after_cached(window));
                    let mut bounds = window
                        .rendered_frame
                        .debug_bounds
                        .iter()
                        .map(|(selector, bounds)| (selector.clone(), *bounds))
                        .collect::<Vec<_>>();
                    bounds.sort_by(|a, b| a.0.cmp(&b.0));
                    (bounds, observation)
                })
                .expect("window should remain open")
            });
            assert!(
                !uncached.0.is_empty(),
                "frame {index} has no debug selectors"
            );
            assert_eq!(cached.0, uncached.0, "frame {index}");
            observations.push(cached.1.expect("cached window observation"));
        }
        observations
    }

    fn frame(render: impl Fn(&mut Window) -> AnyElement + 'static) -> Frame {
        Box::new(render)
    }

    /// A leaf whose size comes from its measure function, which captures it and is keyed
    /// by it.
    struct MeasuredLeaf {
        size: Size<Pixels>,
        measurements: Option<Rc<Cell<usize>>>,
    }

    impl MeasuredLeaf {
        fn new(size: Size<Pixels>) -> Self {
            Self {
                size,
                measurements: None,
            }
        }

        fn with_counter(size: Size<Pixels>, measurements: Rc<Cell<usize>>) -> Self {
            Self {
                size,
                measurements: Some(measurements),
            }
        }
    }

    impl Element for MeasuredLeaf {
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
            _: &mut App,
        ) -> (LayoutId, ()) {
            let measured = self.size;
            let measurements = self.measurements.clone();
            let layout_id = window.request_keyed_measured_layout(
                Style::default(),
                measured,
                move |_, _, _, _| {
                    if let Some(measurements) = &measurements {
                        measurements.set(measurements.get() + 1);
                    }
                    measured
                },
            );
            (layout_id, ())
        }

        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            _: &mut Window,
            _: &mut App,
        ) {
        }

        fn paint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            _: &mut (),
            _: &mut Window,
            _: &mut App,
        ) {
        }
    }

    #[crate::test]
    fn stretched_root_style_is_restored_when_its_node_is_reused(cx: &mut TestAppContext) {
        // Elements without IDs are matched by request order, and children request first,
        // so the second frame's child reuses the first frame's root node.
        assert_frames_match_uncached(
            cx,
            vec![
                frame(|_| div().debug_selector(|| "root".into()).into_any_element()),
                frame(|_| {
                    div()
                        .size(px(100.))
                        .child(div().debug_selector(|| "child".into()))
                        .into_any_element()
                }),
            ],
        );
    }

    #[crate::test]
    fn root_is_detached_from_a_parent_no_longer_requested(cx: &mut TestAppContext) {
        // The second frame's root reuses the first frame's innermost node, whose parent
        // sat inside padding.
        assert_frames_match_uncached(
            cx,
            vec![
                frame(|_| {
                    div()
                        .p(px(10.))
                        .child(
                            div()
                                .p(px(7.))
                                .child(div().size(px(5.)).debug_selector(|| "leaf".into())),
                        )
                        .into_any_element()
                }),
                frame(|_| {
                    div()
                        .size(px(50.))
                        .debug_selector(|| "root".into())
                        .into_any_element()
                }),
            ],
        );
    }

    #[crate::test]
    fn hidden_element_is_laid_out_again_when_shown(cx: &mut TestAppContext) {
        let with_child_shown = |shown: bool| {
            frame(move |_| {
                let mut child = div().size(px(20.)).debug_selector(|| "child".into());
                if !shown {
                    child.style().display = Some(crate::Display::None);
                }
                div()
                    .flex()
                    .child(div().debug_selector(|| "wrapper".into()).child(child))
                    .into_any_element()
            })
        };
        assert_frames_match_uncached(
            cx,
            vec![
                with_child_shown(false),
                with_child_shown(false),
                with_child_shown(true),
                with_child_shown(false),
                with_child_shown(true),
            ],
        );
    }

    #[crate::test]
    fn measured_leaf_is_measured_again_only_when_its_key_changes(cx: &mut TestAppContext) {
        let counter = Rc::new(Cell::new(0));
        let measured = |width: f32, height: f32| {
            let counter = counter.clone();
            frame(move |_| {
                div()
                    .flex()
                    .child(div().debug_selector(|| "wrapper".into()).child(
                        MeasuredLeaf::with_counter(size(px(width), px(height)), counter.clone()),
                    ))
                    .into_any_element()
            })
        };
        let measurements = assert_frames_match_uncached_with(
            cx,
            vec![
                measured(10., 10.),
                measured(10., 10.),
                measured(30., 20.),
                measured(30., 20.),
                measured(5., 40.),
            ],
            |_| counter.set(0),
            |_| counter.get(),
        );
        // Opening the window draws the first frame, so drawing it again measures nothing.
        let measured = measurements
            .iter()
            .map(|count| *count > 0)
            .collect::<Vec<_>>();
        assert_eq!(
            measured,
            [false, false, true, false, true],
            "measurements per frame: {measurements:?}"
        );
    }

    #[crate::test]
    fn rem_size_changes_resolve_lengths_again(cx: &mut TestAppContext) {
        let with_rem_size = |rem_size: f32| {
            frame(move |window| {
                window.set_rem_size(px(rem_size));
                div()
                    .flex()
                    .child(
                        div()
                            .w(rems(2.5))
                            .h(rems(1.25))
                            .debug_selector(|| "sized".into()),
                    )
                    .into_any_element()
            })
        };
        assert_frames_match_uncached(
            cx,
            vec![with_rem_size(16.), with_rem_size(13.), with_rem_size(13.)],
        );
    }

    #[crate::test]
    fn element_ids_reused_by_different_elements(cx: &mut TestAppContext) {
        // One ID names a measured leaf, then nothing, then a container whose children
        // have no IDs, then a measured leaf again.
        let leaf = || {
            frame(|_| {
                div()
                    .flex()
                    .child(
                        div()
                            .id("reused")
                            .debug_selector(|| "reused".into())
                            .child(MeasuredLeaf::new(size(px(12.), px(9.)))),
                    )
                    .into_any_element()
            })
        };
        assert_frames_match_uncached(
            cx,
            vec![
                leaf(),
                frame(|_| {
                    div()
                        .flex()
                        .child(div().size(px(3.)).debug_selector(|| "other".into()))
                        .into_any_element()
                }),
                frame(|_| {
                    div()
                        .flex()
                        .child(
                            div()
                                .id("reused")
                                .flex_col()
                                .p(px(4.))
                                .debug_selector(|| "reused".into())
                                .child(div().size(px(20.)))
                                .child(div().size(px(8.)).debug_selector(|| "inner".into())),
                        )
                        .into_any_element()
                }),
                leaf(),
            ],
        );
    }

    #[crate::test]
    fn text_is_measured_again_only_when_it_changes(cx: &mut TestAppContext) {
        let text = |width: f32, text: &'static str, font_size: f32| {
            frame(move |_| {
                div()
                    .flex()
                    .child(
                        div()
                            .w(px(width))
                            .text_size(px(font_size))
                            .debug_selector(|| "wrapper".into())
                            .child(text),
                    )
                    .child(div().size(px(10.)).debug_selector(|| "sibling".into()))
                    .into_any_element()
            })
        };
        let short = "Some text";
        let same_length = "Same text";
        let long = "Some longer text that wraps in narrow parents";
        // Opening the window draws the first frame, so drawing it again measures nothing.
        let frames = [
            (text(200., short, 14.), false),
            (text(200., short, 14.), false),
            (text(200., same_length, 14.), true),
            (text(200., long, 14.), true),
            (text(200., long, 14.), false),
            (text(60., long, 14.), true),
            (text(60., long, 18.), true),
            (text(60., long, 18.), false),
            (text(200., long, 14.), true),
        ];
        let expected = frames
            .iter()
            .map(|(_, measured)| *measured)
            .collect::<Vec<_>>();
        let measurements = assert_frames_match_uncached_with(
            cx,
            frames.into_iter().map(|(frame, _)| frame).collect(),
            |_| {},
            |window| window.text_system().last_frame_wrapped_line_count(),
        );
        let measured = measurements
            .iter()
            .map(|count| *count > 0)
            .collect::<Vec<_>>();
        assert_eq!(
            measured, expected,
            "text measurements per frame: {measurements:?}"
        );
    }

    #[crate::test]
    fn measured_leaf_updates_when_scale_factor_changes(cx: &mut TestAppContext) {
        let at_scale = |scale_factor: f32| {
            frame(move |window| {
                window.set_scale_factor(scale_factor);
                div()
                    .flex()
                    .child(
                        div()
                            .debug_selector(|| "wrapper".into())
                            .child(MeasuredLeaf::new(size(px(100.), px(40.)))),
                    )
                    .into_any_element()
            })
        };
        assert_frames_match_uncached(cx, vec![at_scale(1.0), at_scale(2.0), at_scale(1.0)]);
    }

    #[crate::test]
    fn text_is_measured_again_when_fonts_are_added(cx: &mut TestAppContext) {
        let with_text = || {
            frame(|_| {
                div()
                    .flex()
                    .child(
                        div()
                            .w(px(200.))
                            .debug_selector(|| "wrapper".into())
                            .child("Some text"),
                    )
                    .into_any_element()
            })
        };
        let mut frame_index = 0;
        let measurements = assert_frames_match_uncached_with(
            cx,
            vec![with_text(), with_text(), with_text()],
            |window| {
                if frame_index == 1 {
                    window
                        .text_system()
                        .add_fonts(Vec::new())
                        .expect("noop text system accepts empty font list");
                }
                frame_index += 1;
            },
            |window| window.text_system().last_frame_wrapped_line_count(),
        );
        let measured = measurements
            .iter()
            .map(|count| *count > 0)
            .collect::<Vec<_>>();
        assert_eq!(
            measured,
            [false, true, false],
            "text measurements per frame: {measurements:?}"
        );
    }

    #[crate::test]
    fn evicted_nodes_do_not_accumulate_when_ids_change_every_frame(cx: &mut TestAppContext) {
        let window = cx.open_window(size(px(800.), px(600.)), |_, cx| {
            RandomizedElementTree::new_with_config(RandomizedElementTreeConfig::new(3, 64), cx)
        });
        let root = window.root(cx).expect("window should have a root");
        let mut node_counts = Vec::new();
        for _ in 0..20 {
            root.update(cx, |tree, cx| tree.churn_element_ids(cx));
            let node_count = cx
                .update_window(window.into(), |_, window, cx| {
                    window.draw(cx).clear(cx);
                    window.layout_node_count()
                })
                .expect("window should remain open");
            node_counts.push(node_count);
        }
        // Each frame's evicted nodes are kept for the next frame to reuse, and every node
        // a frame doesn't reuse is removed, so the tree stays the size of one frame.
        assert!(
            node_counts.windows(2).all(|pair| pair[0] == pair[1]),
            "{node_counts:?}"
        );
    }

    #[crate::test]
    fn boxes_are_kept_in_layout_units_until_painted(cx: &mut TestAppContext) {
        let at_scale = |scale_factor: f32| {
            frame(move |window| {
                window.set_scale_factor(scale_factor);
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    // A label's 10.5px line, then a row 50.8px tall.
                    .child(MeasuredLeaf::new(size(px(30.), px(10.5))))
                    .child(div().debug_selector(|| "row".into()).w(px(10.)).h(px(50.8)))
                    // An 11px icon centred in a 24px button.
                    .child(
                        div()
                            .debug_selector(|| "button".into())
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(24.))
                            .child(div().debug_selector(|| "icon".into()).size(px(11.))),
                    )
                    // Centred with a LayoutUnit to spare, which halved is dropped.
                    .child(
                        div().flex().items_center().w(px(4.)).h(px(10.)).child(
                            div()
                                .debug_selector(|| "odd".into())
                                .w(px(1.))
                                .h(px(10. - 1. / 64. / scale_factor)),
                        ),
                    )
                    // A measured advance, up to a LayoutUnit.
                    .child(
                        div()
                            .debug_selector(|| "measured".into())
                            .child(MeasuredLeaf::new(size(px(10.3), px(5.)))),
                    )
                    // Two thirds of a row, to the nearest LayoutUnit.
                    .child(
                        div()
                            .flex()
                            .w(px(10.))
                            .child(
                                div()
                                    .debug_selector(|| "share".into())
                                    .flex_basis(px(0.))
                                    .flex_grow(2.),
                            )
                            .child(div().flex_basis(px(0.)).flex_grow(1.)),
                    )
                    .into_any_element()
            })
        };
        let frames = assert_frames_match_uncached_with(
            cx,
            vec![at_scale(1.), at_scale(2.)],
            |_| {},
            |window| window.rendered_frame.debug_bounds.clone(),
        );
        for (scale, bounds) in [1f32, 2.].into_iter().zip(frames) {
            let at = |selector: &str| bounds[selector];
            let row = at("row");
            assert_eq!(row.origin.y, px(10.5), "scale {scale}");
            // 50.8 truncated to 64ths of a device pixel.
            assert_eq!(
                row.size.height,
                px((50.8 * scale * 64.).trunc() / 64. / scale)
            );
            let button = at("button");
            assert_eq!(button.origin.y, row.origin.y + row.size.height);
            let icon = at("icon");
            assert_eq!(icon.origin - button.origin, crate::point(px(6.5), px(6.5)));
            let odd = at("odd");
            let odd_container_y = button.origin.y + px(24.);
            assert_eq!(odd.origin.y, odd_container_y, "scale {scale}");
            assert_eq!(
                at("measured").size.width,
                px((10.3 * scale * 64.).ceil() / 64. / scale)
            );
            assert_eq!(
                at("share").size.width,
                px((20. / 3. * scale * 64.).round() / 64. / scale)
            );
        }
    }

    /// Where each element with a debug selector was laid out in `render`'s frame, in a block
    /// as tall as what it holds (the window's root fills the window): its left, top, width
    /// and height.
    fn laid_out(
        cx: &mut TestAppContext,
        render: impl Fn(&mut Window) -> AnyElement + 'static,
    ) -> std::collections::HashMap<String, (f32, f32, f32, f32)> {
        assert_frames_match_uncached_with(
            cx,
            vec![frame(move |window| {
                div().child(render(window)).into_any_element()
            })],
            |_| {},
            |window| {
                window
                    .rendered_frame
                    .debug_bounds
                    .iter()
                    .map(|(selector, bounds)| {
                        (
                            selector.clone(),
                            (
                                bounds.origin.x.0,
                                bounds.origin.y.0,
                                bounds.size.width.0,
                                bounds.size.height.0,
                            ),
                        )
                    })
                    .collect()
            },
        )
        .remove(0)
    }

    fn item(name: &'static str) -> crate::Div {
        div().h(px(10.)).debug_selector(move || name.into())
    }

    #[crate::test]
    fn grid_tracks_are_laid_out_as_css_lists_them(cx: &mut TestAppContext) {
        use crate::{GridTrack, TrackMax, TrackMin, TrackSize};

        // `grid-template-columns: 100px 1fr minmax(0, 50px); gap: 10px` in 300px.
        let at = laid_out(cx, |_| {
            div()
                .grid()
                .w(px(300.))
                .gap(px(10.))
                .grid_template_columns([
                    GridTrack::Single(TrackSize::fixed(px(100.))),
                    GridTrack::Single(TrackSize::fr(1.)),
                    GridTrack::Single(TrackSize::minmax(
                        TrackMin::Fixed(px(0.).into()),
                        TrackMax::Fixed(px(50.).into()),
                    )),
                ])
                .children([item("a"), item("b"), item("c"), item("d")])
                .into_any_element()
        });
        assert_eq!(at["a"], (0., 0., 100., 10.));
        assert_eq!(at["b"], (110., 0., 130., 10.));
        assert_eq!(at["c"], (250., 0., 50., 10.));
        // A fourth item starts the next row.
        assert_eq!(at["d"], (0., 20., 100., 10.));
    }

    /// `columns: 2; column-gap: 40px` in 440px: each child whole in the first column that holds it, in order, both
    /// as short as they can be, and what follows them under the tallest.
    #[crate::test]
    fn columns_hold_their_children_in_order_and_as_even_as_they_can(cx: &mut TestAppContext) {
        let tall = |name: &'static str, height: f32| {
            div()
                .h(px(height))
                .debug_selector(move || name.into())
                .into_any_element()
        };
        let set = move |columns: crate::Columns, heights: [f32; 4]| {
            let mut list = div().debug_selector(|| "list".into());
            list.style().columns = Some(columns);
            div()
                .w(px(440.))
                .child(
                    list.gap(px(40.)).children(
                        ["a", "b", "c", "d"]
                            .into_iter()
                            .zip(heights)
                            .map(|(name, height)| tall(name, height)),
                    ),
                )
                .child(tall("after", 10.))
                .into_any_element()
        };
        let two = crate::Columns {
            count: Some(2),
            width: None,
        };
        let at = laid_out(cx, move |_| set(two, [30., 30., 30., 50.]));
        assert_eq!(at["a"], (0., 0., 200., 30.));
        assert_eq!(at["b"], (0., 30., 200., 30.));
        assert_eq!(at["c"], (240., 0., 200., 30.));
        assert_eq!(at["d"], (240., 30., 200., 50.));
        assert_eq!(at["list"], (0., 0., 440., 80.));
        assert_eq!(at["after"], (0., 80., 440., 10.));

        // `columns: 140px`: as many of that width as fit, which is two 40px apart.
        let at = laid_out(cx, move |_| {
            set(
                crate::Columns {
                    count: None,
                    width: Some(px(140.).into()),
                },
                [80., 10., 10., 10.],
            )
        });
        assert_eq!(at["a"], (0., 0., 200., 80.));
        assert_eq!(at["b"], (240., 0., 200., 10.));
        assert_eq!(at["d"], (240., 20., 200., 10.));
        assert_eq!(at["list"], (0., 0., 440., 80.));

        // A margin at a break is dropped, as at the end of the last of several; the one column of a narrow list
        // keeps its last child's.
        let with_margins = |width: f32| {
            let mut list = div().debug_selector(|| "list".into());
            list.style().columns = Some(crate::Columns {
                count: None,
                width: Some(px(100.).into()),
            });
            div()
                .flex()
                .flex_col()
                .w(px(width))
                .child(
                    list.children(["a", "b", "c"].map(|name| {
                        div()
                            .h(px(30.))
                            .mb(px(12.))
                            .debug_selector(move || name.into())
                    })),
                )
                .into_any_element()
        };
        let at = laid_out(cx, move |_| with_margins(200.));
        assert_eq!(at["b"], (0., 42., 100., 30.));
        assert_eq!(at["c"], (100., 0., 100., 30.));
        assert_eq!(at["list"], (0., 0., 200., 72.));
        let at = laid_out(cx, move |_| with_margins(150.));
        assert_eq!(at["list"], (0., 0., 150., 126.));
    }

    #[crate::test]
    fn auto_fill_repeats_as_many_tracks_as_fit(cx: &mut TestAppContext) {
        use crate::{GridRepetition, GridTrack, TrackMax, TrackMin, TrackSize};

        // `repeat(auto-fill, minmax(90px, 1fr))` in 320px with a 10px gap: three tracks fit.
        let at = laid_out(cx, |_| {
            div()
                .grid()
                .w(px(320.))
                .gap(px(10.))
                .grid_template_columns([GridTrack::Repeat(
                    GridRepetition::AutoFill,
                    vec![TrackSize::minmax(
                        TrackMin::Fixed(px(90.).into()),
                        TrackMax::Fr(1.),
                    )],
                )])
                .children([item("a"), item("b"), item("c"), item("d")])
                .into_any_element()
        });
        assert_eq!(at["a"], (0., 0., 100., 10.));
        assert_eq!(at["c"], (220., 0., 100., 10.));
        assert_eq!(at["d"], (0., 20., 100., 10.));
    }

    #[crate::test]
    fn lines_and_spans_place_items_and_auto_rows_size_the_rows_they_add(cx: &mut TestAppContext) {
        use crate::{GridTrack, TrackSize};

        let at = laid_out(cx, |_| {
            div()
                .grid()
                .w(px(300.))
                .grid_template_columns([GridTrack::Repeat(
                    crate::GridRepetition::Count(3),
                    vec![TrackSize::fr(1.)],
                )])
                .grid_auto_rows([TrackSize::fixed(px(30.))])
                .children([
                    // `grid-column: 1 / -1`
                    div().col_span_full().debug_selector(|| "across".into()),
                    // `grid-column: span 2`
                    div().col_span(2).debug_selector(|| "two".into()),
                    div().debug_selector(|| "one".into()),
                    // `grid-column: 3; grid-row: 3`
                    div()
                        .col_start(3)
                        .row_start(3)
                        .debug_selector(|| "placed".into()),
                ])
                .into_any_element()
        });
        assert_eq!(at["across"], (0., 0., 300., 30.));
        assert_eq!(at["two"], (0., 30., 200., 30.));
        assert_eq!(at["one"], (200., 30., 100., 30.));
        assert_eq!(at["placed"], (200., 60., 100., 30.));
    }

    #[crate::test]
    fn content_sized_tracks_take_their_items_size(cx: &mut TestAppContext) {
        use crate::{GridTrack, TrackSize};

        // `grid-template-columns: max-content fit-content(50px) auto`
        let at = laid_out(cx, |_| {
            div()
                .grid()
                .w(px(300.))
                .grid_template_columns([
                    GridTrack::Single(TrackSize::max_content()),
                    GridTrack::Single(TrackSize::fit_content(px(50.))),
                    GridTrack::Single(TrackSize::auto()),
                ])
                .children([
                    div()
                        .child(div().w(px(70.)).h(px(10.)))
                        .debug_selector(|| "a".into()),
                    // Two boxes that wrap: at least 40px, 80px laid out without wrapping.
                    div()
                        .flex()
                        .flex_wrap()
                        .children([div().w(px(40.)).h(px(10.)), div().w(px(40.)).h(px(10.))])
                        .debug_selector(|| "b".into()),
                    div()
                        .child(div().w(px(20.)).h(px(10.)))
                        .debug_selector(|| "c".into()),
                ])
                .into_any_element()
        });
        assert_eq!(at["a"], (0., 0., 70., 20.));
        // Its item's width up to the limit, which wraps it.
        assert_eq!(at["b"], (70., 0., 50., 20.));
        // `auto` takes the room left.
        assert_eq!(at["c"], (120., 0., 180., 20.));
    }

    #[crate::test]
    fn justify_items_and_justify_self_align_in_the_inline_axis(cx: &mut TestAppContext) {
        use crate::{AlignItems, GridTrack, TrackSize};

        let at = laid_out(cx, |_| {
            div()
                .w(px(300.))
                .children([
                    div()
                        .grid()
                        .grid_template_columns([GridTrack::Repeat(
                            crate::GridRepetition::Count(2),
                            vec![TrackSize::fixed(px(100.))],
                        )])
                        .justify_items(AlignItems::Center)
                        .children([
                            div()
                                .child(div().w(px(40.)).h(px(10.)))
                                .debug_selector(|| "centred".into()),
                            div()
                                .justify_self(AlignItems::End)
                                .child(div().w(px(40.)).h(px(10.)))
                                .debug_selector(|| "end".into()),
                        ]),
                    // In a block, an automatic width that isn't stretched fits its content.
                    div()
                        .justify_self(AlignItems::Start)
                        .child(div().w(px(40.)).h(px(10.)))
                        .debug_selector(|| "fits".into()),
                    div()
                        .child(div().w(px(40.)).h(px(10.)))
                        .debug_selector(|| "stretched".into()),
                ])
                .into_any_element()
        });
        assert_eq!(at["centred"], (30., 0., 40., 10.));
        assert_eq!(at["end"], (160., 0., 40., 10.));
        assert_eq!(at["fits"], (0., 10., 40., 10.));
        assert_eq!(at["stretched"], (0., 20., 300., 10.));
    }

    /// `container-type: inline-size`: a box takes no width from what it holds, only from what holds it or its own style.
    #[crate::test]
    fn a_size_container_has_no_width_of_its_own(cx: &mut TestAppContext) {
        let at = laid_out(cx, |_| {
            let container = |name: &'static str| {
                let mut container = div().px(px(3.)).debug_selector(move || name.into());
                container.style().contain_inline_size = Some(true);
                container.child(div().w(px(40.)).h(px(10.)))
            };
            div()
                .w(px(300.))
                .children([
                    // Across a block, it is as wide as the block; in a row, only as wide as its edges.
                    div().child(container("block")),
                    div().flex().child(container("row")),
                    div().flex().child(container("grows").flex_1()),
                    div().flex().child(container("least").min_w(px(20.))),
                    div().flex().child(container("said").w(px(50.))),
                    // What it is in, sized by what it holds, isn't widened by it.
                    div().flex().child(
                        div()
                            .debug_selector(|| "around".into())
                            .child(div().w(px(15.)).h(px(10.)))
                            .child(container("in it")),
                    ),
                ])
                .into_any_element()
        });
        assert_eq!(at["block"], (0., 0., 300., 10.));
        assert_eq!(at["row"], (0., 10., 6., 10.));
        assert_eq!(at["grows"], (0., 20., 300., 10.));
        assert_eq!(at["least"], (0., 30., 20., 10.));
        assert_eq!(at["said"], (0., 40., 50., 10.));
        assert_eq!(at["around"], (0., 50., 15., 20.));
        assert_eq!(at["in it"], (0., 60., 15., 10.));
    }

    #[test]
    fn border_widths_to_taffy_are_whole_device_pixels_rounded_down() {
        let border_widths = Edges {
            top: Pixels(0.0).into(),
            right: Pixels(0.4).into(),
            bottom: Pixels(0.5).into(),
            left: Pixels(1.6).into(),
        };
        let taffy_border = border_widths_to_taffy(&border_widths, Pixels(16.0), 1.0);

        assert_eq!(
            taffy_border.top,
            taffy::style::LengthPercentage::length(0.0)
        );
        assert_eq!(
            taffy_border.right,
            taffy::style::LengthPercentage::length(1.0)
        );
        assert_eq!(
            taffy_border.bottom,
            taffy::style::LengthPercentage::length(1.0)
        );
        assert_eq!(
            taffy_border.left,
            taffy::style::LengthPercentage::length(1.0)
        );
    }
}

//! What the kit's overlays share (`lib/dom/overlay.ts`, and what Radix gives them): where one goes beside what opens
//! it, kept on screen as Radix's popper keeps it (floating-ui's `offset`, `shift` with `limitShift`, `flip`, `size` and
//! Radix's `transformOrigin`, in that order); the layers that are open, so Escape and a press outside reach the top one
//! as Radix's `DismissableLayer` has them; and focus kept going round inside one as its `FocusScope` with `loop` does.
//!
//! Popover, HoverCard, Menu, Select and Dialog are drawn with it; each says its own look and what it does with what
//! this module tells it.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, DispatchPhase, Display, Element,
    ElementId, Entity, FocusHandle, Global, GlobalElementId, Hitbox, HitboxBehavior,
    InspectorElementId, IntoElement, KeyDownEvent, KeyUpEvent, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Position, SharedString, Size,
    Style, Subscription, Task, WeakFocusHandle, Window, WindowId, point, px, size,
};

use crate::primitives::handlers::On;
use crate::{
    aria::HasPopup,
    motion::{Pop, Popping},
    primitives::{ActionButton, Button, IconButton, LinkButton},
};
use serde::Deserialize;

/// Which side of what opens it an overlay opens on (`OverlayPlacement`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Placement {
    Above,
    #[default]
    Below,
    Left,
    Right,
}

impl Placement {
    fn opposite(self) -> Placement {
        match self {
            Placement::Above => Placement::Below,
            Placement::Below => Placement::Above,
            Placement::Left => Placement::Right,
            Placement::Right => Placement::Left,
        }
    }

    /// Whether it sits above or below, so it is aligned along x.
    fn vertical(self) -> bool {
        matches!(self, Placement::Above | Placement::Below)
    }
}

/// Which edge of what opens it an overlay lines up with (`OverlayAlign`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Align {
    #[default]
    Start,
    End,
    Center,
}

impl Align {
    fn opposite(self) -> Align {
        match self {
            Align::Start => Align::End,
            Align::End => Align::Start,
            Align::Center => Align::Center,
        }
    }

    /// Radix's transform origin along the edge it is aligned on: `0%`, `100%`, `50%`.
    fn fraction(self) -> f32 {
        match self {
            Align::Start => 0.,
            Align::End => 1.,
            Align::Center => 0.5,
        }
    }
}

/// A box in px, for the arithmetic floating-ui does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn of(bounds: Bounds<Pixels>) -> Rect {
        Rect {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
        }
    }

    pub fn bounds(self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.x), px(self.y)),
            size(px(self.width), px(self.height)),
        )
    }

    fn right(self) -> f32 {
        self.x + self.width
    }

    fn bottom(self) -> f32 {
        self.y + self.height
    }
}

/// How far a box is past each edge of where it may be, as floating-ui's `detectOverflow`: positive past it, negative
/// short of it.
#[derive(Clone, Copy, Debug)]
struct Overflow {
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
}

impl Overflow {
    fn of(rect: Rect, clip: Rect, padding: f32) -> Overflow {
        Overflow {
            top: clip.y - rect.y + padding,
            bottom: rect.bottom() - clip.bottom() + padding,
            left: clip.x - rect.x + padding,
            right: rect.right() - clip.right() + padding,
        }
    }

    fn side(&self, placement: Placement) -> f32 {
        match placement {
            Placement::Above => self.top,
            Placement::Below => self.bottom,
            Placement::Left => self.left,
            Placement::Right => self.right,
        }
    }
}

/// Where an overlay went: its box, the side and alignment it ended up with, the room it has there (Radix's
/// `--radix-popper-available-width` and `-height`), and where it grows from (`--radix-popper-transform-origin`), as
/// fractions of its own size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub rect: Rect,
    pub placement: Placement,
    pub align: Align,
    pub available: Size<Pixels>,
    pub origin: Point<f32>,
}

/// What an overlay is placed by: its side and alignment, how far from what opens it (`sideOffset`), how far it keeps
/// from the edges of where it may be (`collisionPadding`), and where that is: the viewport, or the box it is kept in
/// (`OverlayBoundary`), within it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placing {
    pub placement: Placement,
    pub align: Align,
    pub offset: f32,
    pub padding: f32,
}

impl Placing {
    /// The kit's: 6 px from what opens it, 8 px from the edges.
    pub fn new(placement: Placement, align: Align) -> Placing {
        Placing {
            placement,
            align,
            offset: 6.,
            padding: 8.,
        }
    }

    pub fn offset(mut self, offset: f32) -> Placing {
        self.offset = offset;
        self
    }
}

/// floating-ui's `computeCoordsFromPlacement`, then `offset`: the box beside `anchor`.
fn beside(
    anchor: Rect,
    floating: Size<f32>,
    placement: Placement,
    align: Align,
    gap: f32,
) -> Point<f32> {
    let common_x = anchor.x + anchor.width / 2. - floating.width / 2.;
    let common_y = anchor.y + anchor.height / 2. - floating.height / 2.;
    let mut at = match placement {
        Placement::Above => point(common_x, anchor.y - floating.height - gap),
        Placement::Below => point(common_x, anchor.bottom() + gap),
        Placement::Right => point(anchor.right() + gap, common_y),
        Placement::Left => point(anchor.x - floating.width - gap, common_y),
    };
    let sign = match align {
        Align::Start => -1.,
        Align::End => 1.,
        Align::Center => 0.,
    };
    if placement.vertical() {
        at.x += (anchor.width / 2. - floating.width / 2.) * sign;
    } else {
        at.y += (anchor.height / 2. - floating.height / 2.) * sign;
    }
    at
}

/// `shift` along the edge it is aligned on, as far as `limitShift` lets it: never so far it leaves what opens it.
fn shifted(
    at: Point<f32>,
    anchor: Rect,
    floating: Size<f32>,
    placement: Placement,
    clip: Rect,
    padding: f32,
) -> Point<f32> {
    let rect = Rect {
        x: at.x,
        y: at.y,
        width: floating.width,
        height: floating.height,
    };
    let overflow = Overflow::of(rect, clip, padding);
    let clamp = |lowest: f32, value: f32, highest: f32| lowest.max(value.min(highest));
    let mut at = at;
    if placement.vertical() {
        at.x = clamp(at.x + overflow.left, at.x, at.x - overflow.right);
        at.x = at.x.clamp(anchor.x - floating.width, anchor.right());
    } else {
        at.y = clamp(at.y + overflow.top, at.y, at.y - overflow.bottom);
        at.y = at.y.clamp(anchor.y - floating.height, anchor.bottom());
    }
    at
}

/// How far it is past the edges along the edge it is aligned on, in the order floating-ui's `getAlignmentSides` gives.
fn alignment_overflows(
    overflow: Overflow,
    anchor: Rect,
    floating: Size<f32>,
    placement: Placement,
    align: Align,
) -> [f32; 2] {
    let (main, other) = if placement.vertical() {
        let main_is_right = align == Align::Start;
        let flip = anchor.width > floating.width;
        match main_is_right != flip {
            true => (overflow.right, overflow.left),
            false => (overflow.left, overflow.right),
        }
    } else {
        let main_is_bottom = align == Align::Start;
        let flip = anchor.height > floating.height;
        match main_is_bottom != flip {
            true => (overflow.bottom, overflow.top),
            false => (overflow.top, overflow.bottom),
        }
    };
    [main, other]
}

/// Shuts what is open as its window leaves the front, another app or window having come to it, as a browser's page loses
/// its focus: for a menu or a select, which hold the keys and the pointer while they are open. Held for as long.
pub(super) fn leaves<T: 'static>(
    kept: &Entity<T>,
    changer: &Changer,
    window: &mut Window,
    cx: &mut App,
) -> Subscription {
    let changer = changer.clone();
    kept.update(cx, |_, cx| {
        cx.observe_window_activation(window, move |_, window, cx| {
            if !window.is_window_active() {
                let changer = changer.clone();
                // Apart, as what it changes may be drawn from what hears this.
                window.defer(cx, move |window, cx| changer.change(false, window, cx));
            }
        })
    })
}

#[cfg(test)]
fn place(
    anchor: Rect,
    floating: Size<f32>,
    clip: Rect,
    placing: Placing,
    scale_factor: f32,
) -> Placed {
    place_in(anchor, floating, clip, false, placing, scale_factor)
}

/// Where an overlay of `floating`'s size goes beside `anchor`, kept within `clip`, as Radix's popper places it:
/// beside it, offset; shifted along it to stay inside, but never off it; flipped to the other side (and then the other
/// alignment) where it doesn't fit, or, where nothing fits, where it fits best; and rounded to the device's pixels.
/// `bounded`: `clip` is an [`OverlayBoundary`]'s sides.
fn place_in(
    anchor: Rect,
    floating: Size<f32>,
    clip: Rect,
    bounded: bool,
    placing: Placing,
    scale_factor: f32,
) -> Placed {
    let Placing {
        placement,
        align,
        offset,
        padding,
    } = placing;
    let tries: Vec<(Placement, Align)> = match align {
        Align::Center => vec![(placement, align), (placement.opposite(), align)],
        _ => vec![
            (placement, align),
            (placement, align.opposite()),
            (placement.opposite(), align),
            (placement.opposite(), align.opposite()),
        ],
    };
    let at_for = |(placement, align): (Placement, Align)| {
        let at = beside(anchor, floating, placement, align, offset);
        shifted(at, anchor, floating, placement, clip, padding)
    };
    let overflows_for = |(placement, align): (Placement, Align), at: Point<f32>| {
        let rect = Rect {
            x: at.x,
            y: at.y,
            width: floating.width,
            height: floating.height,
        };
        let overflow = Overflow::of(rect, clip, padding);
        let [a, b] = alignment_overflows(overflow, anchor, floating, placement, align);
        [overflow.side(placement), a, b]
    };

    let mut tried: Vec<((Placement, Align), [f32; 3])> = Vec::new();
    let mut chosen = None;
    for &one in &tries {
        let at = at_for(one);
        let overflows = overflows_for(one, at);
        if overflows.iter().all(|side| *side <= 0.) {
            chosen = Some(one);
            break;
        }
        tried.push((one, overflows));
    }
    let chosen = chosen.unwrap_or_else(|| {
        // Those that fit on their side, the one past its alignment edge least; else the one past every edge least.
        let mut fitting: Vec<_> = tried.iter().filter(|(_, o)| o[0] <= 0.).collect();
        // The web's boundary is the whole box, shorter than the menu, so none fits it on its side: the one past its
        // edges least, the first asked for where they are level. Its height isn't kept to here (`boundary`).
        let past = |o: &[f32; 3]| match bounded {
            true => o[1].max(0.) + o[2].max(0.),
            false => o[1],
        };
        fitting.sort_by(|a, b| past(&a.1).total_cmp(&past(&b.1)));
        if let Some((one, _)) = fitting.first() {
            return *one;
        }
        let mut best: Vec<_> = tried
            .iter()
            .map(|(one, o)| (*one, o.iter().filter(|o| **o > 0.).sum::<f32>()))
            .collect();
        best.sort_by(|a, b| a.1.total_cmp(&b.1));
        best.first()
            .map(|(one, _)| *one)
            .unwrap_or((placement, align))
    });
    let (placement, align) = chosen;
    let at = at_for(chosen);
    let rect = Rect {
        x: at.x,
        y: at.y,
        width: floating.width,
        height: floating.height,
    };

    // `size`: the room it has, with shift on along its alignment edge.
    let overflow = Overflow::of(rect, clip, padding);
    let most_height = floating.height - overflow.top - overflow.bottom;
    let most_width = floating.width - overflow.left - overflow.right;
    let available = if placement.vertical() {
        let height_side = overflow.side(placement);
        size(most_width, (floating.height - height_side).min(most_height))
    } else {
        let height_side = if align == Align::End {
            overflow.top
        } else {
            overflow.bottom
        };
        let width_side = overflow.side(placement);
        size(
            (floating.width - width_side).min(most_width),
            (floating.height - height_side).min(most_height),
        )
    };
    let available = if placement.vertical() {
        available
    } else {
        // Shift is along y for a side placement, so all the height is its.
        size(available.width, most_height)
    };

    // Radix's `transformOrigin` with no arrow: the edge facing what opened it, at its alignment.
    let origin = match placement {
        Placement::Below => point(align.fraction(), 0.),
        Placement::Above => point(align.fraction(), 1.),
        Placement::Right => point(0., align.fraction()),
        Placement::Left => point(1., align.fraction()),
    };
    let round = |value: f32| (value * scale_factor).round() / scale_factor;
    Placed {
        rect: Rect {
            x: round(rect.x),
            y: round(rect.y),
            ..rect
        },
        placement,
        align,
        available: size(px(available.width.max(0.)), px(available.height.max(0.))),
        origin,
    }
}

/// An overlay's box beside what opened it: its child laid out at its own size, placed by [`place_in`], and drawn at
/// `scale` about where it grows from, as `transform: scale()` about `--radix-popper-transform-origin`. It takes no
/// room where it is in the tree; draw it in a `deferred`.
pub struct Anchored {
    anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    placing: Placing,
    clip: Option<Bounds<Pixels>>,
    scale: f32,
    moved: Option<Popping>,
    grows_from: Option<f32>,
    placed: Rc<Cell<Option<Placed>>>,
    layer: Option<Layer>,
    inert: bool,
    child: AnyElement,
}

impl Anchored {
    /// `child` beside the box `anchor` holds as it is drawn: what opened it, measured by [`Trigger`] this frame.
    pub fn new(
        anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
        placing: Placing,
        child: impl IntoElement,
    ) -> Anchored {
        Anchored {
            anchor,
            placing,
            clip: boundary(),
            scale: 1.,
            moved: None,
            grows_from: None,
            placed: Rc::new(Cell::new(None)),
            layer: None,
            inert: false,
            child: child.into_any_element(),
        }
    }

    /// Takes no pointer, as a panel shutting does (`pointer-events: none`): what is under it is pressed through it.
    pub fn inert(mut self, inert: bool) -> Anchored {
        self.inert = inert;
        self
    }

    /// Popping about where it grows from.
    pub fn pop(mut self, pop: &Pop) -> Anchored {
        self.scale = pop.scale;
        self.moved = pop.moved.clone();
        self
    }

    /// Grows from its own top, `inset` in from its right edge, rather than from what opened it.
    pub fn grows_from_top_right(mut self, inset: Option<f32>) -> Anchored {
        self.grows_from = inset;
        self
    }

    /// Where it went, each frame, for the room its content may take next.
    pub fn placed(mut self, placed: Rc<Cell<Option<Placed>>>) -> Anchored {
        self.placed = placed;
        self
    }

    /// The layer it is: what is drawn inside it is opened from it, and its box is where a press is inside it.
    pub fn layer(mut self, layer: Option<Layer>) -> Anchored {
        self.layer = layer;
        self
    }
}

/// A box as it was last drawn, once it has been.
type Drawn = Rc<Cell<Option<Bounds<Pixels>>>>;

thread_local! {
    /// The boxes overlays are kept in, the innermost last: read as an overlay renders.
    static BOUNDARIES: RefCell<Vec<Drawn>> = const { RefCell::new(Vec::new()) };
}

/// The boxes and the layer what is drawn now is in, for a part drawn again with nothing around it drawn (`css::kept`).
#[derive(Clone)]
pub(crate) struct Within {
    boundaries: Vec<Drawn>,
    /// Where the innermost box was: read as an overlay renders, it says nothing as it changes.
    boundary: Option<Bounds<Pixels>>,
    layers: Vec<u64>,
}

impl PartialEq for Within {
    fn eq(&self, other: &Within) -> bool {
        self.boundary == other.boundary
            && self.layers == other.layers
            && self.boundaries.len() == other.boundaries.len()
            && (self.boundaries.iter().zip(&other.boundaries))
                .all(|(one, other)| Rc::ptr_eq(one, other))
    }
}

impl Within {
    pub(crate) fn now() -> Within {
        let boundaries = BOUNDARIES.with_borrow(Vec::clone);
        Within {
            boundary: boundaries.last().and_then(|kept| kept.get()),
            boundaries,
            layers: CURRENT.with_borrow(Vec::clone),
        }
    }

    pub(crate) fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        let boundaries = BOUNDARIES.replace(self.boundaries.clone());
        let layers = CURRENT.replace(self.layers.clone());
        let made = f();
        BOUNDARIES.set(boundaries);
        CURRENT.set(layers);
        made
    }
}

/// The box an overlay rendered now is kept in, where a part round it keeps one ([`OverlayBoundary`]).
pub(crate) fn boundary() -> Option<Bounds<Pixels>> {
    let kept = BOUNDARIES.with(|kept| kept.borrow().last().and_then(|kept| kept.get()))?;
    // Its sides alone: a row is shorter than any menu it opens, which stands under it whatever the row's height.
    Some(Bounds::new(
        point(kept.origin.x, px(0.)),
        size(kept.size.width, Pixels::MAX),
    ))
}

/// `child`, whose overlays keep within a box of the page (the web's `OverlayBoundary`): shifted into it, and narrowed
/// where it is narrower than they are. The box is the one last drawn.
pub struct OverlayBoundary {
    kept: Rc<Cell<Option<Bounds<Pixels>>>>,
    child: AnyElement,
}

impl OverlayBoundary {
    pub fn new(kept: Rc<Cell<Option<Bounds<Pixels>>>>, child: impl IntoElement) -> OverlayBoundary {
        OverlayBoundary {
            kept,
            child: child.into_any_element(),
        }
    }
}

impl Element for OverlayBoundary {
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
        BOUNDARIES.with(|kept| kept.borrow_mut().push(self.kept.clone()));
        let laid = self.child.request_layout(window, cx);
        BOUNDARIES.with(|kept| kept.borrow_mut().pop());
        (laid, ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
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

impl Element for Anchored {
    type RequestLayoutState = LayoutId;
    type PrepaintState = Option<Placed>;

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
    ) -> (LayoutId, LayoutId) {
        let child = within(self.layer.as_ref(), || {
            self.child.request_layout(window, cx)
        });
        let style = Style {
            position: Position::Absolute,
            display: Display::Flex,
            ..Style::default()
        };
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        child: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Placed> {
        let laid = window.layout_bounds(*child);
        let viewport = Bounds::new(Point::default(), window.viewport_size());
        let clip = match self.clip {
            Some(clip) => clip.intersect(&viewport),
            None => viewport,
        };
        // Until what opened it has been drawn, it has nowhere to go: it waits a frame, unseen.
        let Some(anchor) = self.anchor.get() else {
            window.request_animation_frame();
            return None;
        };
        let placed = place_in(
            Rect::of(anchor),
            size(f32::from(laid.size.width), f32::from(laid.size.height)),
            Rect::of(clip),
            self.clip.is_some(),
            self.placing,
            window.scale_factor(),
        );
        if self.placed.get().map(|was| was.available) != Some(placed.available) {
            // The room it has changed what its content may take: lay it out again with it.
            window.request_animation_frame();
        }
        self.placed.set(Some(placed));
        if let Some(layer) = &self.layer {
            layer.bounds.set(Some(scaled_rect(placed, self.scale)));
        }
        let offset = point(px(placed.rect.x), px(placed.rect.y)) - laid.origin;
        let origin = self.origin(placed);
        let scale = self.scale;
        within(self.layer.as_ref(), || {
            let prepaint = |window: &mut Window| {
                // What the overlay covers is its own: the page under it takes no pointer.
                let covered = (!self.inert).then(|| {
                    window.insert_hitbox(placed.rect.bounds(), HitboxBehavior::BlockMouse)
                });
                // Nor does what is in it, shutting: masked away as it says where it is pressed, it is still painted whole.
                let mask = self.inert.then(ContentMask::default);
                window.within_hitbox(covered.as_ref(), |window| {
                    window.with_content_mask(mask, |window| {
                        window.with_element_offset(offset, |window| self.child.prepaint(window, cx))
                    })
                })
            };
            match &self.moved {
                Some(moved) => moved.prepaint(placed.rect.bounds(), origin, window, prepaint),
                None => window.with_paint_scale(scale, origin, prepaint),
            }
        });
        Some(placed)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        placed: &mut Option<Placed>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(placed) = *placed else {
            return;
        };
        if let Some(layer) = &self.layer {
            layer.listen(window);
        }
        let origin = self.origin(placed);
        let scale = self.scale;
        within(self.layer.as_ref(), || {
            let bounds = placed.rect.bounds();
            window.with_paint_corner(bounds.origin, |window| {
                let child = &mut self.child;
                match &self.moved {
                    Some(moved) => {
                        moved.paint(bounds, origin, window, |window| child.paint(window, cx))
                    }
                    None => {
                        window.with_paint_scale(scale, origin, |window| child.paint(window, cx))
                    }
                }
            })
        });
    }
}

impl Anchored {
    /// Where it grows from, in the window.
    fn origin(&self, placed: Placed) -> Point<Pixels> {
        match self.grows_from {
            Some(inset) => point(
                px(placed.rect.x + placed.rect.width - inset),
                px(placed.rect.y),
            ),
            None => origin_of(placed),
        }
    }
}

/// Where an overlay grows from, in the window.
fn origin_of(placed: Placed) -> Point<Pixels> {
    point(
        px(placed.rect.x + placed.rect.width * placed.origin.x),
        px(placed.rect.y + placed.rect.height * placed.origin.y),
    )
}

/// The box an overlay is drawn in at `scale` about where it grows from.
fn scaled_rect(placed: Placed, scale: f32) -> Bounds<Pixels> {
    let origin = origin_of(placed);
    let rect = placed.rect.bounds();
    let map = |at: Point<Pixels>| origin + (at - origin) * scale;
    Bounds::from_corners(map(rect.origin), map(rect.bottom_right()))
}

/// A handler of what the pointer or a key does to what opens an overlay.
pub type OnEvent<Event> = Rc<dyn Fn(&Event, &mut Window, &mut App)>;

/// A flag kept across frames and read where it is set.
type Flag = Rc<Cell<bool>>;

/// What opens an overlay, as drawn: its child as it is, laid out as it would be without it (no box of its own, as
/// Radix's `asChild` puts the trigger's handlers on the child itself), its border box kept in `anchor` as it is laid
/// out, for the overlay it opens to be placed beside in the same frame, and the pointer and keys on it heard.
pub struct Trigger {
    /// Named, it keeps whether the pointer is over it and holds it down across frames itself, unless told where.
    id: Option<ElementId>,
    kept: bool,
    /// Followed from round its child: whether focus is anywhere in it.
    around: Option<FocusHandle>,
    child: AnyElement,
    anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    hovered: Rc<Cell<bool>>,
    pressed: Rc<Cell<bool>>,
    on_press: Option<OnEvent<MouseDownEvent>>,
    on_click: Option<OnEvent<MouseUpEvent>>,
    on_hover: Option<On<bool>>,
    on_key_down: Option<OnEvent<KeyDownEvent>>,
    on_key_up: Option<OnEvent<KeyUpEvent>>,
}

impl Trigger {
    /// `child`, measured into `anchor`.
    pub fn new(child: impl IntoElement, anchor: Rc<Cell<Option<Bounds<Pixels>>>>) -> Trigger {
        Trigger {
            id: None,
            kept: false,
            around: None,
            child: child.into_any_element(),
            anchor,
            hovered: Rc::new(Cell::new(false)),
            pressed: Rc::new(Cell::new(false)),
            on_press: None,
            on_click: None,
            on_hover: None,
            on_key_down: None,
            on_key_up: None,
        }
    }

    /// Where it keeps whether the pointer is over it and holds it down, across frames: the overlay's own.
    pub fn kept(mut self, hovered: Rc<Cell<bool>>, pressed: Rc<Cell<bool>>) -> Trigger {
        self.hovered = hovered;
        self.pressed = pressed;
        self.kept = true;
        self
    }

    /// The handle that says whether focus is anywhere in its child (`contains_focused`), whatever takes it there.
    pub fn around(mut self, focus: &FocusHandle) -> Trigger {
        self.around = Some(focus.clone());
        self
    }

    /// Names it, so it keeps whether the pointer is over it and holds it down across frames: a press survives the
    /// frames drawn while the button is down (the part under it shows itself held).
    pub fn id(mut self, id: impl Into<ElementId>) -> Trigger {
        self.id = Some(id.into());
        self
    }

    /// The main button pressed on it (`pointerdown`).
    pub fn on_press(
        mut self,
        on: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Trigger {
        self.on_press = Some(Rc::new(on));
        self
    }

    /// The main button pressed and let go on it (a pointer's `click`).
    pub fn on_click(
        mut self,
        on: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
    ) -> Trigger {
        self.on_click = Some(Rc::new(on));
        self
    }

    /// The pointer comes onto it (`true`) or leaves it (`false`).
    pub fn on_hover(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Trigger {
        self.on_hover = Some(Rc::new(on));
        self
    }

    /// A key goes down with focus in it, as it bubbles.
    pub fn on_key_down(
        mut self,
        on: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Trigger {
        self.on_key_down = Some(Rc::new(on));
        self
    }

    /// A key comes up with focus in it, as it bubbles.
    pub fn on_key_up(
        mut self,
        on: impl Fn(&KeyUpEvent, &mut Window, &mut App) + 'static,
    ) -> Trigger {
        self.on_key_up = Some(Rc::new(on));
        self
    }
}

impl Element for Trigger {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        self.id.clone()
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
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        if let Some(id) = id.filter(|_| !self.kept) {
            let fresh = (self.hovered.clone(), self.pressed.clone());
            let (hovered, pressed) =
                window.with_element_state(id, |kept: Option<(Flag, Flag)>, _| {
                    let kept = kept.unwrap_or(fresh);
                    (kept.clone(), kept)
                });
            self.hovered = hovered;
            self.pressed = pressed;
        }
        // Where it is drawn, under any scale it is drawn at, as a browser's `getBoundingClientRect` gives it.
        self.anchor
            .set(Some(window.paint_scale().map_bounds(bounds)));
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        if let Some(around) = &self.around {
            window.set_focus_handle(around, cx);
        }
        window.within_hitbox(Some(&hitbox), |window| self.child.prepaint(window, cx));
        hitbox
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(on_hover) = self.on_hover.clone() {
            let (hitbox, hovered) = (hitbox.clone(), self.hovered.clone());
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                let now = hitbox.is_hovered(window);
                if phase == DispatchPhase::Bubble && now != hovered.get() {
                    hovered.set(now);
                    on_hover(now, window, cx);
                }
            });
        }
        if self.on_press.is_some() || self.on_click.is_some() {
            let (on_click, hitbox_up, pressed) =
                (self.on_click.clone(), hitbox.clone(), self.pressed.clone());
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    let was = pressed.replace(false);
                    if let Some(on_click) = on_click
                        .as_ref()
                        .filter(|_| was && hitbox_up.is_hovered(window))
                    {
                        on_click(event, window, cx);
                    }
                }
            });
        }
        if let Some(on_key_down) = self.on_key_down.clone() {
            window.on_key_event(move |event: &KeyDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    on_key_down(event, window, cx);
                }
            });
        }
        if let Some(on_key_up) = self.on_key_up.clone() {
            window.on_key_event(move |event: &KeyUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    on_key_up(event, window, cx);
                }
            });
        }
        self.child.paint(window, cx);
        // Listened for after the child, so heard before it: what this prevents is the focus the press would give the child.
        if self.on_press.is_some() || self.on_click.is_some() {
            let (on_press, hitbox_down, pressed) =
                (self.on_press.clone(), hitbox.clone(), self.pressed.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.button == MouseButton::Left
                    && hitbox_down.is_hovered(window)
                {
                    pressed.set(true);
                    if let Some(on_press) = &on_press {
                        on_press(event, window, cx);
                    }
                }
            });
        }
    }
}

/// What opens an overlay, with the overlay drawn over everything else when it shows: `child` laid out as it is,
/// and `overlay` laid out on its own in the window and drawn after the page, at `priority` (the overlay's `z-index`).
/// Keys from inside the overlay go up through this part to the page, never through `child`, as a portal's do.
pub struct WithOverlay {
    id: ElementId,
    child: AnyElement,
    overlay: Option<AnyElement>,
    /// Whether that was given to the window, to be drawn over it.
    opened: bool,
    priority: usize,
}

impl WithOverlay {
    /// `id`: its component's, by which it is the same overlay from frame to frame.
    pub fn new(
        id: impl Into<ElementId>,
        child: impl IntoElement,
        overlay: Option<AnyElement>,
        priority: i32,
    ) -> WithOverlay {
        WithOverlay {
            id: id.into(),
            child: child.into_any_element(),
            overlay,
            opened: false,
            priority: priority.max(0) as usize,
        }
    }
}

impl Element for WithOverlay {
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
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        // What is over the window was given to it.
        !self.opened && self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
        if let Some(overlay) = self.overlay.take() {
            self.opened = true;
            // One handle for as long as it is open: what asked whether the focus is in it asks the same the next frame, where
            // another each frame would have it drawn anew by every letter written in it.
            let within = window
                .use_passing_state((self.id.clone(), "overlay"), cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone();
            let mut overlay =
                Layered(overlay, within, crate::observe::Layer::over()).into_any_element();
            // Laid out in the window, as a portal's content is laid out in the page's body.
            let viewport = window.viewport_size();
            // Outside the story's root, as a portal is: no state forced on it reaches what it holds, nor does what the
            // part that opens it stands in.
            super::retheme::outside(cx, |cx| {
                crate::forced::outside(|| {
                    crate::css::at_the_root(|| {
                        overlay.layout_as_root(
                            size(
                                AvailableSpace::Definite(viewport.width),
                                AvailableSpace::Definite(viewport.height),
                            ),
                            window,
                            cx,
                        )
                    })
                })
            });
            window.defer_draw(overlay, Point::default(), self.priority, None);
        }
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

// ---- What opens an overlay ----

/// What an overlay tells what opens it, as Radix's trigger props it onto its child (`asChild`): that it opens one
/// (`aria-haspopup`), whether it is open (`aria-expanded`), what describes it (`aria-describedby`: a tooltip's words),
/// and the focus handle to take as its own, which the overlay gives focus back to as it shuts.
#[derive(Clone)]
pub struct Opening {
    pub popup: Option<HasPopup>,
    pub expanded: Option<bool>,
    pub description: Option<SharedString>,
    pub focus: FocusHandle,
}

/// A part that can open an overlay: it says what [`Opening`] tells it, on its own node.
pub trait Opener: 'static {
    /// The part as it opens the overlay, and whether it took the focus handle (focus can go back to it).
    fn opening(self, opening: Opening) -> (AnyElement, bool);
}

/// An [`Opener`] that is pressed: it takes the focus, so the keyboard reaches it and what it opens, and gives it back as that
/// goes. A menu, a popover and a disclosure are opened by one; a part drawn already, which can do none of it, only by what
/// comes of pointing at it.
pub trait Presses: Opener {}

impl Presses for Button {}
impl Presses for ActionButton {}
impl Presses for IconButton {}
impl Presses for LinkButton {}
impl Presses for OpenWith {}

impl Opener for Button {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        let mut button = self.track_focus(&opening.focus);
        if let Some(popup) = opening.popup {
            button = button.has_popup(popup);
        }
        if let Some(expanded) = opening.expanded {
            button = button.expanded(expanded);
        }
        if let Some(description) = opening.description {
            button = button.description(description);
        }
        (button.into_any_element(), true)
    }
}

impl Opener for ActionButton {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        let mut button = self.track_focus(&opening.focus);
        if let Some(popup) = opening.popup {
            button = button.has_popup(popup);
        }
        if let Some(expanded) = opening.expanded {
            button = button.expanded(expanded);
        }
        if let Some(description) = opening.description {
            button = button.description(description);
        }
        (button.into_any_element(), true)
    }
}

/// An icon button has no description of its own: its tooltip is its label, which is already its name. What an overlay
/// says of it otherwise (a hover card's words) describes it.
impl Opener for IconButton {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        let name = self.name();
        let mut button = self.track_focus(&opening.focus);
        if let Some(description) = opening.description.filter(|said| *said != name) {
            button = button.description(description);
        }
        if let Some(popup) = opening.popup {
            button = button.has_popup(popup);
        }
        if let Some(expanded) = opening.expanded {
            button = button.expanded(expanded);
        }
        (button.into_any_element(), true)
    }
}

impl Opener for LinkButton {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        let mut link = self.track_focus(&opening.focus);
        if let Some(popup) = opening.popup {
            link = link.has_popup(popup);
        }
        if let Some(expanded) = opening.expanded {
            link = link.expanded(expanded);
        }
        if let Some(description) = opening.description {
            link = link.description(description);
        }
        (link.into_any_element(), true)
    }
}

/// Anything else opens it as it is: it says nothing of the overlay, and focus isn't given back to it, as Radix's
/// `trigger.focus()` does nothing on what can't be focused.
impl Opener for AnyElement {
    fn opening(self, _: Opening) -> (AnyElement, bool) {
        (self, false)
    }
}

/// A part that makes itself as what opens an overlay, told what [`Opening`] says: for a part of the kit's own that
/// takes the focus handle and the description itself.
pub struct OpenWith(pub Box<dyn FnOnce(Opening) -> (AnyElement, bool)>);

impl Opener for OpenWith {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        (self.0)(opening)
    }
}

/// An opener kept until the overlay draws it.
pub type MakeOpener = Box<dyn FnOnce(Opening) -> (AnyElement, bool)>;

/// `opener`, to be drawn later.
pub fn opener(opener: impl Opener) -> MakeOpener {
    Box::new(move |opening| opener.opening(opening))
}

/// What an overlay keeps across frames: open, where it isn't controlled; its layer while it is open; where what opens
/// it was drawn and where it went; and what focus did.
pub struct Kept {
    /// Open, where nothing outside says (`defaultOpen`, then its own changes).
    pub own: bool,
    pub layer: Option<Layer>,
    /// Whether it was open as last drawn.
    pub was: bool,
    pub anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub placed: Rc<Cell<Option<Placed>>>,
    pub hovered: Rc<Cell<bool>>,
    pub pressed: Rc<Cell<bool>>,
    /// Focus went into it as it opened, so it gives focus back as it shuts.
    pub took_focus: bool,
    /// It has shut and gives focus back once it has left, as Radix's focus scope does as it unmounts.
    pub giving_back: bool,
    /// It shut from a press outside, which keeps where focus went.
    pub interacted_outside: bool,
    /// What had focus as it shut.
    pub left: Option<FocusHandle>,
    /// Focus was put elsewhere as it left: put down since, it isn't given back.
    pub moved_on: bool,
    /// A timer under way: dropped, it is cancelled.
    pub timer: Option<Task<()>>,
    /// Opened by pointing at what opens it.
    pub pointed: bool,
    /// What opens it took the focus handle it was given, so focus can go back to it.
    pub trigger_tracks: bool,
}

impl Kept {
    pub fn new(own: bool) -> Kept {
        Kept {
            own,
            layer: None,
            was: false,
            anchor: Rc::new(Cell::new(None)),
            placed: Rc::new(Cell::new(None)),
            hovered: Rc::new(Cell::new(false)),
            pressed: Rc::new(Cell::new(false)),
            took_focus: false,
            giving_back: false,
            interacted_outside: false,
            left: None,
            moved_on: false,
            timer: None,
            pointed: false,
            trigger_tracks: false,
        }
    }

    /// What its overlay `id` keeps, open at first as `default_open` says.
    pub fn of(
        id: &ElementId,
        default_open: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Kept> {
        window.use_keyed_state((id.clone(), "kept"), cx, move |_, _| {
            Kept::new(default_open)
        })
    }

    /// [`Self::of`], for one open only while it is pointed at or focused: hidden with what it is in, it is shut.
    pub fn passing(
        id: &ElementId,
        default_open: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Kept> {
        window.use_passing_state((id.clone(), "kept"), cx, move |_, _| {
            Kept::new(default_open)
        })
    }
}

/// How an overlay's openness changed since it was last drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Opened,
    Shut,
    Same,
}

/// Follows an overlay as it renders, `open` or not: opens its layer as it opens (from the layer being drawn, as what
/// opens it is drawn inside it), with `on_escape`, and drops it as it shuts.
pub fn follow(
    kept: &Entity<Kept>,
    open: bool,
    on_escape: OnEscape,
    window: &mut Window,
    cx: &mut App,
) -> Change {
    let was = kept.read(cx).was;
    let parent = current_layer();
    // What the layer does as it closes keeps `kept`, which keeps the layer: so what holds it open is apart, and goes as
    // the overlay is taken off the page, open or not.
    let id = ElementId::NamedInteger("layer".into(), kept.entity_id().as_u64());
    let held = window.use_passing_state(id, cx, |_, _| None::<Rc<()>>);
    // Drawn again, still open, after it was off the page: its layer went with it.
    let was = was && (!open || held.read(cx).is_some());
    match (was, open) {
        (false, true) => {
            let mut layer = Layer::open(parent, on_escape, window, cx);
            let alive = layer.alive.take();
            held.update(cx, |held, _| *held = alive);
            kept.update(cx, |kept, _| {
                kept.layer = Some(layer);
                kept.was = true;
                kept.interacted_outside = false;
            });
            Change::Opened
        }
        (true, false) => {
            held.update(cx, |held, _| *held = None);
            kept.update(cx, |kept, _| {
                kept.layer = None;
                kept.was = false;
                kept.timer = None;
            });
            Change::Shut
        }
        (true, true) => {
            if let Some(layer) = kept.read(cx).layer.clone() {
                layer.on_escape(on_escape, cx);
            }
            Change::Same
        }
        (false, false) => Change::Same,
    }
}

/// Runs `f` once the frame being drawn is on screen, as Radix's focus moves run after the content mounts.
pub fn after_frame(window: &Window, cx: &mut App, f: impl FnOnce(&mut Window, &mut App) + 'static) {
    window.defer(cx, f);
}

/// Opens or shuts an overlay: its own state where nothing outside holds it (`open` is `None`), and the consumer told,
/// only of a change, as Radix's `useControllableState` tells it.
#[derive(Clone)]
pub struct Changer {
    pub kept: Entity<Kept>,
    pub open: Option<bool>,
    pub on_open_change: Option<OnOpenChange>,
}

impl Changer {
    pub fn new(
        kept: &Entity<Kept>,
        open: Option<bool>,
        on_open_change: Option<OnOpenChange>,
    ) -> Changer {
        Changer {
            kept: kept.clone(),
            open,
            on_open_change,
        }
    }

    pub fn shown(&self, cx: &App) -> bool {
        self.open.unwrap_or(self.kept.read(cx).own)
    }

    pub fn change(&self, next: bool, window: &mut Window, cx: &mut App) {
        if next == self.shown(cx) {
            // Held from outside, its own state still follows: let go, it is what was asked for last, not what was
            // asked for before it was held.
            if self.open.is_some() {
                self.kept.update(cx, |kept, _| kept.own = next);
            }
            return;
        }
        self.kept.update(cx, |kept, _| {
            kept.timer = None;
            kept.own = next;
        });
        if let Some(on) = &self.on_open_change {
            on(next, window, cx);
        }
        window.refresh();
    }

    /// Opens or shuts it after `delay`, unless something else happens first; `pointed` marks it opened by pointing.
    pub fn later(
        &self,
        next: bool,
        delay: Duration,
        pointed: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let this = self.clone();
        let task = window.spawn(cx, async move |cx| {
            cx.background_executor().timer(delay).await;
            cx.update(|window, cx| {
                if pointed {
                    this.kept.update(cx, |kept, _| kept.pointed = true);
                }
                // Its owner may hold it shut and still want it open: told all the same, as the web's is.
                if this.open == Some(next)
                    && let Some(on) = &this.on_open_change
                {
                    on(next, window, cx);
                }
                this.change(next, window, cx);
            })
            .ok();
        });
        self.kept.update(cx, |kept, _| kept.timer = Some(task));
    }

    /// Cancels what [`Changer::later`] would do.
    pub fn cancel(&self, cx: &mut App) {
        self.kept.update(cx, |kept, _| kept.timer = None);
    }
}

/// A press outside an overlay, as its `onInteractOutside` hears it: prevent its default and it stays open.
pub struct Outside {
    pub at: Point<Pixels>,
    prevented: bool,
}

impl Outside {
    pub fn new(at: Point<Pixels>) -> Outside {
        Outside {
            at,
            prevented: false,
        }
    }

    pub fn prevent_default(&mut self) {
        self.prevented = true;
    }

    pub fn default_prevented(&self) -> bool {
        self.prevented
    }
}

/// A consumer's `onEscapeKeyDown`.
pub type OnEscapeKeyDown = Rc<dyn Fn(&mut EscapeKey, &mut Window, &mut App)>;
/// A consumer's `onInteractOutside`.
pub type OnInteractOutside = Rc<dyn Fn(&mut Outside, &mut Window, &mut App)>;
/// A consumer's `onOpenChange`.
pub type OnOpenChange = On<bool>;

// ---- The layers that are open ----

/// What a layer does with Escape: told what the key went through on its way to what has focus (its key contexts),
/// it says whether it took it. Taken, the key's default is prevented, as Radix's `DismissableLayer` does, and what has
/// focus still hears it.
pub type OnEscape = Rc<dyn Fn(&mut EscapeKey, &mut Window, &mut App) -> bool>;

/// What a layer does with a press outside it and every layer opened from it: told the press.
pub type OnOutside = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

/// Escape, as a layer hears it.
pub struct EscapeKey {
    owned: bool,
    prevented: bool,
}

/// The key context of a part that takes the first Escape itself, before the overlay it is in does: `data-own-escape`.
pub const OWN_ESCAPE: &str = "OwnEscape";

impl EscapeKey {
    /// Escape, with focus in a part that takes it first ([`OWN_ESCAPE`]) or not.
    pub fn new(owned: bool) -> EscapeKey {
        EscapeKey {
            owned,
            prevented: false,
        }
    }

    /// `event.preventDefault()`: what the layer would do with it, it doesn't.
    pub fn prevent_default(&mut self) {
        self.prevented = true;
    }

    pub fn default_prevented(&self) -> bool {
        self.prevented
    }

    /// Whether focus is in a part that takes the first Escape itself.
    pub fn owned(&self) -> bool {
        self.owned
    }
}

/// An open layer, held by the overlay while it is open: dropped, it is gone from the stack.
#[derive(Clone)]
pub struct Layer {
    id: u64,
    /// Open while this is held: by the layer, or by the part that is drawn ([`follow`]).
    alive: Option<Rc<()>>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    on_outside: Rc<RefCell<Option<OnOutside>>>,
}

struct Open {
    id: u64,
    window: WindowId,
    parent: Option<u64>,
    alive: Weak<()>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    on_escape: Rc<RefCell<OnEscape>>,
    /// It only says more of what is under it, as a tooltip does.
    tip: bool,
    /// It keeps focus in it while it is open, as a modal dialog does: its content.
    trap: Option<WeakFocusHandle>,
}

#[derive(Default)]
struct Layers {
    open: Vec<Open>,
    next: u64,
    listening: Option<Subscription>,
}

impl Global for Layers {}

thread_local! {
    /// The layer whose content is being laid out or drawn: what opens inside it is opened from it.
    static CURRENT: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` as inside `layer`.
fn within<R>(layer: Option<&Layer>, f: impl FnOnce() -> R) -> R {
    let Some(layer) = layer else {
        return f();
    };
    CURRENT.with(|current| current.borrow_mut().push(layer.id));
    let result = f();
    CURRENT.with(|current| current.borrow_mut().pop());
    result
}

/// `child` laid out, prepainted and painted as inside `layer`: an overlay opened in it is opened from it, as Radix's
/// dismissable layers nest, so a press on that one (a select's list hanging past a dialog) is inside this one too.
pub struct InLayer {
    layer: Option<Layer>,
    child: AnyElement,
}

impl InLayer {
    pub fn new(layer: Option<Layer>, child: impl IntoElement) -> InLayer {
        InLayer {
            layer,
            child: child.into_any_element(),
        }
    }
}

impl Element for InLayer {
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
        let child = &mut self.child;
        (
            within(self.layer.as_ref(), || child.request_layout(window, cx)),
            (),
        )
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        within(self.layer.as_ref(), || child.prepaint(window, cx));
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
        let child = &mut self.child;
        within(self.layer.as_ref(), || child.paint(window, cx));
    }
}

/// The layer being drawn, for an overlay inside it to be opened from it: call it as the overlay renders.
pub fn current_layer() -> Option<u64> {
    CURRENT.with(|current| current.borrow().last().copied())
}

impl Layer {
    /// Opens a layer over the window, on top of every other, opened from `parent` (as [`current_layer`] said when
    /// what opens it rendered). It takes Escape while it is on top.
    pub fn open(parent: Option<u64>, on_escape: OnEscape, window: &Window, cx: &mut App) -> Layer {
        if !cx.has_global::<Layers>() {
            cx.set_global(Layers::default());
        }
        if cx.global::<Layers>().listening.is_none() {
            let listening = cx.intercept_keystrokes(|event, window, cx| {
                let key = &event.keystroke;
                if key.key == "escape" && !key.modifiers.modified() {
                    let owned = event
                        .context_stack
                        .iter()
                        .any(|context| context.contains(OWN_ESCAPE));
                    escape(&mut EscapeKey::new(owned), window, cx);
                }
            });
            cx.global_mut::<Layers>().listening = Some(listening);
        }
        let layers = cx.global_mut::<Layers>();
        layers.open.retain(|open| open.alive.strong_count() > 0);
        layers.next += 1;
        let alive = Rc::new(());
        let bounds = Rc::new(Cell::new(None));
        layers.open.push(Open {
            id: layers.next,
            window: window.window_handle().window_id(),
            parent,
            alive: Rc::downgrade(&alive),
            bounds: bounds.clone(),
            on_escape: Rc::new(RefCell::new(on_escape)),
            tip: false,
            trap: None,
        });
        Layer {
            id: layers.next,
            alive: Some(alive),
            bounds,
            on_outside: Rc::new(RefCell::new(None)),
        }
    }

    /// It only says more of what is under it, as a tooltip or a preview does: the page keeps its keys while it shows
    /// ([`overlaid`]).
    pub fn is_tip(&self, cx: &mut App) {
        if cx.has_global::<Layers>()
            && let Some(open) = cx
                .global_mut::<Layers>()
                .open
                .iter_mut()
                .find(|open| open.id == self.id)
        {
            open.tip = true;
        }
    }

    /// It keeps focus in `content` while it is open, as a modal dialog does ([`give_focus_back`]).
    pub fn traps_focus(&self, content: &FocusHandle, cx: &mut App) {
        if cx.has_global::<Layers>()
            && let Some(open) =
                (cx.global_mut::<Layers>().open.iter_mut()).find(|open| open.id == self.id)
        {
            open.trap = Some(content.downgrade());
        }
    }

    /// What it does with Escape now, as its overlay renders again.
    pub fn on_escape(&self, on_escape: OnEscape, cx: &mut App) {
        if let Some(open) = cx
            .try_global::<Layers>()
            .and_then(|layers| layers.open.iter().find(|open| open.id == self.id))
        {
            *open.on_escape.borrow_mut() = on_escape;
        }
    }

    /// What it does with a press outside it.
    pub fn on_outside(&self, on_outside: OnOutside) {
        *self.on_outside.borrow_mut() = Some(on_outside);
    }

    /// Whether `at` is inside it or a layer opened from it.
    pub fn holds(&self, at: Point<Pixels>, cx: &App) -> bool {
        let Some(layers) = cx.try_global::<Layers>() else {
            return false;
        };
        let live = |open: &&Open| open.alive.strong_count() > 0;
        let mut inside = vec![self.id];
        // Layers open after their parents, so one pass in order finds every one opened from this one.
        for open in layers.open.iter().filter(live) {
            if open.parent.is_some_and(|parent| inside.contains(&parent)) {
                inside.push(open.id);
            }
        }
        layers
            .open
            .iter()
            .filter(live)
            .filter(|open| inside.contains(&open.id))
            .any(|open| open.bounds.get().is_some_and(|bounds| bounds.contains(&at)))
    }

    /// Listens for a press outside it: call it as it is painted.
    pub fn listen(&self, window: &mut Window) {
        let Some(on_outside) = self.on_outside.borrow().clone() else {
            return;
        };
        let layer = self.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && !layer.holds(event.position, cx) {
                on_outside(event, window, cx);
            }
        });
    }

    /// Its box as last drawn, for a layer drawn without [`Anchored`] to say where it is.
    pub fn set_bounds(&self, bounds: Bounds<Pixels>) {
        self.bounds.set(Some(bounds));
    }
}

/// Gives focus back to `to` as what it opened has gone, unless a modal dialog opened meanwhile and `to` is outside it: a
/// menu whose item opened the dialog leaves after the dialog took focus, and Radix's own dialog takes it back.
pub fn give_focus_back(to: &FocusHandle, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let trap = cx.try_global::<Layers>().and_then(|layers| {
        (layers.open.iter().rev())
            .filter(|open| open.window == id && open.alive.strong_count() > 0)
            .find_map(|open| open.trap.as_ref()?.upgrade())
    });
    if trap.is_none_or(|content| content.contains(to, window)) {
        to.focus(window, cx);
    }
}

/// The top layer still open in `window`.
fn top(window: &Window, cx: &App) -> Option<u64> {
    let id = window.window_handle().window_id();
    cx.try_global::<Layers>()?
        .open
        .iter()
        .rev()
        .find(|open| open.window == id && open.alive.strong_count() > 0)
        .map(|open| open.id)
}

/// Escape goes to the top layer, which may take it.
fn escape(key: &mut EscapeKey, window: &mut Window, cx: &mut App) {
    let Some(top) = top(window, cx) else {
        return;
    };
    let Some(on_escape) = cx
        .global::<Layers>()
        .open
        .iter()
        .find(|open| open.id == top)
        .map(|open| open.on_escape.borrow().clone())
    else {
        return;
    };
    if on_escape(key, window, cx) {
        window.prevent_default();
    }
}

/// Whether something is open over the page in `window`, which has the keys until Escape closes it (`overlaid`): not a
/// tooltip or a preview, which only says more of what is under it.
pub fn overlaid(window: &Window, cx: &App) -> bool {
    let id = window.window_handle().window_id();
    cx.try_global::<Layers>().is_some_and(|layers| {
        layers
            .open
            .iter()
            .any(|open| open.window == id && !open.tip && open.alive.strong_count() > 0)
    })
}

// ---- Focus kept inside ----

/// Tab and Shift-Tab inside a container go round in it, as Radix's `FocusScope` with `loop` does: from the last
/// stop to the first, and back. Call it from the container's key handler; whether it took the key.
pub fn loop_tab(
    container: &FocusHandle,
    backward: bool,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    window.focus_next_in(container, backward, cx);
    true
}

/// Focuses the first stop inside `container` as last drawn, or the container itself where it has none (FocusScope's
/// auto focus on mounting).
pub fn focus_first(container: &FocusHandle, window: &mut Window, cx: &mut App) {
    container.focus(window, cx);
    window.focus_next_in(container, false, cx);
}

/// [`focus_first`] as a dialog or a popover opens, which shows its top whatever has the focus in it (Radix's
/// `preventScroll`).
pub fn focus_first_opened(container: &FocusHandle, window: &mut Window, cx: &mut App) {
    container.focus(window, cx);
    if let Some(first) = window.next_tab_stop_in(container, false) {
        first.focus(window, cx);
    }
}

thread_local! {
    /// The content of each popover and menu drawn, and what opens it.
    static OPENERS: RefCell<Vec<(WeakFocusHandle, WeakFocusHandle)>> = const { RefCell::new(Vec::new()) };
}

/// `opener` opens the popover or the menu `content` is of.
pub(super) fn opens(opener: &FocusHandle, content: &FocusHandle) {
    OPENERS.with_borrow_mut(|openers| {
        openers.retain(|(kept, _)| kept.upgrade().is_some_and(|kept| kept != *content));
        openers.push((content.downgrade(), opener.downgrade()));
    });
}

/// What opened the popover or the menu that `focus` is in, which may be gone by the time what it opens closes.
pub(super) fn opener_of(focus: &FocusHandle, window: &Window) -> Option<WeakFocusHandle> {
    OPENERS.with_borrow(|openers| {
        (openers.iter().rev())
            .filter(|(content, _)| {
                (content.upgrade()).is_some_and(|content| {
                    content.is_rendered(window) && content.contains(focus, window)
                })
            })
            .map(|(_, opener)| opener.clone())
            .next()
    })
}

thread_local! {
    /// What a popover or a menu that has shut gives the focus back to, until it has gone and does.
    static GIVES_BACK: RefCell<Option<(WindowId, WeakFocusHandle)>> = const { RefCell::new(None) };
}

/// Puts down the focus where it is in `content`, a menu or a list going: it is `inert` on the web, so nothing in it has the
/// focus, nor what is around it `:focus-within`, and a key is the page's until the focus is given back.
pub(super) fn drop_focus(content: &FocusHandle, window: &mut Window, cx: &mut App) {
    if content.contains_focused(window, cx) {
        window.blur(cx);
    }
}

/// A popover or a menu shut, whose focus goes back to `opener` once it has gone.
pub(super) fn gives_back(opener: &FocusHandle, window: &Window) {
    let id = window.window_handle().window_id();
    GIVES_BACK.set(Some((id, opener.downgrade())));
}

/// What `opener` opened has gone, or never gives focus back. Whether the focus is its to give: not where another has shut
/// since and is still leaving, as then that one gives it back.
pub(super) fn has_gone(opener: &FocusHandle, window: &Window) -> bool {
    let last = given_back(window).is_none_or(|last| last == opener.downgrade());
    if last {
        GIVES_BACK.set(None);
    }
    last
}

/// Where the focus is on its way back to, as something else opens before it is there.
pub(super) fn given_back(window: &Window) -> Option<WeakFocusHandle> {
    let id = window.window_handle().window_id();
    GIVES_BACK.with_borrow(|gives| {
        (gives.as_ref())
            .filter(|(on, _)| *on == id)
            .map(|(_, opener)| opener.clone())
    })
}

#[derive(Default)]
struct Overlays(Vec<FocusHandle>);

/// Kept by the app, not the thread: a focus handle's id is its app's own, and one of another app on the same thread
/// (the gallery draws with two) would be taken for this one's.
impl Global for Overlays {}

/// More overlays than two frames of every window draw.
const OVERLAYS_KEPT: usize = 64;

/// Whether the focus is in what `around` is around, as `:focus-within` reads it: not where it is in an overlay that
/// opened from there, which on the web is a portal's, outside it, though GPUI draws it inside.
pub(crate) fn focus_within(around: &FocusHandle, window: &Window, cx: &App) -> bool {
    around.contains_focused(window, cx)
        && !cx.try_global::<Overlays>().is_some_and(|overlays| {
            overlays.0.iter().any(|overlay| {
                overlay.is_rendered(window)
                    && overlay.contains_focused(window, cx)
                    && around.contains(overlay, window)
            })
        })
}

/// An overlay as it is drawn over the page: what it holds is recorded in a layer of its own (`observe::Layer`), as
/// the web's portals are.
struct Layered(AnyElement, FocusHandle, crate::observe::Layer);

impl Element for Layered {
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
        // What is kept in it is drawn alone in its layer too: known of from its layout on.
        (self.2.within(|| self.0.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Set around it, never focused itself, so what is asked whether the focus is in it can tell.
        let within = self.1.clone();
        window.set_focus_handle(&within, cx);
        let overlays = &mut cx.default_global::<Overlays>().0;
        let past = overlays.len().saturating_sub(OVERLAYS_KEPT);
        let mut at = 0;
        // One open for long may be copied from frame to frame, and stands in each all the same.
        overlays.retain(|overlay| {
            at += 1;
            *overlay != within && (at > past || overlay.is_rendered(window))
        });
        overlays.push(within);
        self.2.within(|| self.0.prepaint(window, cx));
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
        self.0.paint(window, cx);
    }
}

/// Out of every part being drawn, after a panic in one ([`crate::panicked`]).
pub(crate) fn forget() {
    BOUNDARIES.take();
    CURRENT.take();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What asks whether the focus is in it, as a dialog's styles do, isn't drawn again by each frame while the keys are in
    /// an overlay it opened.
    #[cfg(feature = "test-support")]
    #[test]
    fn what_asks_for_the_focus_rests_while_it_is_in_an_overlay() {
        use gpui_kit::{
            Context, Entity, InteractiveElement as _, ParentElement as _, Render, Styled as _,
            TestAppContext, div,
        };
        use std::cell::Cell;
        struct Page {
            around: FocusHandle,
            field: FocusHandle,
            drawn: Rc<Cell<usize>>,
        }
        impl Render for Page {
            fn render(&mut self, _: &mut Window, _: &mut Context<Page>) -> impl IntoElement {
                let (around, field) = (self.around.clone(), self.field.clone());
                let drawn = self.drawn.clone();
                crate::css::kept("page", (), move |window, cx| {
                    drawn.set(drawn.get() + 1);
                    assert!(!focus_within(&around, window, cx));
                    let field = div().track_focus(&field).size(px(10.));
                    let over = WithOverlay::new("over", div(), Some(field.into_any_element()), 1);
                    div().track_focus(&around).child(over)
                })
            }
        }
        let mut app = TestAppContext::single();
        app.update(crate::init);
        let drawn = Rc::new(Cell::new(0));
        let told = drawn.clone();
        let (page, cx): (Entity<Page>, _) = app.add_window_view(|window, cx| {
            let field = cx.focus_handle();
            field.focus(window, cx);
            Page {
                around: cx.focus_handle(),
                field,
                drawn: told,
            }
        });
        let mut frame = || {
            page.update(cx, |_, cx| cx.notify());
            cx.update(|window, cx| window.draw(cx).clear(cx));
            drawn.get()
        };
        // Its first frames tell it where the focus is.
        frame();
        frame();
        let rested = frame();
        assert_eq!((frame(), frame()), (rested, rested));
    }

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    const VIEWPORT: Rect = Rect {
        x: 0.,
        y: 0.,
        width: 900.,
        height: 900.,
    };

    #[test]
    fn opens_below_lined_up_with_its_start() {
        let placed = place(
            rect(16., 16., 104.4, 30.),
            size(220., 160.),
            VIEWPORT,
            Placing::new(Placement::Below, Align::Start),
            1.,
        );
        assert_eq!(placed.placement, Placement::Below);
        assert_eq!((placed.rect.x, placed.rect.y), (16., 52.));
        assert_eq!(placed.origin, point(0., 0.));
        // The room below it, short of the edge's padding.
        assert_eq!(placed.available.height, px(900. - 8. - 52.));
        assert_eq!(placed.available.width, px(900. - 16.));
    }

    #[test]
    fn flips_above_where_there_is_no_room_below_and_shifts_in_from_the_edge() {
        // A menu's button at the bottom right of the window, as Menu's AtTheEdge has it.
        let placed = place(
            rect(780., 862., 104., 30.),
            size(220., 160.),
            VIEWPORT,
            Placing::new(Placement::Below, Align::Start),
            1.,
        );
        assert_eq!(placed.placement, Placement::Above);
        assert_eq!(placed.align, Align::Start);
        assert_eq!(placed.rect.y, 862. - 6. - 160.);
        // Shifted left to keep 8 px from the right edge.
        assert_eq!(placed.rect.x, 900. - 8. - 220.);
        assert_eq!(placed.origin, point(0., 1.));
    }

    #[test]
    fn in_a_rows_boundary_it_keeps_the_alignment_asked_for_when_neither_fits() {
        // The web's row: what opened it at the pointer, past the row's left edge.
        let anchor = Rect {
            x: -8.,
            y: 90.,
            width: 16.,
            height: 56.,
        };
        let row = Rect {
            x: 108.,
            y: 0.,
            width: 684.,
            height: 900.,
        };
        let placing = Placing {
            placement: Placement::Below,
            align: Align::End,
            offset: 6.,
            padding: 8.,
        };
        let placed = place_in(anchor, size(280., 81.), row, true, placing, 1.);
        assert_eq!((placed.align, placed.rect.x), (Align::End, 8.));
        assert_eq!(placed.origin, point(1., 0.));
    }

    #[test]
    fn shifts_no_further_than_keeps_it_beside_what_opened_it() {
        let placed = place(
            rect(0., 400., 20., 20.),
            size(300., 100.),
            rect(100., 0., 800., 900.),
            Placing::new(Placement::Below, Align::Start),
            1.,
        );
        // Shifting it inside would take it past the anchor's end: it stops at it.
        assert_eq!(placed.rect.x, 20.);
    }

    #[test]
    fn where_nothing_fits_it_goes_where_it_is_past_the_edges_least() {
        let placed = place(
            rect(16., 300., 100., 30.),
            size(200., 700.),
            VIEWPORT,
            Placing::new(Placement::Above, Align::Start),
            1.,
        );
        // 294 px above, 562 below: below is past the edge less.
        assert_eq!(placed.placement, Placement::Below);
        assert_eq!(placed.available.height, px(900. - 8. - 336.));
    }

    #[test]
    fn centres_and_rounds_to_the_devices_pixels() {
        let placed = place(
            rect(100., 100., 61., 20.),
            size(40., 30.),
            VIEWPORT,
            Placing::new(Placement::Above, Align::Center),
            2.,
        );
        assert_eq!(placed.rect.x, 110.5);
        assert_eq!(placed.origin, point(0.5, 1.));
        let placed = place(
            rect(100., 100., 61., 20.),
            size(40., 30.),
            VIEWPORT,
            Placing::new(Placement::Above, Align::Center),
            1.,
        );
        assert_eq!(placed.rect.x, 111.);
    }
}

//! `primitives/HoverCard`: detail that shows while you point at something or focus it (Radix's `Tooltip`, which opens
//! for the keyboard too), and [`Tooltip`], a control's name and shortcut drawn as one.
//!
//! The pointer resting on what it describes opens it after `delay` (160 ms); moving on to the next within 300 ms of one
//! shutting opens that one at once, with no growing (`instant-open`), where a [`HoverCardProvider`] is round them both.
//! Focus from the keyboard opens it at once. Per WCAG 1.4.13 it can be pointed at without going: the pointer may cross
//! from what it describes to the card, and it shuts once the pointer is away from both, as Radix's grace area keeps it.
//! Escape, a press, a press outside or focus leaving shuts it. What it describes is described by it while it shows.

use std::{rc::Rc, time::Duration};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, DispatchPhase, ElementId, Entity, FocusHandle,
    InteractiveElement, IntoElement, MouseMoveEvent, ParentElement, Pixels, Point, Refineable,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Task,
    Window, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    control::{focus_handle, shadows},
    motion::Pop,
    observe::Observe,
    primitives::{
        IconButton, Kbd,
        overlay::{
            Align, Anchored, Change, Changer, EscapeKey, Kept, MakeOpener, OnOpenChange, Opener,
            Opening, Placement, Placing, Trigger, WithOverlay, follow, opener,
        },
        provide::{Provide, provided},
    },
    text::{Line, Typed},
    theme::colour,
};

/// How long a pointer rests before the first card opens, and how soon after one shuts the next opens at once.
pub const DELAY: Duration = Duration::from_millis(160);
pub const SKIP_DELAY: Duration = Duration::from_millis(300);

/// Whether the next card waits before it opens: shared by the cards under one provider.
#[derive(Default)]
struct Skipping {
    /// The next card opens at once, until the skip timer runs out.
    skip: bool,
    timer: Option<Task<()>>,
}

/// What a [`HoverCardProvider`] gives the cards inside it.
struct Delays {
    delay: Duration,
    skipping: Entity<Skipping>,
}

impl Delays {
    fn opened(&self, cx: &mut App) {
        self.skipping.update(cx, |skipping, _| {
            skipping.timer = None;
            skipping.skip = true;
        });
    }

    fn shut(&self, window: &mut Window, cx: &mut App) {
        let skipping = self.skipping.clone();
        let timer = window.spawn(cx, async move |cx| {
            cx.background_executor().timer(SKIP_DELAY).await;
            cx.update(|_, cx| skipping.update(cx, |skipping, _| skipping.skip = false))
                .ok();
        });
        self.skipping
            .update(cx, |skipping, _| skipping.timer = Some(timer));
    }
}

/// Put once round an app, so moving from one card to the next skips the delay. A card outside one brings its own.
#[derive(IntoElement)]
pub struct HoverCardProvider {
    id: ElementId,
    delay: Duration,
    children: Vec<AnyElement>,
}

impl HoverCardProvider {
    pub fn new(id: impl Into<ElementId>) -> HoverCardProvider {
        HoverCardProvider {
            id: id.into(),
            delay: DELAY,
            children: Vec::new(),
        }
    }

    /// How long a pointer rests before the first card opens.
    pub fn delay(mut self, delay: Duration) -> HoverCardProvider {
        self.delay = delay;
        self
    }
}

impl ParentElement for HoverCardProvider {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for HoverCardProvider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let skipping =
            window.use_keyed_state((self.id, "skipping"), cx, |_, _| Skipping::default());
        Provide::new(
            Rc::new(Delays {
                delay: self.delay,
                skipping,
            }),
            div().size_full().children(self.children),
        )
    }
}

/// What a story's JSON gives a hover card, beside what it describes, its card and its handler.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HoverCardProps {
    pub placement: Placement,
    pub align: Align,
    pub width: Option<f32>,
    pub open: Option<bool>,
    pub default_open: bool,
}

impl Default for HoverCardProps {
    fn default() -> HoverCardProps {
        HoverCardProps {
            placement: Placement::Above,
            align: Align::Start,
            width: None,
            open: None,
            default_open: false,
        }
    }
}

/// Detail shown while you point at `trigger` or focus it: `HoverCard::new("context", trigger, card, words)`, where
/// `words` are the card's text, read as the trigger's description.
#[derive(IntoElement)]
pub struct HoverCard {
    id: ElementId,
    trigger: MakeOpener,
    card: AnyElement,
    words: SharedString,
    props: HoverCardProps,
    tip: bool,
    focus: Option<FocusHandle>,
    on_open_change: Option<OnOpenChange>,
    style: StyleRefinement,
}

impl HoverCard {
    pub fn new(
        id: impl Into<ElementId>,
        trigger: impl Opener,
        card: impl IntoElement,
        words: impl Into<SharedString>,
    ) -> HoverCard {
        HoverCard {
            id: id.into(),
            trigger: opener(trigger),
            card: card.into_any_element(),
            words: words.into(),
            props: HoverCardProps::default(),
            tip: false,
            focus: None,
            on_open_change: None,
            style: StyleRefinement::default(),
        }
    }

    /// What it describes has this focus handle of its own, rather than one the card gives it.
    pub fn focus(mut self, focus: &FocusHandle) -> HoverCard {
        self.focus = Some(focus.clone());
        self
    }

    pub fn props(mut self, props: HoverCardProps) -> HoverCard {
        self.props = props;
        self
    }

    pub fn placement(mut self, placement: Placement) -> HoverCard {
        self.props.placement = placement;
        self
    }

    pub fn align(mut self, align: Align) -> HoverCard {
        self.props.align = align;
        self
    }

    pub fn width(mut self, width: f32) -> HoverCard {
        self.props.width = Some(width);
        self
    }

    pub fn open(mut self, open: bool) -> HoverCard {
        self.props.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> HoverCard {
        self.props.default_open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> HoverCard {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl Styled for HoverCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What a card keeps across frames beyond what every overlay does.
#[derive(Default)]
struct CardKept {
    /// It opened at once, as the pointer moved on from another: drawn without growing.
    instant: bool,
    /// What it describes had focus as last drawn.
    focused: bool,
    /// The pointer went down on what it describes: the focus that follows doesn't open it.
    pressed: bool,
    /// Where the card was drawn, for the pointer crossing to it.
    card: Option<Bounds<Pixels>>,
    /// The pointer is crossing from what it describes to the card.
    crossing: bool,
    /// Skip delays of its own, where no provider is round it.
    skipping: Option<Entity<Skipping>>,
}

/// Opens the card now or after its delay, as the provider says.
fn enter(
    changer: &Changer,
    kept: &Entity<CardKept>,
    delays: &Rc<Delays>,
    window: &mut Window,
    cx: &mut App,
) {
    changer.cancel(cx);
    if changer.shown(cx) {
        return;
    }
    match delays.skipping.read(cx).skip {
        true => {
            kept.update(cx, |kept, _| kept.instant = true);
            changer.change(true, window, cx);
        }
        false => {
            kept.update(cx, |kept, _| kept.instant = false);
            changer.later(true, delays.delay, false, window, cx);
        }
    }
}

impl RenderOnce for HoverCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let props = self.props;
        let kept = Kept::of(&id, props.default_open, window, cx);
        let card_kept =
            window.use_keyed_state((id.clone(), "card"), cx, |_, _| CardKept::default());
        let delays = match provided::<Delays>() {
            Some(delays) => delays,
            None => {
                let skipping = match card_kept.read(cx).skipping.clone() {
                    Some(skipping) => skipping,
                    None => {
                        let skipping = cx.new(|_| Skipping::default());
                        card_kept.update(cx, |kept, _| kept.skipping = Some(skipping.clone()));
                        skipping
                    }
                };
                Rc::new(Delays {
                    delay: DELAY,
                    skipping,
                })
            }
        };
        let on_open_change: OnOpenChange = {
            let (on, delays) = (self.on_open_change.clone(), delays.clone());
            Rc::new(move |open, window: &mut Window, cx: &mut App| {
                match open {
                    true => delays.opened(cx),
                    false => delays.shut(window, cx),
                }
                if let Some(on) = &on {
                    on(open, window, cx);
                }
            })
        };
        let changer = Changer::new(&kept, props.open, Some(on_open_change));
        let shown = changer.shown(cx);
        let trigger_focus = match self.focus.clone() {
            Some(focus) => focus,
            None => focus_handle(&(id.clone(), "trigger").into(), window, cx),
        };

        let on_escape = {
            let changer = changer.clone();
            Rc::new(
                move |_: &mut EscapeKey, window: &mut Window, cx: &mut App| {
                    changer.change(false, window, cx);
                    true
                },
            )
        };
        let change = follow(&kept, shown, on_escape, window, cx);
        if change == Change::Shut {
            card_kept.update(cx, |kept, _| kept.crossing = false);
        }
        if let Some(layer) = kept.read(cx).layer.clone() {
            let changer = changer.clone();
            layer.on_outside(Rc::new(move |_, window, cx| {
                changer.change(false, window, cx)
            }));
        }

        // Focus from the keyboard opens it at once; focus leaving shuts it.
        let focused = trigger_focus.is_focused(window);
        let (was_focused, pressed) = {
            let kept = card_kept.read(cx);
            (kept.focused, kept.pressed)
        };
        if focused != was_focused {
            card_kept.update(cx, |kept, _| {
                kept.focused = focused;
                kept.pressed = false;
            });
            match focused {
                true if !pressed && window.last_input_was_keyboard() => {
                    let changer = changer.clone();
                    window.defer(cx, move |window, cx| changer.change(true, window, cx));
                }
                false => {
                    let changer = changer.clone();
                    window.defer(cx, move |window, cx| changer.change(false, window, cx));
                }
                _ => {}
            }
        }

        let pop = Pop::sample((id.clone(), "pop"), shown, window, cx);
        let instant = card_kept.read(cx).instant && shown;
        let (scale, opacity) = match instant {
            true => (1., 1.),
            false => (pop.scale, pop.opacity),
        };
        let (anchor, placed, hovered, pressed_cell) = {
            let kept = kept.read(cx);
            (
                kept.anchor.clone(),
                kept.placed.clone(),
                kept.hovered.clone(),
                kept.pressed.clone(),
            )
        };
        let (trigger, _) = (self.trigger)(Opening {
            popup: None,
            expanded: None,
            description: shown.then(|| self.words.clone()),
            focus: trigger_focus.clone(),
        });
        let trigger = Trigger::new(trigger, anchor.clone())
            .kept(hovered, pressed_cell)
            .on_hover({
                let (changer, card_kept, delays) =
                    (changer.clone(), card_kept.clone(), delays.clone());
                move |entered, window, cx| match entered {
                    true => {
                        card_kept.update(cx, |kept, _| kept.crossing = false);
                        enter(&changer, &card_kept, &delays, window, cx);
                    }
                    // Leaving, it stays while the pointer crosses to the card; one not yet open doesn't open.
                    false => {
                        changer.cancel(cx);
                        if changer.shown(cx) {
                            card_kept.update(cx, |kept, _| kept.crossing = true);
                        }
                    }
                }
            })
            .on_press({
                let (changer, card_kept) = (changer.clone(), card_kept.clone());
                move |_, window, cx| {
                    card_kept.update(cx, |kept, _| kept.pressed = true);
                    changer.cancel(cx);
                    changer.change(false, window, cx);
                }
            })
            .on_click({
                let changer = changer.clone();
                move |_, window, cx| changer.change(false, window, cx)
            });

        let card = pop.shown.then(|| {
            let theme = cx.theme().tokens;
            let viewport = window.viewport_size();
            let max_width = px(280.).min(viewport.width - px(16.));
            let card_id: ElementId = (id.clone(), "card").into();
            let mut card = div()
                .id(card_id)
                .role(Role::Tooltip)
                .aria_label(self.words.clone())
                .root_type(cx.theme())
                .flex()
                .flex_col()
                .gap(px(6.))
                .max_w(max_width)
                .px(px(12.))
                .py(px(10.))
                .bg(colour(theme.float))
                .border_1()
                .border_color(colour(theme.line_2))
                .rounded(px(tokens::R_LG))
                .shadow(shadows(theme.lift_pop))
                .text_size(px(12.))
                .line_height(Line::Times(1.45))
                .text_color(colour(theme.t_2))
                .text_left()
                .opacity(opacity)
                .when_some(props.width, |card, width| card.w(px(width)))
                .when(self.tip, |card| {
                    card.flex_row()
                        .items_center()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(tokens::R))
                        .text_color(colour(theme.t_1))
                })
                .child(self.card);
            card.style().refine(&self.style);
            let card = card.relative().child(watcher(
                card_kept.clone(),
                anchor.clone(),
                changer.clone(),
                !shown,
            ));
            Anchored::new(
                anchor,
                Placing::new(props.placement, props.align),
                card.observe(),
            )
            .scale(scale)
            .placed(placed)
            .layer(kept.read(cx).layer.clone())
            .inert(!shown)
            .into_any_element()
        });

        WithOverlay::new(trigger, card, tokens::Z_TIP)
    }
}

/// Keeps where the card was drawn, and watches the pointer while it crosses from what the card describes: away from
/// both, the card shuts. Put last in the card, which is `relative`.
fn watcher(
    kept: Entity<CardKept>,
    anchor: Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    changer: Changer,
    closing: bool,
) -> impl IntoElement {
    let watch_kept = kept.clone();
    gpui_kit::canvas(
        move |bounds, window, cx| {
            let bounds = window.paint_scale().map_bounds(bounds);
            kept.update(cx, |kept, _| kept.card = Some(bounds));
        },
        move |_, _, window, _| {
            if closing {
                return;
            }
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let (crossing, card) = {
                    let kept = watch_kept.read(cx);
                    (kept.crossing, kept.card)
                };
                let (Some(card), Some(from)) = (card, anchor.get()) else {
                    return;
                };
                let at = event.position;
                if card.contains(&at) {
                    watch_kept.update(cx, |kept, _| kept.crossing = true);
                    return;
                }
                if crossing && !from.contains(&at) && !within_hull(&[from, card], at) {
                    watch_kept.update(cx, |kept, _| kept.crossing = false);
                    changer.change(false, window, cx);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Whether `at` is inside the smallest convex shape round `boxes`: the grace area the pointer crosses in.
fn within_hull(boxes: &[Bounds<Pixels>], at: Point<Pixels>) -> bool {
    let mut points: Vec<(f32, f32)> = boxes
        .iter()
        .flat_map(|bounds| {
            let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let (x1, y1) = (
                x0 + f32::from(bounds.size.width),
                y0 + f32::from(bounds.size.height),
            );
            [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        })
        .collect();
    points.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let cross = |o: (f32, f32), a: (f32, f32), b: (f32, f32)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    // Andrew's monotone chain.
    let mut hull: Vec<(f32, f32)> = Vec::new();
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &(f32, f32)>> = match pass {
            0 => Box::new(points.iter()),
            _ => Box::new(points.iter().rev()),
        };
        for &point in iter {
            while hull.len() >= start + 2
                && cross(hull[hull.len() - 2], hull[hull.len() - 1], point) <= 0.
            {
                hull.pop();
            }
            hull.push(point);
        }
        hull.pop();
    }
    let p = (f32::from(at.x), f32::from(at.y));
    hull.len() >= 3
        && (0..hull.len()).all(|index| cross(hull[index], hull[(index + 1) % hull.len()], p) >= 0.)
}

/// A control's name, and its shortcut, on hover or focus: for controls that show only a glyph.
#[derive(IntoElement)]
pub struct Tooltip {
    id: ElementId,
    trigger: MakeOpener,
    label: SharedString,
    /// What it shows in place of its label, where the label is more than words: its words are still `label`.
    content: Option<AnyElement>,
    kbd: Option<SharedString>,
    placement: Placement,
    align: Align,
    shut: bool,
    open: Option<bool>,
    focus: Option<FocusHandle>,
    on_open_change: Option<OnOpenChange>,
}

impl Tooltip {
    pub fn new(
        id: impl Into<ElementId>,
        trigger: impl Opener,
        label: impl Into<SharedString>,
    ) -> Tooltip {
        Tooltip {
            id: id.into(),
            trigger: opener(trigger),
            label: label.into(),
            content: None,
            kbd: None,
            placement: Placement::Above,
            align: Align::Start,
            shut: false,
            open: None,
            focus: None,
            on_open_change: None,
        }
    }

    /// What it names has this focus handle of its own.
    pub fn focus(mut self, focus: &FocusHandle) -> Tooltip {
        self.focus = Some(focus.clone());
        self
    }

    /// What it shows in place of its label, where the web's `label` is more than a string (a name and a line under
    /// it): what it is read as is still the label given to `new`.
    pub fn content(mut self, content: impl IntoElement) -> Tooltip {
        self.content = Some(content.into_any_element());
        self
    }

    /// Its shortcut, shown after the label; the consumer binds it.
    pub fn kbd(mut self, kbd: impl Into<SharedString>) -> Tooltip {
        self.kbd = Some(kbd.into());
        self
    }

    pub fn placement(mut self, placement: Placement) -> Tooltip {
        self.placement = placement;
        self
    }

    pub fn align(mut self, align: Align) -> Tooltip {
        self.align = align;
        self
    }

    /// Kept shut, as while the control is dragged.
    pub fn shut(mut self, shut: bool) -> Tooltip {
        self.shut = shut;
        self
    }

    pub fn open(mut self, open: bool) -> Tooltip {
        self.open = Some(open);
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Tooltip {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

/// An icon button with the tooltip the web's draws round it unless told not to: its label and shortcut, where its
/// `tooltip` places it, opened by the button's own focus too.
pub trait Tipped {
    fn tipped(self, id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Self;
}

impl Tipped for IconButton {
    fn tipped(self, id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> IconButton {
        let id: ElementId = id.into();
        let focus = focus_handle(&(id.clone(), "button").into(), window, cx);
        self.track_focus(&focus).with_tooltip(move |button, props| {
            let mut tip = Tooltip::new(id, button, props.label.clone())
                .focus(&focus)
                .align(props.tooltip_align)
                .shut(props.tooltip_shut);
            if let Some(placement) = props.tooltip.placement() {
                tip = tip.placement(placement);
            }
            if let Some(kbd) = &props.kbd {
                tip = tip.kbd(kbd.clone());
            }
            tip.into_any_element()
        })
    }
}

impl RenderOnce for Tooltip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // Read as Chromium reads the card's text: the keycap, a box of its own, apart from the label.
        let words: SharedString = match &self.kbd {
            Some(kbd) => format!("{} {kbd}", self.label).into(),
            None => self.label.clone(),
        };
        let label = match self.content {
            Some(content) => content,
            None => self.label.into_any_element(),
        };
        let card = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(label)
            .when_some(self.kbd, |card, kbd| card.child(Kbd::new(kbd)));
        let trigger = self.trigger;
        let mut tip = HoverCard {
            id: self.id,
            trigger,
            card: card.into_any_element(),
            words,
            props: HoverCardProps {
                placement: self.placement,
                align: self.align,
                ..HoverCardProps::default()
            },
            tip: true,
            focus: self.focus,
            on_open_change: self.on_open_change,
            style: StyleRefinement::default(),
        };
        if self.shut {
            tip.props.open = Some(false);
        } else if let Some(open) = self.open {
            tip.props.open = Some(open);
        }
        tip
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::within_hull;

    #[test]
    fn the_grace_area_spans_the_gap_between_trigger_and_card() {
        let trigger = Bounds::new(point(px(10.), px(100.)), size(px(60.), px(26.)));
        let card = Bounds::new(point(px(10.), px(30.)), size(px(220.), px(64.)));
        // In the gap between them, and on the diagonal from the trigger's right edge to the card's.
        assert!(within_hull(&[trigger, card], point(px(40.), px(97.))));
        assert!(within_hull(&[trigger, card], point(px(100.), px(96.))));
        // Off to the side of the trigger, under the card's far end: outside.
        assert!(!within_hull(&[trigger, card], point(px(200.), px(120.))));
        assert!(!within_hull(&[trigger, card], point(px(5.), px(60.))));
    }
}

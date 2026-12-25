//! `primitives/HoverCard`: detail that shows while you point at something or focus it (Radix's `Tooltip`, which opens
//! for the keyboard too), and [`Tooltip`], a control's name and shortcut drawn as one.
//!
//! The pointer resting on what it describes opens it after `delay` (160 ms); moving on to the next within 300 ms of one
//! shutting opens that one at once, with no growing (`instant-open`), where a [`HoverCardProvider`] is round them both.
//! Focus opens it at once, the keyboard's or given by what shut, but not its own press's. Per WCAG 1.4.13 it can be
//! pointed at without going: the pointer may cross from what it describes to the card, and it shuts once the pointer
//! is away from both, as Radix's grace area keeps it.
//! Escape, a press, a press outside or focus leaving shuts it. What it describes is described by it while it shows.

use std::{rc::Rc, time::Duration};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, DispatchPhase, ElementId, Entity, FocusHandle,
    InteractiveElement, IntoElement, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point,
    Refineable, RenderOnce, Role, ScrollEvent, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Task, Window, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    control::{focus_handle, shadows},
    motion::Pop,
    observe::Observe,
    primitives::{
        IconButton, IconButtonProps, Kbd,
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

/// The card that shows now: one opening shuts it, as Radix's tooltips tell each other (`tooltip.open`). It holds the
/// card's state weakly: a card gone while it showed is nothing to shut, and its owner isn't told.
#[derive(Default)]
struct Showing(Option<(ElementId, Shutter)>);

impl gpui_kit::Global for Showing {}

/// What shuts a card that shows: its [`Changer`], with its state held weakly.
struct Shutter {
    kept: gpui_kit::WeakEntity<Kept>,
    open: Option<bool>,
    on_open_change: Option<OnOpenChange>,
}

impl Shutter {
    fn of(changer: &Changer) -> Shutter {
        Shutter {
            kept: changer.kept.downgrade(),
            open: changer.open,
            on_open_change: changer.on_open_change.clone(),
        }
    }

    /// The card's changer, while the card is still there.
    fn changer(self) -> Option<Changer> {
        Some(Changer::new(
            &self.kept.upgrade()?,
            self.open,
            self.on_open_change,
        ))
    }
}

impl Showing {
    /// `id` opened: the one that showed before it shuts, if it is still there.
    fn open(id: &ElementId, changer: &Changer, window: &mut Window, cx: &mut App) {
        let before = cx
            .default_global::<Showing>()
            .0
            .replace((id.clone(), Shutter::of(changer)));
        if let Some(changer) = before
            .filter(|(before, _)| before != id)
            .and_then(|(_, shutter)| shutter.changer())
        {
            window.defer(cx, move |window, cx| changer.change(false, window, cx));
        }
    }

    /// `id` shut: nothing shows, unless another opened since.
    fn shut(id: &ElementId, cx: &mut App) {
        let showing = cx.default_global::<Showing>();
        if showing.0.as_ref().is_some_and(|(open, _)| open == id) {
            showing.0 = None;
        }
    }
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
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let delay = self.delay;
        let made = move |cx: &mut App| {
            let skipping = cx.new(|_| Skipping::default());
            Rc::new(Delays { delay, skipping })
        };
        let held = window.use_keyed_state((self.id, "delays"), cx, |_, cx| made(cx));
        // The same from frame to frame: another would have every kept part with a card in it drawn again.
        let mut delays = held.read(cx).clone();
        if delays.delay != delay {
            delays = Rc::new(Delays {
                delay,
                skipping: delays.skipping.clone(),
            });
            held.update(cx, |held, _| *held = delays.clone());
        }
        Provide::new(
            delays,
            // No element of its own, as the web's has none: one child stands where it would without it.
            match self.children.len() {
                1 => self.children.remove(0),
                _ => div().size_full().children(self.children).into_any_element(),
            },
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
    /// The most it is wide, where its card's own module says another than 280px.
    pub max_width: Option<f32>,
    pub open: Option<bool>,
    pub default_open: bool,
}

impl Default for HoverCardProps {
    fn default() -> HoverCardProps {
        HoverCardProps {
            placement: Placement::Above,
            align: Align::Start,
            width: None,
            max_width: None,
            open: None,
            default_open: false,
        }
    }
}

/// The focus a press is about to bring, until its card hears it.
#[derive(Default)]
struct PressedFocus(Option<FocusHandle>);

impl gpui_kit::Global for PressedFocus {}

/// A press brings focus to `focus` that no pointer's press on it says: an arrow's choice in a radio group (which clicks
/// what it moves to), or a scripted click on what no pointer reaches. A card or tip round it takes that focus for a
/// press's own, and doesn't open on it.
pub fn press_brings_focus(focus: &FocusHandle, cx: &mut App) {
    cx.set_global(PressedFocus(Some(focus.clone())));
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
    /// Kept shut whatever points at it, as while what it names is dragged.
    shut: bool,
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
            shut: false,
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

    /// As wide as this, held to 280px as the web's is, or to [`Self::max_width`].
    pub fn width(mut self, width: f32) -> HoverCard {
        self.props.width = Some(width);
        self
    }

    pub fn max_width(mut self, width: f32) -> HoverCard {
        self.props.max_width = Some(width);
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
    /// It opened after its delay, and grows in; opened at once (focus, a default, the pointer moving on from
    /// another) it is drawn without growing, as Radix's `instant-open`.
    delayed: bool,
    /// Where what it describes was while it showed: moved by a scroll, the card shuts, as Radix's on a scroll.
    at: Option<Bounds<Pixels>>,
    /// The wheel turned while it showed: what it describes moving now is a scroll's doing.
    scrolled: bool,
    /// What it describes had focus as last drawn.
    focused: bool,
    /// The pointer went down on what it describes: the focus that follows doesn't open it.
    pressed: bool,
    /// Escape went down on what it describes before the focus it was given was drawn: the card that focus opens
    /// shuts as it opens, as the web's, which opens on the focus before the key.
    escaped: bool,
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
            kept.update(cx, |kept, _| kept.delayed = false);
            changer.change(true, window, cx);
        }
        false => {
            kept.update(cx, |kept, _| kept.delayed = true);
            changer.later(true, delays.delay, false, window, cx);
        }
    }
}

impl RenderOnce for HoverCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let props = self.props;
        let kept = Kept::passing(&id, props.default_open, window, cx);
        let card_kept =
            window.use_passing_state((id.clone(), "card"), cx, |_, _| CardKept::default());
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
        // Shutting: the provider's skip starts, it no longer shows, and its owner hears.
        let on_shut: super::handlers::Then = {
            let (on, delays, id) = (self.on_open_change.clone(), delays.clone(), id.clone());
            let card_kept = card_kept.clone();
            Rc::new(move |window, cx| {
                delays.shut(window, cx);
                Showing::shut(&id, cx);
                card_kept.update(cx, |kept, _| kept.at = None);
                if let Some(on) = &on {
                    on(false, window, cx);
                }
            })
        };
        let on_open_change: OnOpenChange = {
            let (on, delays, id, kept) = (
                self.on_open_change.clone(),
                delays.clone(),
                id.clone(),
                kept.clone(),
            );
            let on_shut = on_shut.clone();
            Rc::new(move |open, window: &mut Window, cx: &mut App| {
                if !open {
                    return on_shut(window, cx);
                }
                delays.opened(cx);
                // Another card that opens shuts this one as its own shutting does.
                let on_shut = on_shut.clone();
                let me = Changer::new(
                    &kept,
                    props.open,
                    Some(Rc::new(move |open, window: &mut Window, cx: &mut App| {
                        if !open {
                            on_shut(window, cx);
                        }
                    })),
                );
                Showing::open(&id, &me, window, cx);
                if let Some(on) = &on {
                    on(true, window, cx);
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
            // It only says more of what is under it: the page keeps its keys.
            layer.is_tip(cx);
            layer.on_outside(Rc::new(move |_: &MouseDownEvent, window, cx| {
                changer.change(false, window, cx)
            }));
        }

        // Focus opens it at once, unless a press on it brought the focus; focus leaving shuts it.
        // Focus of any part of what it describes, as focus is heard from inside it on the web.
        let around = focus_handle(&(id.clone(), "around").into(), window, cx);
        let focused = trigger_focus.is_focused(window) || around.contains_focused(window, cx);
        let (was_focused, pressed) = {
            let kept = card_kept.read(cx);
            (kept.focused, kept.pressed)
        };
        let mut pressed = pressed;
        // A press that brought it no focus, as one that opens a menu, says nothing of the focus given to it later.
        if pressed && !focused && !was_focused {
            card_kept.update(cx, |kept, _| kept.pressed = false);
            pressed = false;
        }
        if focused
            && !was_focused
            && cx.default_global::<PressedFocus>().0.as_ref() == Some(&trigger_focus)
        {
            cx.set_global(PressedFocus(None));
            pressed = true;
        }
        if focused != was_focused {
            card_kept.update(cx, |kept, _| {
                kept.focused = focused;
                kept.pressed = false;
            });
            match focused {
                true if !pressed && card_kept.read(cx).escaped => {
                    card_kept.update(cx, |kept, _| kept.escaped = false);
                    Pop::sample((id.clone(), "pop"), true, window, cx);
                }
                // Any focus but a press's own, as Radix opens it: the keyboard's, and focus put there (given back
                // as a dialog shuts, or by what moves it).
                true if !pressed => {
                    card_kept.update(cx, |kept, _| kept.delayed = false);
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

        let instant = !card_kept.read(cx).delayed;
        let pop = Pop::sampled((id.clone(), "pop"), shown, instant, window, cx);
        let (scale, opacity) = (pop.scale, pop.opacity);
        let (anchor, placed, hovered, pressed_cell) = {
            let kept = kept.read(cx);
            (
                kept.anchor.clone(),
                kept.placed.clone(),
                kept.hovered.clone(),
                kept.pressed.clone(),
            )
        };
        // Kept shut, it isn't on its way open either; let go of, it opens for the pointer's next move over it, as one that
        // has just come.
        let shut = self.shut;
        if shut {
            changer.cancel(cx);
            hovered.set(false);
        }
        let (trigger, _) = (self.trigger)(Opening {
            popup: None,
            expanded: None,
            description: shown.then(|| self.words.clone()),
            focus: trigger_focus.clone(),
        });
        let trigger = Trigger::new(trigger, anchor.clone())
            .around(&around)
            .kept(hovered, pressed_cell)
            .on_hover({
                let (changer, card_kept, delays) =
                    (changer.clone(), card_kept.clone(), delays.clone());
                move |entered, window, cx| match entered {
                    true if shut => {}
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
                let (trigger_focus, around) = (trigger_focus.clone(), around.clone());
                move |_, window, cx| {
                    card_kept.update(cx, |kept, _| kept.pressed = true);
                    // One that gave it no focus, as one that opens a menu, says nothing of the focus it is given back.
                    let (card_kept, trigger_focus) = (card_kept.clone(), trigger_focus.clone());
                    let around = around.clone();
                    window.defer(cx, move |window, cx| {
                        if !trigger_focus.is_focused(window) && !around.contains_focused(window, cx)
                        {
                            card_kept.update(cx, |kept, _| kept.pressed = false);
                        }
                    });
                    changer.cancel(cx);
                    changer.change(false, window, cx);
                }
            })
            .on_click({
                let changer = changer.clone();
                move |_, window, cx| changer.change(false, window, cx)
            })
            .on_key_up({
                let changer = changer.clone();
                move |event, window, cx| {
                    if event.keystroke.key == "space" && !event.keystroke.modifiers.modified() {
                        changer.change(false, window, cx);
                    }
                }
            })
            .on_key_down({
                let (changer, card_kept, trigger_focus) =
                    (changer.clone(), card_kept.clone(), trigger_focus.clone());
                move |event, window, cx| {
                    // The click a key makes shuts it too, as the pointer's does: Enter's as it is pressed.
                    if event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                        changer.change(false, window, cx);
                    }
                    let fresh = trigger_focus.is_focused(window) && !card_kept.read(cx).focused;
                    if event.keystroke.key == "escape" && fresh && !changer.shown(cx) {
                        card_kept.update(cx, |kept, _| kept.escaped = true);
                    }
                }
            });

        let card = pop.shown.then(|| {
            let theme = super::retheme::page(cx);
            let viewport = window.viewport_size();
            // `.card`'s `max-width` holds one given a width too, but where its own module says another (`.preview`'s).
            let widest = props.max_width.unwrap_or(280.);
            let max_width = px(widest).min(viewport.width - px(16.));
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
                // `white-space: normal`, over what stands round what it describes.
                .whitespace_normal()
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
            Anchored::new(anchor, Placing::new(props.placement, props.align), {
                // `.card`, as the web's motion capture names it once it has gone.
                crate::observe::say(crate::observe::Said {
                    part: Some("card"),
                    ..Default::default()
                });
                card.observe()
            })
            .scale(scale)
            .placed(placed)
            .layer(kept.read(cx).layer.clone())
            .inert(!shown)
            .into_any_element()
        });

        WithOverlay::new(id.clone(), trigger, card, tokens::Z_TIP)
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
        move |_, _, window, cx| {
            if closing {
                return;
            }
            // What it describes moved under it by a scroll round it: the card shuts, as Radix's does on a scroll of
            // what holds it. Moved otherwise (the layout settling), it goes on beside it.
            if let Some(now) = anchor.get() {
                let (was, scrolled) = {
                    let kept = watch_kept.read(cx);
                    (kept.at, kept.scrolled)
                };
                if was.is_some_and(|was| was != now) && scrolled {
                    let changer = changer.clone();
                    window.defer(cx, move |window, cx| changer.change(false, window, cx));
                }
                watch_kept.update(cx, |kept, _| {
                    kept.at = Some(now);
                    kept.scrolled = false;
                });
            }
            let scrolling = watch_kept.clone();
            window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    scrolling.update(cx, |kept, _| kept.scrolled = true);
                    window.refresh();
                }
            });
            let watch_kept = watch_kept.clone();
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
    kbd: Option<SharedString>,
    /// Drawn in place of the label and its key, which stay its words.
    content: Option<AnyElement>,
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
            kbd: None,
            content: None,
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

    /// What it shows, in place of its label and shortcut, which stay what describes its trigger.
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
/// `tooltip` places it, opened by the button's own focus too. A button draws its own ([`named_by_tooltip`]) under a key
/// of its id; `tipped` is for one whose tooltip goes by another, as a consumer that shares its focus finds it.
pub trait Tipped {
    fn tipped(self, id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Self;
}

impl Tipped for IconButton {
    fn tipped(self, id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> IconButton {
        let id: ElementId = id.into();
        let focus = focus_handle(&(id.clone(), "button").into(), window, cx);
        let mut button = self.track_focus(&focus);
        button.tip = Some(id);
        button
    }
}

/// An icon button's own tooltip round it, `focus` its button's.
pub(super) fn named_by_tooltip(
    id: ElementId,
    button: impl Opener,
    props: &IconButtonProps,
    focus: &FocusHandle,
) -> AnyElement {
    let mut tip = Tooltip::new(id, button, props.label.clone())
        .focus(focus)
        .align(props.tooltip_align)
        .shut(props.tooltip_shut);
    if let Some(placement) = props.tooltip.placement() {
        tip = tip.placement(placement);
    }
    if let Some(kbd) = &props.kbd {
        tip = tip.kbd(kbd.clone());
    }
    tip.into_any_element()
}

impl RenderOnce for Tooltip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // Its words as a browser reads them from the card: the label and the key, a word apart ("Graph g").
        let words: SharedString = match &self.kbd {
            Some(kbd) => format!("{} {kbd}", self.label).into(),
            None => self.label.clone(),
        };
        let card = match self.content {
            Some(content) => content,
            None => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(self.label)
                .when_some(self.kbd, |card, kbd| card.child(Kbd::new(kbd)))
                .into_any_element(),
        };
        let trigger = self.trigger;
        let mut tip = HoverCard {
            id: self.id,
            trigger,
            card,
            words,
            props: HoverCardProps {
                placement: self.placement,
                align: self.align,
                ..HoverCardProps::default()
            },
            tip: true,
            shut: self.shut,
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

#[cfg(all(test, feature = "test-support"))]
mod plays {
    use std::time::Duration;

    use gpui_kit::{
        IntoElement as _, ParentElement as _, Styled as _, VisualTestContext, accesskit, div, px,
    };

    use super::Tooltip;
    use crate::harness::{after, app, inside, keys, nodes, open};
    use crate::{foundations::IconName, primitives::IconButton};

    fn tips(cx: &mut VisualTestContext) -> Vec<String> {
        nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == accesskit::Role::Tooltip)
            .map(|node| node.node.label().unwrap_or_default().to_string())
            .collect()
    }

    /// A tip only says more of what is under it: the page keeps its keys while one shows, as it doesn't under a menu.
    #[test]
    fn a_tip_leaves_the_page_its_keys() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Tooltip::new("a", IconButton::new("a", IconName::Plus, "Add"), "Add").into_any_element()
        });
        keys("tab", cx);
        after(Duration::ZERO, cx);
        assert_eq!(tips(cx), ["Add"]);
        assert!(!cx.update(|window, cx| crate::primitives::overlaid(window, cx)));
    }

    /// Focus from the keyboard opens a tip at once; tips show one at a time: the next shuts the one before it.
    #[test]
    fn focus_opens_one_tip_at_a_time_at_once() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .flex()
                .gap(px(40.))
                .child(
                    Tooltip::new(
                        "a",
                        IconButton::new("a", IconName::Plus, "Add").tooltip(None),
                        "Add",
                    )
                    .kbd("a"),
                )
                .child(Tooltip::new(
                    "b",
                    IconButton::new("b", IconName::Plus, "Bump").tooltip(None),
                    "Bump",
                ))
                .into_any_element()
        });
        keys("tab", cx);
        after(Duration::ZERO, cx);
        assert_eq!(tips(cx), ["Add a"]);
        // Pointing at the next opens its tip, and the first shuts though its button keeps focus.
        cx.simulate_mouse_move(inside(74., 10.), None, gpui_kit::Modifiers::none());
        after(Duration::from_millis(400), cx);
        assert_eq!(tips(cx), ["Bump"]);
    }

    /// Escape on what was just focused from the keyboard shuts the tip that focus opens, which shows as it shuts.
    #[test]
    fn escape_as_focus_arrives_shuts_the_tip_it_opens() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Tooltip::new(
                "a",
                IconButton::new("a", IconName::Plus, "Add").tooltip(None),
                "Add",
            )
            .into_any_element()
        });
        keys("tab escape", cx);
        after(Duration::ZERO, cx);
        assert_eq!(tips(cx), ["Add"]);
        after(Duration::from_millis(400), cx);
        assert!(tips(cx).is_empty());
    }

    /// Focus put on what it names opens its tip, as Radix opens one on any focus (given back as a dialog shuts);
    /// focus a press on it brings opens none.
    #[test]
    fn focus_put_there_opens_its_tip_and_a_press_does_not() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Tooltip::new(
                "a",
                IconButton::new("a", IconName::Plus, "Add").tooltip(None),
                "Add",
            )
            .into_any_element()
        });
        // Put there, with no key pressed: the window's next stop.
        cx.update(|window, cx| window.focus_next(cx));
        after(Duration::ZERO, cx);
        after(Duration::from_millis(50), cx);
        assert_eq!(tips(cx), ["Add"]);
        cx.update(|window, cx| window.blur(cx));
        after(Duration::from_millis(400), cx);
        assert!(tips(cx).is_empty());
        // Pressed, it takes the focus and shows no tip for it.
        crate::harness::click(inside(10., 10.), cx);
        after(Duration::from_millis(50), cx);
        assert!(tips(cx).is_empty());
    }

    /// Pointed at, a tip shows after its delay; moved by a scroll round it, it shuts.
    #[test]
    fn a_tip_shuts_when_what_it_names_moves() {
        let mut app = app();
        let shift = std::rc::Rc::new(std::cell::Cell::new(0.));
        let moved = shift.clone();
        let cx = open(&mut app, move |_, _| {
            div()
                .pt(px(40. + moved.get()))
                .child(Tooltip::new(
                    "a",
                    IconButton::new("a", IconName::Plus, "Add").tooltip(None),
                    "Add",
                ))
                .into_any_element()
        });
        cx.simulate_mouse_move(inside(10., 50.), None, gpui_kit::Modifiers::none());
        after(Duration::from_millis(400), cx);
        assert_eq!(tips(cx), ["Add"]);
        // Laid out again elsewhere, it stays; moved by a scroll, it shuts.
        shift.set(10.);
        after(Duration::ZERO, cx);
        after(Duration::ZERO, cx);
        assert_eq!(tips(cx), ["Add"]);
        // The wheel scrolls what holds it, which draws it elsewhere.
        shift.set(30.);
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: inside(10., 60.),
            ..Default::default()
        });
        after(Duration::ZERO, cx);
        after(Duration::from_millis(400), cx);
        assert!(tips(cx).is_empty());
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::within_hull;

    /// What a kept part with a card in it reads of the provider is no reason to draw it again.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_provider_gives_the_same_delays_in_every_frame_until_they_are_others() {
        use std::{cell::RefCell, rc::Rc, time::Duration};

        use gpui_kit::{IntoElement as _, ParentElement as _, RenderOnce, div};

        use super::{Delays, HoverCardProvider, provided};
        use crate::harness::{app, frame, open};

        type Given = Rc<RefCell<Vec<Rc<Delays>>>>;

        #[derive(gpui_kit::IntoElement)]
        struct Reads(Given);

        impl RenderOnce for Reads {
            fn render(
                self,
                _: &mut gpui_kit::Window,
                _: &mut gpui_kit::App,
            ) -> impl gpui_kit::IntoElement {
                (self.0.borrow_mut()).push(provided::<Delays>().expect("a provider"));
                div()
            }
        }

        let (given, delay) = (Given::default(), Rc::new(RefCell::new(100)));
        let mut app = app();
        let (said, waits) = (given.clone(), delay.clone());
        let cx = open(&mut app, move |_, _| {
            HoverCardProvider::new("cards")
                .delay(Duration::from_millis(*waits.borrow()))
                .child(Reads(said.clone()))
                .into_any_element()
        });
        frame(cx);
        frame(cx);
        let first = given.borrow()[0].clone();
        assert!(given.borrow().iter().all(|one| Rc::ptr_eq(one, &first)));
        *delay.borrow_mut() = 200;
        frame(cx);
        let last = given.borrow().last().cloned().expect("drawn");
        assert_eq!(last.delay, Duration::from_millis(200));
        assert_eq!(last.skipping, first.skipping);
    }

    /// A card gone while it showed isn't told to shut when another opens: its owner's handler belongs to nothing.
    #[cfg(feature = "test-support")]
    #[test]
    fn a_card_gone_while_it_showed_is_not_shut() {
        use std::rc::Rc;

        use gpui_kit::{AppContext as _, IntoElement as _, div};

        use super::{Changer, Kept, Showing};
        use crate::harness::{Count, app, frame, open};

        let mut app = app();
        let cx = open(&mut app, |_, _| div().into_any_element());
        let (gone_told, other_told) = (Count::default(), Count::default());
        let changer = |told: &Count, cx: &mut gpui_kit::App| {
            let told = told.clone();
            Changer::new(
                &cx.new(|_| Kept::new(true)),
                None,
                Some(Rc::new(
                    move |open: bool, _: &mut gpui_kit::Window, _: &mut gpui_kit::App| {
                        if !open {
                            told.bump();
                        }
                    },
                )),
            )
        };
        // A card opens, then is gone: nothing holds its state but what shows.
        cx.update(|window, cx| {
            let gone = changer(&gone_told, cx);
            Showing::open(&"gone".into(), &gone, window, cx);
        });
        frame(cx);
        // Another opens, and stays: the one gone isn't told to shut.
        let other = cx.update(|window, cx| {
            let other = changer(&other_told, cx);
            Showing::open(&"other".into(), &other, window, cx);
            other
        });
        frame(cx);
        assert_eq!(gone_told.get(), 0);
        // A third opens: the one still there is told.
        cx.update(|window, cx| {
            let third = changer(&Count::default(), cx);
            Showing::open(&"third".into(), &third, window, cx);
        });
        frame(cx);
        assert_eq!(other_told.get(), 1);
        drop(other);
    }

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

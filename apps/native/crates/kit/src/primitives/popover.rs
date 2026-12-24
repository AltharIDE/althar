//! `primitives/Popover`: a panel a button opens beside itself, a non-modal dialog (Radix's `Popover`).
//!
//! It opens on a press of what opens it (the pointer's click, Enter or Space), and, with `hover`, while the pointer
//! rests on it. Open, focus goes into it (its first control, or the panel itself), Tab goes round inside it, and
//! Escape, a press outside, or what opens it pressed again shuts it; focus goes back to what opened it, unless the
//! panel never took it or a press outside put it elsewhere. A part marked `OWN_ESCAPE` takes the first Escape
//! itself. It pops open from `--scale-pop` about the edge it grows from, and shuts back into it ([`Pop`]).

use std::{cell::Cell, rc::Rc, time::Duration};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, KeyDownEvent, MouseDownEvent,
    ParentElement, Pixels, Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, div, point, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::primitives::tabbing::Tabbing as _;
use crate::{
    ActiveTheme,
    aria::HasPopup,
    control::shadows,
    motion::{Moved, Pop},
    observe::Observe,
    primitives::overlay::{
        Align, Anchored, Change, Changer, EscapeKey, Kept, MakeOpener, OnEscapeKeyDown,
        OnInteractOutside, OnOpenChange, Opening, Outside, Placement, Placing, Presses, Trigger,
        WithOverlay, after_frame, close_layer, current_layer, focus_first_opened, follow,
        give_focus_back, loop_tab, opener,
    },
    primitives::provide::Provide,
    text::Typed,
    theme::colour,
};

/// How long a pointer rests on the button before a hover popover opens, and how long it may be away before it shuts.
pub const HOVER_OPEN: Duration = Duration::from_millis(160);
pub const HOVER_CLOSE: Duration = Duration::from_millis(240);

/// Where focus goes as it opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InitialFocus {
    /// Its first control.
    #[default]
    First,
    /// The panel itself, where its first control is not the likely next step.
    Panel,
}

/// What a story's JSON gives a popover, beside its trigger, children and handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PopoverProps {
    /// What the popover is, for assistive technology.
    pub label: SharedString,
    pub placement: Placement,
    pub align: Align,
    pub width: Option<f32>,
    /// Inner padding: off where the content lays out its own rows.
    pub padded: bool,
    pub initial_focus: InitialFocus,
    /// Open, where the consumer holds it (`open`); `None` where it holds itself.
    pub open: Option<bool>,
    pub default_open: bool,
    /// Opens too while a pointer rests on its button, and stays while the pointer is over the button or the panel.
    pub hover: bool,
}

impl Default for PopoverProps {
    fn default() -> PopoverProps {
        PopoverProps {
            label: SharedString::default(),
            placement: Placement::Below,
            align: Align::Start,
            width: None,
            padded: true,
            initial_focus: InitialFocus::First,
            open: None,
            default_open: false,
            hover: false,
        }
    }
}

/// A panel `trigger` opens beside itself: `Popover::new("listening", Button::new(…), label).child(…)`.
#[derive(IntoElement)]
pub struct Popover {
    id: ElementId,
    trigger: MakeOpener,
    props: PopoverProps,
    children: Vec<AnyElement>,
    on_open_change: Option<OnOpenChange>,
    on_escape_key_down: Option<OnEscapeKeyDown>,
    on_interact_outside: Option<OnInteractOutside>,
    /// How long the pointer rests before a hover popover opens, and how long it may be away before it shuts.
    delays: (Duration, Duration),
    /// The class the web's motion capture names its panel by, once it has gone.
    part: &'static str,
    return_focus: Option<crate::primitives::handlers::Asks>,
    anchor_only: bool,
    /// A consumer's own `from` keyframe: how far in from its right edge it grows from, and how far it starts from
    /// its place.
    entrance: Option<(f32, f32)>,
    /// What it is drawn at while it eases to `props.width` ([`Popover::drawn_width`]).
    drawn_width: Option<(f32, f32)>,
    style: StyleRefinement,
}

impl Popover {
    pub fn new(
        id: impl Into<ElementId>,
        trigger: impl Presses,
        label: impl Into<SharedString>,
    ) -> Popover {
        Popover {
            id: id.into(),
            trigger: opener(trigger),
            props: PopoverProps {
                label: label.into(),
                ..PopoverProps::default()
            },
            children: Vec::new(),
            on_open_change: None,
            on_escape_key_down: None,
            on_interact_outside: None,
            delays: (HOVER_OPEN, HOVER_CLOSE),
            part: "panel",
            return_focus: None,
            anchor_only: false,
            entrance: None,
            drawn_width: None,
            style: StyleRefinement::default(),
        }
    }

    /// Its name, in place of the one it was made with.
    pub fn label(mut self, label: impl Into<SharedString>) -> Popover {
        self.props.label = label.into();
        self
    }

    /// A hover popover's own delays, where a consumer times its own (the work status's preview: 180 ms to open,
    /// 160 ms to shut), in place of [`HOVER_OPEN`] and [`HOVER_CLOSE`].
    pub fn hover_delays(mut self, open: Duration, close: Duration) -> Popover {
        self.delays = (open, close);
        self
    }

    /// The class of the consumer's module its panel has on the web in place of `.panel` (`.preview`), which the
    /// motion capture names it by once it has gone.
    pub fn part(mut self, part: &'static str) -> Popover {
        self.part = part;
        self
    }

    pub fn props(mut self, props: PopoverProps) -> Popover {
        self.props = props;
        self
    }

    pub fn placement(mut self, placement: Placement) -> Popover {
        self.props.placement = placement;
        self
    }

    pub fn align(mut self, align: Align) -> Popover {
        self.props.align = align;
        self
    }

    pub fn width(mut self, width: f32) -> Popover {
        self.props.width = Some(width);
        self
    }

    /// Draws it `width` wide for now, on its way to [`Popover::width`], as a consumer's `transition: width` does:
    /// the width it says it has stays the one it was told. It is placed as `placed_for` wide, the frame before's:
    /// the web places a panel again only once its new size has been seen.
    pub fn drawn_width(mut self, width: f32, placed_for: f32) -> Popover {
        self.drawn_width = Some((width, placed_for));
        self
    }

    /// Enters as a consumer's class says, in place of growing from what opened it: from a point of its own top,
    /// `inset` in from its right edge, starting `dy` from its place (`transform: scale(…) translateY(dy)`). It
    /// shuts as any popover does, into the same point.
    pub fn entrance(mut self, inset: f32, dy: f32) -> Popover {
        self.entrance = Some((inset, dy));
        self
    }

    pub fn padded(mut self, padded: bool) -> Popover {
        self.props.padded = padded;
        self
    }

    pub fn initial_focus(mut self, initial_focus: InitialFocus) -> Popover {
        self.props.initial_focus = initial_focus;
        self
    }

    /// Open as the consumer says, from now on.
    pub fn open(mut self, open: bool) -> Popover {
        self.props.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> Popover {
        self.props.default_open = open;
        self
    }

    pub fn hover(mut self, hover: bool) -> Popover {
        self.props.hover = hover;
        self
    }

    /// What it stands beside is only that (Radix's `Popover.Anchor`, not its `Trigger`): a press of it, Enter or
    /// Space neither opens nor shuts the panel, which its consumer opens (`open`) and a hover may.
    pub fn anchor_only(mut self, anchor_only: bool) -> Popover {
        self.anchor_only = anchor_only;
        self
    }

    /// Whether shutting gives focus back to what opened it (Radix's `onCloseAutoFocus`, its default prevented where
    /// this says no): asked as the panel goes.
    pub fn return_focus(mut self, return_focus: impl Fn(&App) -> bool + 'static) -> Popover {
        self.return_focus = Some(Rc::new(return_focus));
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Popover {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// Escape, before it shuts the panel: prevent its default to take a step back inside it instead.
    pub fn on_escape_key_down(
        mut self,
        on: impl Fn(&mut EscapeKey, &mut Window, &mut App) + 'static,
    ) -> Popover {
        self.on_escape_key_down = Some(Rc::new(on));
        self
    }

    /// A press outside, before it shuts the panel: prevent its default to keep it open.
    pub fn on_interact_outside(
        mut self,
        on: impl Fn(&mut Outside, &mut Window, &mut App) + 'static,
    ) -> Popover {
        self.on_interact_outside = Some(Rc::new(on));
        self
    }
}

impl ParentElement for Popover {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Popover {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The room a popover's panel has where it stands, said to what it holds (`--radix-popover-content-available-height`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopoverRoom(pub Pixels);

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let props = self.props;
        let kept = Kept::of(&id, props.default_open, window, cx);
        let changer = Changer::new(&kept, props.open, self.on_open_change.clone());
        let shown = changer.shown(cx);
        let trigger_focus =
            crate::control::focus_handle(&(id.clone(), "trigger").into(), window, cx)
                .tab_stop(true);
        let panel_focus = crate::control::focus_handle(&(id.clone(), "panel").into(), window, cx);
        if shown {
            super::overlay::opens(&trigger_focus, &panel_focus);
        }

        // Escape: a part that takes it first keeps it, the consumer may prevent it, and otherwise it shuts.
        let on_escape = {
            let (changer, on) = (changer.clone(), self.on_escape_key_down.clone());
            Rc::new(
                move |key: &mut EscapeKey, window: &mut Window, cx: &mut App| {
                    if key.owned() {
                        key.prevent_default();
                    }
                    if let Some(on) = &on {
                        on(key, window, cx);
                    }
                    if !key.default_prevented() {
                        changer.change(false, window, cx);
                    }
                    true
                },
            )
        };
        let change = follow(&kept, shown, on_escape, window, cx);
        // Focus a part of the panel took itself (a field that finds) is the panel's too: as Radix's focus scope, it
        // gives focus back as it shuts.
        if shown && !kept.read(cx).took_focus && panel_focus.contains_focused(window, cx) {
            kept.update(cx, |kept, _| kept.took_focus = true);
        }
        let (took_focus, pointed) = {
            let kept = kept.read(cx);
            (kept.took_focus, kept.pointed)
        };
        match change {
            Change::Opened => {
                // Opened by pointing, focus stays where it was: the panel is only being looked at.
                kept.update(cx, |kept, _| {
                    kept.took_focus = !pointed;
                });
                if !pointed {
                    let (panel, first) = (
                        panel_focus.clone(),
                        props.initial_focus == InitialFocus::First,
                    );
                    after_frame(window, cx, move |window, cx| match first {
                        true => focus_first_opened(&panel, window, cx),
                        false => panel.focus(window, cx),
                    });
                }
            }
            Change::Shut => {
                let interacted = kept.read(cx).interacted_outside;
                kept.update(cx, |kept, _| {
                    kept.pointed = false;
                    kept.took_focus = false;
                });
                // Focus goes back to what opened it, unless it never went into the panel or a press outside moved
                // it.
                // Once it has left: Radix's focus scope gives focus back as the panel unmounts, after its exit.
                if took_focus && !interacted && kept.read(cx).trigger_tracks {
                    let left = window.focused(cx);
                    super::overlay::gives_back(Some(&trigger_focus), window);
                    kept.update(cx, |kept, _| {
                        kept.giving_back = true;
                        kept.left = left;
                        kept.moved_on = false;
                    });
                }
            }
            Change::Same => {}
        }

        let layer = kept.read(cx).layer.clone();
        if let Some(layer) = &layer {
            let (changer, on, anchor) = (
                changer.clone(),
                self.on_interact_outside.clone(),
                kept.read(cx).anchor.clone(),
            );
            layer.on_outside(Rc::new(move |event: &MouseDownEvent, window, cx| {
                let at = event.position;
                let mut outside = Outside::new(at);
                if let Some(on) = &on {
                    on(&mut outside, window, cx);
                }
                // A press on what opens it is its own: it toggles the panel itself.
                if anchor.get().is_some_and(|anchor| anchor.contains(&at)) {
                    outside.prevent_default();
                }
                if !outside.default_prevented() {
                    changer
                        .kept
                        .update(cx, |kept, _| kept.interacted_outside = true);
                    changer.change(false, window, cx);
                }
            }));
        }

        let pop = Pop::sample((id.clone(), "pop"), shown, window, cx);
        if shown || pop.shown {
            if shown && kept.read(cx).giving_back {
                kept.update(cx, |kept, _| kept.giving_back = false);
            }
            let now = window.focused(cx);
            if kept.read(cx).giving_back && now.is_some() && now != kept.read(cx).left {
                kept.update(cx, |kept, _| kept.moved_on = true);
            }
        } else if kept.read(cx).giving_back {
            let left = kept.update(cx, |kept, _| {
                kept.giving_back = false;
                kept.left.take()
            });
            // Unless a press put it elsewhere as the panel went, as Radix's still hears a press outside then.
            let moved = match window.focused(cx) {
                Some(now) => Some(&now) != left.as_ref(),
                None => kept.read(cx).moved_on,
            };
            // Left for a dialog that is still to open, which has the focus then, it is the dialog that gives it back.
            let wanted = self.return_focus.as_ref().is_none_or(|wanted| wanted(cx));
            if wanted {
                super::overlay::gives_back(None, window);
            }
            if !moved && wanted {
                let trigger = trigger_focus.clone();
                after_frame(window, cx, move |window, cx| {
                    give_focus_back(&trigger, window, cx);
                });
            }
        }
        let (anchor, placed, hovered, pressed) = {
            let kept = kept.read(cx);
            (
                kept.anchor.clone(),
                kept.placed.clone(),
                kept.hovered.clone(),
                kept.pressed.clone(),
            )
        };

        let (trigger, tracks) = (self.trigger)(Opening {
            popup: Some(HasPopup::Dialog),
            expanded: Some(shown),
            description: None,
            focus: trigger_focus.clone(),
        });
        kept.update(cx, |kept, _| kept.trigger_tracks = tracks);
        let hover = props.hover;
        let (hover_open, hover_close) = self.delays;
        let part = self.part;
        let entrance = self.entrance;
        // Whether the pointer is on the panel: where one move takes it there from the button, the panel hears it
        // come before the button hears it go, and that going shuts nothing.
        let on_panel = window
            .use_keyed_state((id.clone(), "on-panel"), cx, |_, _| {
                Rc::new(Cell::new(false))
            })
            .read(cx)
            .clone();
        if !shown {
            on_panel.set(false);
        }
        let presses = !self.anchor_only;
        let trigger = Trigger::new(trigger, anchor.clone())
            .kept(hovered, pressed)
            .on_click({
                let changer = changer.clone();
                move |_, window, cx| {
                    if !presses {
                        return;
                    }
                    // Pressed while it shows from pointing, it stays: the press keeps what the pointer opened.
                    let kept = changer.kept.read(cx);
                    if hover && changer.shown(cx) && kept.pointed {
                        changer.kept.update(cx, |kept, _| {
                            kept.pointed = false;
                            kept.timer = None;
                            kept.took_focus = false;
                        });
                        return;
                    }
                    changer.kept.update(cx, |kept, _| kept.pointed = false);
                    let next = !changer.shown(cx);
                    changer.change(next, window, cx);
                }
            })
            .on_key_down({
                let changer = changer.clone();
                move |event: &KeyDownEvent, window, cx| {
                    // A button's click: Enter as it goes down.
                    if presses
                        && event.keystroke.key == "enter"
                        && !event.keystroke.modifiers.modified()
                        && !event.is_held
                    {
                        changer.kept.update(cx, |kept, _| kept.pointed = false);
                        let next = !changer.shown(cx);
                        changer.change(next, window, cx);
                        window.prevent_default();
                    }
                }
            })
            .on_key_up({
                let changer = changer.clone();
                move |event, window, cx| {
                    // and Space as it comes up.
                    if presses
                        && event.keystroke.key == "space"
                        && !event.keystroke.modifiers.modified()
                    {
                        changer.kept.update(cx, |kept, _| kept.pointed = false);
                        let next = !changer.shown(cx);
                        changer.change(next, window, cx);
                        window.prevent_default();
                    }
                }
            })
            .when(hover, |trigger| {
                let (changer, on_panel) = (changer.clone(), on_panel.clone());
                trigger.on_hover(move |entered, window, cx| match entered {
                    true => {
                        changer.cancel(cx);
                        if !changer.shown(cx) {
                            changer.later(true, hover_open, true, window, cx);
                        }
                    }
                    false if on_panel.get() => {}
                    false => leave(&changer, hover_close, window, cx),
                })
            });

        let panel = pop.shown.then(|| {
            let theme = super::retheme::page(cx);
            let viewport = window.viewport_size();
            let available = placed.get().map(|placed| placed.available);
            let max_width =
                (viewport.width - px(16.)).min(available.map_or(viewport.width, |a| a.width));
            let mut panel = div()
                .id((id.clone(), "panel"))
                .role(Role::Dialog)
                .aria_label(props.label.clone())
                .track_focus(&panel_focus)
                .root_type(cx.theme())
                .flex()
                .flex_col()
                .max_w(max_width)
                .when_some(available, |panel, available| panel.max_h(available.height))
                .overflow_y_scroll()
                .bg(colour(theme.paper))
                .border_1()
                .border_color(colour(theme.line_2))
                .rounded(px(tokens::R_LG))
                .shadow(shadows(theme.lift_pop))
                .text_left()
                .opacity(pop.opacity)
                .when(props.padded, |panel| panel.px(px(12.)).py(px(11.)))
                .when_some(
                    self.drawn_width.map(|(width, _)| width).or(props.width),
                    |panel, width| panel.w(px(width)),
                )
                .on_tab(
                    {
                        let panel = panel_focus.clone();
                        move |back, window, cx| {
                            loop_tab(&panel, back, window, cx);
                        }
                    },
                    cx,
                )
                .when(hover, |panel| {
                    let (changer, on_panel) = (changer.clone(), on_panel.clone());
                    panel.on_hover(move |entered, window, cx| {
                        on_panel.set(*entered);
                        match *entered {
                            true => changer.cancel(cx),
                            false => leave(&changer, hover_close, window, cx),
                        }
                    })
                })
                .children(self.children.into_iter().map(|child| {
                    match available {
                        Some(available) => {
                            Provide::new(Rc::new(PopoverRoom(available.height)), child)
                                .into_any_element()
                        }
                        None => child,
                    }
                }));
            panel.style().refine(&self.style);
            if let Some(layer) = &layer {
                let changer = changer.clone();
                layer.on_close(
                    Rc::new(move |window, cx| changer.change(false, window, cx)),
                    cx,
                );
            }
            // `.panel`, as the web's motion capture names it once it has gone.
            crate::observe::say(crate::observe::Said {
                part: Some(part),
                ..Default::default()
            });
            // Its width is inline on the web (`style="width: …"`), which a play reads.
            let observed = |panel: gpui_kit::AnyElement| match props.width {
                Some(width) => crate::observe::dom_element(
                    panel,
                    crate::observe::DomSaid {
                        tag: "div".into(),
                        style: vec![("width".into(), format!("{width}px").into())],
                        ..Default::default()
                    },
                ),
                None => panel,
            };
            // Its origin is its own as it shuts too, as the web's `transform-origin` is; only the entrance moves it.
            let origin = entrance.map(|(inset, _)| inset);
            // Where it is aligned by its end, a new width moves it, a frame late.
            let lag = self
                .drawn_width
                .filter(|_| matches!(props.align, Align::End))
                .map_or(0., |(width, placed_for)| width.round() - placed_for.round());
            // A consumer's entrance moves it too, by a fraction of a pixel as it goes.
            let drawn = match entrance.filter(|_| shown) {
                Some((_, dy)) => {
                    let dy = dy * (1. - pop.opacity);
                    Moved::new(
                        observed(panel.observe().into_any_element()),
                        point(px(lag), px(dy)),
                        1.,
                    )
                    .into_any_element()
                }
                None => observed(panel.observe().into_any_element()),
            };
            Anchored::new(anchor, Placing::new(props.placement, props.align), drawn)
                .scale(pop.scale)
                .grows_from_top_right(origin)
                .placed(placed)
                .layer(layer)
                .inert(!shown)
                .into_any_element()
        });

        WithOverlay::new(trigger, panel, tokens::Z_POPOVER)
    }
}

/// The pointer left the button or the panel: only what pointing opened shuts, after a moment.
fn leave(changer: &Changer, after: Duration, window: &mut Window, cx: &mut App) {
    changer.cancel(cx);
    if changer.shown(cx) && !changer.kept.read(cx).pointed {
        return;
    }
    changer.later(false, after, false, window, cx);
}

/// Wraps a button inside a popover so pressing it also shuts the popover (Radix's `Popover.Close`): after the
/// button's own click, by the pointer, Enter or Space.
#[derive(IntoElement)]
pub struct PopoverClose {
    child: AnyElement,
}

impl PopoverClose {
    pub fn new(child: impl IntoElement) -> PopoverClose {
        PopoverClose {
            child: child.into_any_element(),
        }
    }
}

impl RenderOnce for PopoverClose {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Some(layer) = current_layer() else {
            return self.child;
        };
        Trigger::new(self.child, Rc::new(Cell::new(None)))
            .id("close")
            .on_click(move |_, window, cx| close_layer(layer, window, cx))
            .on_key_up(move |event, window, cx| {
                let key = &event.keystroke;
                if matches!(key.key.as_str(), "enter" | "space") && !key.modifiers.modified() {
                    close_layer(layer, window, cx);
                }
            })
            .into_any_element()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::Duration,
    };

    use gpui_kit::{
        AppContext as _, Context, HeldStates, IntoElement, Modifiers, ParentElement, Pixels, Point,
        Render, VisualTestContext, Window, accesskit,
    };

    use super::{HOVER_CLOSE, HOVER_OPEN, Popover};
    use crate::primitives::{
        Button,
        harness::{after, app, click, nodes, open},
    };

    /// As long again as a panel takes to come and go, so what a timer started has been drawn.
    const SETTLE: Duration = Duration::from_millis(300);
    const LABEL: &str = "What the lead is listening to";

    /// What a test changes of the popover its page draws.
    #[derive(Clone, Copy, Default)]
    struct Given {
        hover: bool,
        open: Option<bool>,
        delays: Option<(Duration, Duration)>,
    }

    /// The page: a popover that opens on pointing, its button "Listening", a button in its panel; what it says of
    /// opening and shutting is kept.
    fn page(
        app: &mut gpui_kit::TestAppContext,
        given: Given,
    ) -> (&mut VisualTestContext, Rc<RefCell<Vec<bool>>>) {
        let said: Rc<RefCell<Vec<bool>>> = Rc::default();
        let heard = said.clone();
        let cx = open(app, move |_, _| {
            let heard = heard.clone();
            let mut popover = Popover::new("listening", Button::new("trigger", "Listening"), LABEL)
                .hover(given.hover)
                .on_open_change(move |open, _, _| heard.borrow_mut().push(open))
                .child(Button::new("stop", "Stop listening"));
            if let Some(open) = given.open {
                popover = popover.open(open);
            }
            if let Some((open, close)) = given.delays {
                popover = popover.hover_delays(open, close);
            }
            popover.into_any_element()
        });
        (cx, said)
    }

    fn trigger(cx: &mut VisualTestContext) -> Point<Pixels> {
        nodes(cx)
            .into_iter()
            .find(|node| {
                node.node.role() == accesskit::Role::Button
                    && node.node.label() == Some("Listening")
            })
            .expect("its button")
            .bounds
            .center()
    }

    fn panel(cx: &mut VisualTestContext) -> Option<Point<Pixels>> {
        nodes(cx)
            .into_iter()
            .find(|node| {
                node.node.role() == accesskit::Role::Dialog && node.node.label() == Some(LABEL)
            })
            .map(|node| node.bounds.center())
    }

    fn point_at(at: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(at, None, Modifiers::none());
        after(Duration::ZERO, cx);
    }

    /// Off everything: the window's far corner.
    fn leave(cx: &mut VisualTestContext) {
        point_at(gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(500.)), cx);
    }

    /// Shutting, what is in it takes no press: the page under it does.
    #[test]
    fn what_it_holds_takes_no_press_as_it_shuts() {
        let mut app = app();
        let stopped: Rc<Cell<usize>> = Rc::default();
        let heard = stopped.clone();
        let cx = open(&mut app, move |_, _| {
            let heard = heard.clone();
            Popover::new("listening", Button::new("trigger", "Listening"), LABEL)
                .child(
                    Button::new("stop", "Stop listening")
                        .on_click(move |_, _, _| heard.set(heard.get() + 1)),
                )
                .into_any_element()
        });
        let at = trigger(cx);
        click(at, cx);
        after(SETTLE, cx);
        let stop = panel(cx).expect("its panel");
        click(stop, cx);
        assert_eq!(stopped.get(), 1);
        cx.simulate_keystrokes("escape");
        assert!(panel(cx).is_some(), "it is still going");
        click(stop, cx);
        assert_eq!(stopped.get(), 1);
    }

    /// Open in a screen that is hidden and kept, it takes no key there, and is open again with the screen, Escape its own.
    #[test]
    fn hidden_with_its_screen_it_takes_no_key_and_is_open_as_the_screen_is_back() {
        struct Screen;
        impl Render for Screen {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                Popover::new("listening", Button::new("trigger", "Listening"), LABEL)
                    .child(Button::new("stop", "Stop listening"))
            }
        }
        let mut app = app();
        let shown = Rc::new(Cell::new(true));
        let (shows, states) = (shown.clone(), HeldStates::default());
        let screen = app.update(|cx| cx.new(|_| Screen));
        let cx = open(&mut app, move |_, _| {
            let screen = (shows.get()).then(|| screen.clone().kept().holding(&states));
            gpui_kit::div().children(screen).into_any_element()
        });
        let show = |on: bool, cx: &mut VisualTestContext| {
            shown.set(on);
            cx.update(|window, _| window.refresh());
            after(SETTLE, cx);
        };
        let at = trigger(cx);
        click(at, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_some());
        show(false, cx);
        assert!(panel(cx).is_none());
        cx.simulate_keystrokes("escape");
        after(SETTLE, cx);
        show(true, cx);
        assert!(panel(cx).is_some(), "the key wasn't its");
        cx.simulate_keystrokes("escape");
        after(SETTLE, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_none());
    }

    /// Focus goes back to what opened it once it has gone, unless another button was pressed as it went.
    #[test]
    fn a_press_elsewhere_as_it_goes_keeps_the_focus() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let trigger = Button::new("trigger", "Listening");
            gpui_kit::div()
                .child(
                    Popover::new("listening", trigger, LABEL)
                        .child(Button::new("stop", "Stop listening")),
                )
                .child(Button::new("again", "Run again"))
                .into_any_element()
        });
        let focused = |cx: &mut VisualTestContext| cx.update(|window, cx| window.focused(cx));
        let again = (nodes(cx).into_iter())
            .find(|node| node.node.label() == Some("Run again"))
            .expect("the button")
            .bounds
            .center();
        click(again, cx);
        let on_again = focused(cx).expect("the button pressed");
        let at = trigger(cx);
        // Opened and shut, then the same with the other button pressed as it goes.
        let mut shut = |presses: bool| {
            click(at, cx);
            after(SETTLE, cx);
            cx.simulate_keystrokes("escape");
            if presses {
                assert!(panel(cx).is_some(), "it is still going");
                click(again, cx);
            }
            after(SETTLE, cx);
            after(SETTLE, cx);
            assert!(panel(cx).is_none());
            focused(cx).expect("a button")
        };
        assert_ne!(shut(false), on_again);
        assert_eq!(shut(true), on_again);
        // Put down since, it still isn't given back: it went on from here.
        click(at, cx);
        after(SETTLE, cx);
        cx.simulate_keystrokes("escape");
        click(again, cx);
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            window.blur(cx);
        });
        after(SETTLE, cx);
        after(SETTLE, cx);
        assert_eq!(focused(cx), None);
    }

    /// Shut by Escape, its button shows its focus, and goes on as the pointer moves: a press hides it.
    #[test]
    fn a_focus_ring_outlasts_the_pointers_moves() {
        let shows =
            |cx: &mut VisualTestContext| cx.update(|window, _| crate::control::focus_shows(window));
        let mut app = app();
        let (cx, _) = page(&mut app, Given::default());
        let at = trigger(cx);
        click(at, cx);
        after(SETTLE, cx);
        assert!(!shows(cx));
        cx.simulate_keystrokes("escape");
        after(SETTLE, cx);
        assert!(shows(cx));
        leave(cx);
        assert!(shows(cx));
        click(at, cx);
        assert!(!shows(cx));
    }

    /// It opens once the pointer rests on its button, and closes once it has gone.
    #[test]
    fn opens_once_the_pointer_rests_and_closes_once_it_has_gone() {
        let mut app = app();
        let (cx, said) = page(
            &mut app,
            Given {
                hover: true,
                ..Given::default()
            },
        );
        let at = trigger(cx);
        point_at(at, cx);
        after(HOVER_OPEN - Duration::from_millis(20), cx);
        assert!(panel(cx).is_none());
        after(SETTLE, cx);
        assert!(panel(cx).is_some());
        assert_eq!(said.borrow().last(), Some(&true));
        leave(cx);
        after(HOVER_CLOSE - Duration::from_millis(20), cx);
        assert!(panel(cx).is_some());
        after(SETTLE, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_none());
        assert_eq!(said.borrow().last(), Some(&false));
    }

    /// It doesn't open where the pointer passes over its button without resting.
    #[test]
    fn a_pointer_passing_over_opens_nothing() {
        let mut app = app();
        let (cx, said) = page(
            &mut app,
            Given {
                hover: true,
                ..Given::default()
            },
        );
        let at = trigger(cx);
        point_at(at, cx);
        after(HOVER_OPEN / 2, cx);
        leave(cx);
        after(HOVER_OPEN + HOVER_CLOSE, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_none());
        assert!(said.borrow().is_empty());
    }

    /// It stays while the pointer goes from its button onto the panel, and closes once it leaves that too.
    #[test]
    fn stays_while_the_pointer_is_on_its_panel() {
        let mut app = app();
        let (cx, _) = page(
            &mut app,
            Given {
                hover: true,
                ..Given::default()
            },
        );
        let at = trigger(cx);
        point_at(at, cx);
        after(HOVER_OPEN, cx);
        after(SETTLE, cx);
        let on_panel = panel(cx).expect("its panel");
        point_at(on_panel, cx);
        after(HOVER_CLOSE * 2, cx);
        assert!(panel(cx).is_some());
        leave(cx);
        after(HOVER_CLOSE, cx);
        after(SETTLE, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_none());
    }

    /// It stays where the pointer reaches its panel as it still pops open, and presses a button in it.
    #[test]
    fn stays_where_a_button_in_its_panel_is_pressed_as_it_opens() {
        let mut app = app();
        let (cx, _) = page(
            &mut app,
            Given {
                hover: true,
                ..Given::default()
            },
        );
        let at = trigger(cx);
        point_at(at, cx);
        after(HOVER_OPEN, cx);
        let on_panel = panel(cx).expect("its panel");
        cx.simulate_mouse_move(on_panel, None, Modifiers::none());
        cx.simulate_click(on_panel, Modifiers::none());
        after(HOVER_CLOSE * 2, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_some());
    }

    /// It stays once its button is pressed while it shows from pointing, though the pointer then goes; pressed again,
    /// it closes as any popover.
    #[test]
    fn a_press_keeps_what_pointing_opened() {
        let mut app = app();
        let (cx, _) = page(
            &mut app,
            Given {
                hover: true,
                ..Given::default()
            },
        );
        let at = trigger(cx);
        point_at(at, cx);
        after(HOVER_OPEN, cx);
        after(SETTLE, cx);
        click(at, cx);
        assert!(panel(cx).is_some());
        leave(cx);
        after(HOVER_CLOSE * 2, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_some());
        click(at, cx);
        after(SETTLE, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_none());
    }

    /// It stays where it was opened by a press, though the pointer then goes; pointing at it again starts nothing.
    #[test]
    fn stays_where_a_press_opened_it() {
        let mut app = app();
        let (cx, _) = page(
            &mut app,
            Given {
                hover: true,
                ..Given::default()
            },
        );
        let at = trigger(cx);
        click(at, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_some());
        leave(cx);
        after(HOVER_CLOSE * 2, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_some());
        point_at(at, cx);
        after(HOVER_OPEN * 2, cx);
        assert!(panel(cx).is_some());
    }

    /// It opens only on a press without being asked to open on pointing.
    #[test]
    fn opens_only_on_a_press_unless_asked() {
        let mut app = app();
        let (cx, _) = page(&mut app, Given::default());
        let at = trigger(cx);
        point_at(at, cx);
        after(HOVER_OPEN * 2, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_none());
        click(at, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_some());
        leave(cx);
        after(HOVER_CLOSE * 2, cx);
        after(SETTLE, cx);
        assert!(panel(cx).is_some());
    }

    /// Where its owner keeps whether it is open, pointing asks and shows nothing until the owner says.
    #[test]
    fn asks_its_owner_who_keeps_whether_it_is_open() {
        let mut app = app();
        let (cx, said) = page(
            &mut app,
            Given {
                hover: true,
                open: Some(false),
                ..Given::default()
            },
        );
        let at = trigger(cx);
        point_at(at, cx);
        after(HOVER_OPEN, cx);
        after(SETTLE, cx);
        assert_eq!(*said.borrow(), [true]);
        assert!(panel(cx).is_none());
    }

    /// A consumer's own delays are the ones it waits: the work status's preview opens after 180 ms.
    #[test]
    fn waits_the_delays_it_is_given() {
        let mut app = app();
        let delays = (Duration::from_millis(400), Duration::from_millis(60));
        let (cx, _) = page(
            &mut app,
            Given {
                hover: true,
                delays: Some(delays),
                ..Given::default()
            },
        );
        let at = trigger(cx);
        point_at(at, cx);
        // Past the kit's own delay, and not yet its own.
        after(HOVER_OPEN + Duration::from_millis(100), cx);
        assert!(panel(cx).is_none());
        after(SETTLE, cx);
        assert!(panel(cx).is_some());
    }

    /// Taken off the page while it is open, as what holds it goes, it leaves the window's keys to the page.
    #[test]
    fn taken_away_while_open_it_leaves_nothing_over_the_page() {
        let mut app = app();
        let there = Rc::new(Cell::new(true));
        let shown = there.clone();
        let cx = open(&mut app, move |_, _| {
            let mut page = gpui_kit::div();
            if shown.get() {
                page = page.child(
                    Popover::new("listening", Button::new("trigger", "Listening"), LABEL)
                        .default_open(true)
                        .child(Button::new("stop", "Stop listening")),
                );
            }
            page.into_any_element()
        });
        after(SETTLE, cx);
        assert!(cx.update(|window, cx| crate::primitives::overlaid(window, cx)));
        there.set(false);
        cx.update(|window, _| window.refresh());
        after(SETTLE, cx);
        after(SETTLE, cx);
        assert!(!cx.update(|window, cx| crate::primitives::overlaid(window, cx)));
    }
}

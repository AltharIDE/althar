//! What every control of the kit shares, as base.css and the controls' modules write it:
//!
//! - [`Pointer`]: where the pointer and the keyboard have it, `:hover`, `:active` and `:focus-visible`, kept so a part
//!   can ease its colours between them as a CSS `transition` does, with any state the gallery forces
//!   ([`crate::forced`]);
//! - [`focus_ring`]: base.css's one focus ring, `outline: 1.5px solid var(--signal); outline-offset: 1px`, shown only
//!   for the keyboard (`:focus-visible`);
//! - [`eased`]: a colour eased to where it's going, as `transition: background var(--fast) var(--ease)` eases it;
//! - [`shadows`] and [`edge`]: a `box-shadow` from the tokens, and the inset hairline (`inset 0 0 0 1px`) most
//!   controls are drawn with;
//! - [`fieldset`]: `<fieldset disabled>`, which turns off every control drawn in it.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use std::panic::Location;

/// Set as what is in a disabled [`fieldset`] is drawn.
struct FieldsetOff;

impl Global for FieldsetOff {}

/// Whether what is being drawn is in a disabled [`fieldset`]: a control is off then, whatever it was told itself.
pub fn fieldset_disabled(cx: &App) -> bool {
    cx.has_global::<FieldsetOff>()
}

/// `<fieldset disabled={disabled}>` around `child`: while it is disabled, the kit's controls in it are drawn off, take no
/// press and no focus, and say they are disabled. What a part draws apart, over the window, isn't in it.
pub fn fieldset(disabled: bool, child: impl IntoElement) -> Fieldset {
    Fieldset {
        disabled,
        child: child.into_any_element(),
    }
}

/// [`fieldset`]'s element. It lays out and draws as its child does.
pub struct Fieldset {
    disabled: bool,
    child: AnyElement,
}

/// Runs `draw` in a disabled fieldset where `disabled` says, and as it was otherwise: how a part drawn alone is drawn
/// as it was where it stands.
pub(crate) fn within_fieldset<T>(
    disabled: bool,
    cx: &mut App,
    draw: impl FnOnce(&mut App) -> T,
) -> T {
    let sets = disabled && !fieldset_disabled(cx);
    if sets {
        cx.set_global(FieldsetOff);
    }
    let drawn = draw(cx);
    if sets {
        cx.remove_global::<FieldsetOff>();
    }
    drawn
}

impl Element for Fieldset {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout = within_fieldset(self.disabled, cx, |cx| {
            self.child.request_layout(window, cx)
        });
        (layout, ())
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
        within_fieldset(self.disabled, cx, |cx| {
            self.child.prepaint(window, cx);
        });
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
        within_fieldset(self.disabled, cx, |cx| self.child.paint(window, cx));
    }
}

static UNFELT: AtomicBool = AtomicBool::new(false);

/// Presses from now on as Testing Library's user-event makes them, or as a person makes them again: its events reach
/// the parts' handlers, but no part shows the pointer over it or holding it down (`:hover`, `:active`), as no browser
/// does for events a script made. The gallery's motion capture plays a story so, as the web's does.
pub fn unfelt_pointer(on: bool) {
    UNFELT.store(on, Ordering::Relaxed);
}

/// Whether the pointer's presses aren't shown ([`unfelt_pointer`]).
pub fn unfelt() -> bool {
    UNFELT.load(Ordering::Relaxed)
}

static SCRIPTED: AtomicBool = AtomicBool::new(false);

/// Focus from now on as a page a script plays shows it, or as a person's again: no pointer a browser felt moved it, so
/// `:focus-visible` holds of whatever has it. The gallery captures so, as the web's stories are played.
pub fn scripted_focus(on: bool) {
    SCRIPTED.store(on, Ordering::Relaxed);
}

/// Whether focus shows where it is (`:focus-visible`): the last press was a key's, whatever the pointer has moved over
/// since, or a script moved it ([`scripted_focus`]).
pub fn focus_shows(window: &Window) -> bool {
    SCRIPTED.load(Ordering::Relaxed) || window.focus_is_visible()
}

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, BoxShadow, Div, Element, ElementId, Entity,
    FocusHandle, Global, GlobalElementId, Hsla, InspectorElementId, IntoElement, KeyDownEvent,
    KeyUpEvent, LayoutId, MouseButton, Pixels, Rgba, SharedString, StatefulInteractiveElement,
    Styled, Window,
    base::{Interpolate, Transition, transition},
    canvas, div, point, px, size,
};

use crate::{
    ActiveTheme, forced::Forced, foundations::loops::seen_over, slot::SlotHandler, theme::colour,
};

/// Where the pointer and the keyboard have a control: `:hover`, `:active` and `:focus-visible`, as CSS reads them,
/// with what a `States` cell forces on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pointer {
    /// `:hover`: the pointer is over it.
    pub hovered: bool,
    /// `:active`: pressed by the pointer, from the press until the button goes up anywhere, or by Space while it's
    /// held on the focused control.
    pub held: bool,
    /// `:focus-visible`: focused, and from the keyboard.
    pub focus_visible: bool,
}

thread_local! {
    /// The innermost control the press now going up through the page began on.
    static BEGAN_ON: std::cell::RefCell<Option<ElementId>> = const { std::cell::RefCell::new(None) };
    /// The innermost control the press now going up through the page is let go on.
    static ENDED_ON: std::cell::RefCell<Option<ElementId>> = const { std::cell::RefCell::new(None) };
}

/// The innermost control the press now being heard began on: what holds several (a card with buttons of its own) asks
/// whose it is.
pub fn press_began_on() -> Option<ElementId> {
    BEGAN_ON.with_borrow(Clone::clone)
}

/// The innermost control the press now being heard is let go on. A browser's click is of what holds both ends of a press:
/// one that goes from a card's title to a button of the card's is neither's.
pub fn press_ended_on() -> Option<ElementId> {
    ENDED_ON.with_borrow(Clone::clone)
}

fn ends_on(id: &ElementId, cx: &mut App) {
    ENDED_ON.with_borrow_mut(|on| {
        on.get_or_insert_with(|| id.clone());
    });
    cx.defer(|_| ENDED_ON.with_borrow_mut(|on| *on = None));
}

fn begins_on(id: &ElementId, cx: &mut App) {
    BEGAN_ON.with_borrow_mut(|on| {
        on.get_or_insert_with(|| id.clone());
    });
    cx.defer(|_| BEGAN_ON.with_borrow_mut(|on| *on = None));
}

/// Whether the pointer is over a control and holds it down, kept across frames.
#[derive(Clone, Copy, Default)]
struct Held {
    hovered: bool,
    held: bool,
}

impl Pointer {
    /// Where the control `id` is now, focused through `focus`, with `forced` shown as if it were so.
    pub fn read(
        id: &ElementId,
        focus: &FocusHandle,
        forced: Forced,
        window: &mut Window,
        cx: &mut App,
    ) -> Pointer {
        let forced = forced.or(crate::forced::on_control(id));
        let state = match unfelt() {
            true => Held::default(),
            false => *held(id, window, cx).read(cx),
        };
        Pointer {
            hovered: state.hovered || forced.hover,
            held: state.held || forced.pressed,
            focus_visible: (focus.is_focused(window) && focus_shows(window))
                || forced.focus_visible,
        }
    }

    /// Follows the pointer and Space over `part`, the control `id`, so the next [`Pointer::read`] knows them.
    pub fn track<E: StatefulInteractiveElement>(
        id: &ElementId,
        part: E,
        window: &mut Window,
        cx: &mut App,
    ) -> E {
        Pointer::track_hearing(id, part, None, window, cx)
    }

    /// [`Pointer::track`], with `also` told as the pointer comes onto `part` and leaves it, after its own: what a
    /// slot puts on it ([`crate::slot::Slotted::on_hover`]).
    pub fn track_hearing<E: StatefulInteractiveElement>(
        id: &ElementId,
        part: E,
        also: Option<SlotHandler<bool>>,
        window: &mut Window,
        cx: &mut App,
    ) -> E {
        let state = held(id, window, cx);
        let set = |change: fn(&mut Held, bool)| {
            let state = state.clone();
            move |on: bool, window: &mut Window, cx: &mut App| {
                let before = *state.read(cx);
                let mut after = before;
                change(&mut after, on);
                if (after.hovered, after.held) != (before.hovered, before.held) {
                    state.update(cx, |state, _| *state = after);
                    window.refresh();
                }
            }
        };
        let hover = set(|state, on| state.hovered = on);
        let (press, release, release_out) = (
            set(|state, on| state.held = on),
            set(|state, on| state.held = on),
            set(|state, on| state.held = on),
        );
        let (space_down, space_up) = (
            set(|state, on| state.held = on),
            set(|state, on| state.held = on),
        );
        part.on_hover(move |hovered, window, cx| {
            hover(*hovered, window, cx);
            if let Some(also) = &also {
                also(hovered, window, cx);
            }
        })
        .on_mouse_down(MouseButton::Left, {
            let id = id.clone();
            move |_, window, cx| {
                begins_on(&id, cx);
                press(true, window, cx)
            }
        })
        .on_mouse_up(MouseButton::Left, {
            let id = id.clone();
            move |_, _, cx| ends_on(&id, cx)
        })
        // As the event goes down to it: a click that stops the event where it is heard (a step in a card's strip,
        // whose press isn't the card's) is heard before this would be on its way back up, and `:active` would stay.
        .capture_any_mouse_up(move |event, window, cx| {
            if event.button == MouseButton::Left {
                release(false, window, cx)
            }
        })
        .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
            release_out(false, window, cx)
        })
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if is_space(&event.keystroke) {
                space_down(true, window, cx);
            }
        })
        .on_key_up(move |event: &KeyUpEvent, window, cx| {
            if is_space(&event.keystroke) {
                space_up(false, window, cx);
            }
        })
    }
}

fn is_space(keystroke: &gpui_kit::Keystroke) -> bool {
    keystroke.key == "space" && !keystroke.modifiers.modified()
}

fn held(id: &ElementId, window: &mut Window, cx: &mut App) -> Entity<Held> {
    window.use_passing_state((id.clone(), "pointer"), cx, |_, _| Held::default())
}

/// The ids of what a list draws of `values`, each told apart by its own; one that comes again, which none should, by which
/// of them it is, as two of one id would share their focus and where the pointer has them.
pub fn own_ids<'a>(
    id: &ElementId,
    part: &str,
    values: impl IntoIterator<Item = &'a SharedString>,
) -> Vec<ElementId> {
    let mut seen: std::collections::HashMap<&str, usize> = Default::default();
    (values.into_iter())
        .map(|value| {
            let nth = seen.entry(value).or_default();
            *nth += 1;
            let own = match nth {
                1 => format!("{part}-{value}"),
                nth => format!("{part}-{value}\u{0}{nth}"),
            };
            (id.clone(), own).into()
        })
        .collect()
}

/// base.css's focus ring round a part whose corners are `radius`, `offset` outside its edge (`outline-offset`):
/// `1.5px solid var(--signal)`, its corners following the part's as Chromium draws an outline round rounded corners.
/// Put it last in a part that is `relative`, so it's drawn over what the part holds, as an outline is.
pub fn focus_ring(radius: f32, offset: f32, cx: &App) -> impl IntoElement + use<> {
    let ink = colour(tokens::root::focus_ring(cx.theme().tokens));
    round_what_holds_it(
        outline(radius, offset, FOCUS_WIDTH, ink),
        offset + FOCUS_WIDTH,
    )
}

/// An `outline` of `width` round a part whose corners are `radius`, `offset` outside its edge, as Chromium draws one
/// round rounded corners: its inner edge rounded `radius + offset`, its outer `radius + offset + width`.
pub fn outline(radius: f32, offset: f32, width: f32, ink: Hsla) -> Div {
    let out = px(-(offset + width));
    div()
        .absolute()
        .top(out)
        .left(out)
        .right(out)
        .bottom(out)
        .rounded(px(radius + offset + width))
        .border(px(width))
        .border_color(ink)
}

/// An [`outline`] `out` past the box it is put in, on every side, laid out by itself: the box it is in, and what scrolls
/// that one, hold nothing more for it. Put it last, as [`focus_ring`].
pub fn round_what_holds_it(ring: Div, out: f32) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let side = |length: Pixels| (length + px(2. * out)).max(px(0.));
            let around = size(side(bounds.size.width), side(bounds.size.height));
            let mut ring = (ring.relative().inset_0())
                .w(around.width)
                .h(around.height)
                .into_any_element();
            let at = bounds.origin - point(px(out), px(out));
            ring.prepaint_as_root(at, around.map(AvailableSpace::Definite), window, cx);
            ring
        },
        |_, mut ring, window, cx| ring.paint(window, cx),
    )
    .absolute()
    .inset_0()
}

/// base.css's `outline-offset`, for a part that sets none of its own.
pub const FOCUS_OFFSET: f32 = tokens::root::FOCUS_RING_OFFSET;

/// How wide base.css's ring is.
pub const FOCUS_WIDTH: f32 = tokens::root::FOCUS_RING_WIDTH;

/// A colour as CSS interpolates one between two: in sRGB, its channels premultiplied by its alpha, so a fade to
/// transparent keeps its hue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Premultiplied(pub(crate) [f32; 4]);

impl From<Hsla> for Premultiplied {
    fn from(colour: Hsla) -> Premultiplied {
        let Rgba { r, g, b, a } = Rgba::from(colour);
        Premultiplied([r * a, g * a, b * a, a])
    }
}

impl From<Premultiplied> for Hsla {
    fn from(Premultiplied([r, g, b, a]): Premultiplied) -> Hsla {
        match a {
            0. => Rgba {
                r: 0.,
                g: 0.,
                b: 0.,
                a: 0.,
            }
            .into(),
            a => Rgba {
                r: r / a,
                g: g / a,
                b: b / a,
                a,
            }
            .into(),
        }
    }
}

impl Interpolate for Premultiplied {
    fn interpolate(&self, target: &Premultiplied, progress: f32) -> Premultiplied {
        let mut mixed = self.0;
        for (channel, to) in mixed.iter_mut().zip(target.0) {
            *channel += (to - *channel) * progress;
        }
        Premultiplied(mixed)
    }
}

/// `target`, eased to from wherever the colour `id` was, as `transition: <property> var(--fast) var(--ease)` eases a
/// colour that changes. The first time it's drawn it is `target` at once; with less motion it always is.
pub fn eased(id: impl Into<ElementId>, target: Hsla, window: &mut Window, cx: &mut App) -> Hsla {
    eased_over(id, target, tokens::FAST, tokens::EASE, window, cx)
}

/// [`eased`] over another time and easing.
pub fn eased_over(
    id: impl Into<ElementId>,
    target: Hsla,
    duration: Duration,
    easing: tokens::Easing,
    window: &mut Window,
    cx: &mut App,
) -> Hsla {
    let policy = Transition::new(seen_over(duration)).ease(move |progress| easing.sample(progress));
    transition(
        (id.into(), "eased"),
        Premultiplied::from(target),
        policy,
        window,
        cx,
    )
    .into()
}

/// A number eased as [`eased`] eases a colour: an `opacity` under `transition: opacity var(--fast) var(--ease)`.
pub fn eased_number(
    id: impl Into<ElementId>,
    target: f32,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    eased_number_over(id, target, tokens::FAST, tokens::EASE, window, cx)
}

/// [`eased_number`] over another time and easing.
pub fn eased_number_over(
    id: impl Into<ElementId>,
    target: f32,
    duration: Duration,
    easing: tokens::Easing,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let policy = Transition::new(seen_over(duration)).ease(move |progress| easing.sample(progress));
    transition((id.into(), "eased-number"), target, policy, window, cx)
}

/// CSS's `linear` timing function, for a transition that names it.
pub const LINEAR: tokens::Easing = tokens::Easing::Linear(&[
    tokens::LinearPoint::new(0., 0.),
    tokens::LinearPoint::new(1., 1.),
]);

/// A `box-shadow` from the tokens, as GPUI draws one: each shadow's blur given as its deviation.
pub fn shadows(list: &[tokens::Shadow]) -> Vec<BoxShadow> {
    list.iter()
        .map(|shadow| BoxShadow {
            color: colour(shadow.colour),
            offset: point(px(shadow.x), px(shadow.y)),
            blur_radius: px(shadow.sigma()),
            spread_radius: px(shadow.spread),
            inset: shadow.inset,
        })
        .collect()
}

/// `inset 0 0 0 <width> <colour>`: a hairline inside a part's edge, drawn over its background.
pub fn edge(width: f32, colour: Hsla) -> BoxShadow {
    BoxShadow {
        color: colour,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(width),
        inset: true,
    }
}

/// [`shadows`] with each colour faded to `share` of itself: a shadow list part way through a transition to or from
/// none, as CSS pads the shorter list with transparent shadows.
pub fn faded(list: &[tokens::Shadow], share: f32) -> Vec<BoxShadow> {
    shadows(list)
        .into_iter()
        .map(|mut shadow| {
            shadow.color = shadow.color.opacity(share);
            shadow
        })
        .collect()
}

/// Gives what is being drawn the focus, in the frame that draws it: something just opened, or put where another was. Not
/// after it: a key pressed while the window waits to be drawn is given out as soon as it is, and would find the focus
/// where it was, on what may be there no longer. What the focus changes of what was drawn before it is drawn after.
pub fn focus_as_drawn(focus: &FocusHandle, window: &mut Window, cx: &mut App) {
    focus.focus(window, cx);
    window.defer(cx, |window, _| window.draw_what_changed());
}

/// A control's own `FocusHandle`, kept with it across frames, for as long as it is drawn: hidden with its screen, it has no
/// focus to come back to, as a page's has none.
pub fn focus_handle(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window
        .use_passing_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone()
}

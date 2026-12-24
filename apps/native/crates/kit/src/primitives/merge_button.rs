//! `primitives/MergeButton`: Merge, and where a merge stands once pressed. Merging normally is the button; bypassing
//! the queue is a separate, explicitly named action in a menu beside it, offered only where the host allows it.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use althar_tokens::{self as tokens, motion::spring_easing};
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Pixels, Point, Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Visibility, Window, canvas, div, point, prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _, Live},
    control::{edge, shadows},
    css::{El, Module, el},
    dom::Unsaid,
    foundations::{Icon, IconName},
    motion::{self, Transform, moved},
    observe::{self, Observe as _, ObservePart as _},
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, Menu, MenuItem, NextStep, Presses, SplitButton,
        VisuallyHidden, handlers::Then, ring,
    },
    theme::{colour, wash},
};

static STYLES: Module = Module::new("primitives/MergeButton/MergeButton.module.css");

/// What a status says of itself, as Chromium gives `role="status"`: it is read out politely as it changes.
fn polite() -> Aria {
    Aria {
        live: Some(Live::Polite),
        ..Aria::default()
    }
}

/// A press is answered where it was made, or by the card it went with: not one that comes long after, pressed
/// elsewhere (feel.ts's `ANSWERS_WITHIN`).
pub const ANSWERS_WITHIN: Duration = Duration::from_millis(1000);

thread_local! {
    /// Merge's presses not answered yet by a card that moved as it was pressed.
    static PRESSES: RefCell<Vec<Instant>> = const { RefCell::new(Vec::new()) };
}

/// How far a press gives, before it springs back.
pub(super) const GIVES: f32 = 0.94;

/// Where each Merge was drawn since a card's feel last asked: Merge, or its answer to a press (`data-merge`).
#[derive(Default)]
struct Drawn(std::collections::HashMap<ElementId, Bounds<Pixels>>);

impl gpui_kit::Global for Drawn {}

/// Says where a Merge is drawn, over it.
fn placed(id: &ElementId) -> impl IntoElement + use<> {
    let id = id.clone();
    canvas(
        move |bounds, _, cx| {
            cx.default_global::<Drawn>().0.insert(id, bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Where Merge is in a card, for the card's own feel ([`crate::primitives::MergeFeel`]), which is drawn last in it.
pub(super) fn merge_in(card: Bounds<Pixels>, cx: &mut App) -> Option<Bounds<Pixels>> {
    let drawn = &mut cx.default_global::<Drawn>().0;
    let id = (drawn.iter())
        .find(|(_, merge)| card.contains(&merge.center()))
        .map(|(id, _)| id.clone())?;
    drawn.remove(&id)
}

/// Merge pressed, to be answered by the card it moves with, where it moves at once (feel.ts's `notePress`).
pub fn note_press(at: Instant) {
    PRESSES.with(|presses| presses.borrow_mut().push(at));
}

/// Whether Merge was pressed just now with nothing answering it yet: the card that takes it answers it (feel.ts's
/// `takePress`).
pub fn take_press(now: Instant) -> bool {
    PRESSES.with(|presses| {
        let mut presses = presses.borrow_mut();
        presses.retain(|at| now.saturating_duration_since(*at) <= ANSWERS_WITHIN);
        match presses.is_empty() {
            true => false,
            false => {
                presses.remove(0);
                true
            }
        }
    })
}

/// Where a merge stands once pressed: shown in the button's place, so it can't be pressed again. `Waiting`: Merge when
/// checks pass was pressed, and it merges once they do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MergeStanding {
    Merging,
    Queued,
    Merged,
    Waiting,
}

/// Merge: `MergeButton::new("merge").on_merge(…)`, with `on_bypass_queue` only where the host allows this viewer to
/// bypass its queue.
#[derive(IntoElement)]
pub struct MergeButton {
    id: ElementId,
    words: Option<SharedString>,
    on_merge: Option<Then>,
    on_bypass_queue: Option<Then>,
    queued: bool,
    standing: Option<MergeStanding>,
    strip: bool,
    when_green: bool,
    on_leave: Option<Then>,
    variant: ButtonVariant,
    size: ButtonSize,
    busy: bool,
    disabled: bool,
    label: Option<SharedString>,
    style: StyleRefinement,
}

impl MergeButton {
    pub fn new(id: impl Into<ElementId>) -> MergeButton {
        MergeButton {
            id: id.into(),
            words: None,
            on_merge: None,
            on_bypass_queue: None,
            queued: false,
            standing: None,
            strip: false,
            when_green: false,
            on_leave: None,
            variant: ButtonVariant::Signal,
            size: ButtonSize::Medium,
            busy: false,
            disabled: false,
            label: None,
            style: StyleRefinement::default(),
        }
    }

    /// Its words, in place of Merge (or Merge when checks pass).
    pub fn words(mut self, words: impl Into<SharedString>) -> MergeButton {
        self.words = Some(words.into());
        self
    }

    pub fn on_merge(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> MergeButton {
        self.on_merge = Some(Rc::new(on));
        self
    }

    /// Given only where the host explicitly allows this viewer to bypass its queue.
    pub fn on_bypass_queue(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> MergeButton {
        self.on_bypass_queue = Some(Rc::new(on));
        self
    }

    pub fn queued(mut self, queued: bool) -> MergeButton {
        self.queued = queued;
        self
    }

    /// Where the merge stands once pressed, in the button's place at once: Merging from the press, then In the queue
    /// or Merged as the host says. While it stands anywhere, nothing merges it again; in the queue, the queue can
    /// still be bypassed.
    pub fn standing(mut self, standing: Option<MergeStanding>) -> MergeButton {
        self.standing = standing;
        self
    }

    /// A board card's strip, with the same menu and keys.
    pub fn strip(mut self, strip: bool) -> MergeButton {
        self.strip = strip;
        self
    }

    /// Its checks still run: it reads Merge when checks pass, and pressed, Althar merges it once they pass.
    pub fn when_green(mut self, when_green: bool) -> MergeButton {
        self.when_green = when_green;
        self
    }

    /// Takes a merge that waits for its checks, or its queue, out again: Don't merge beside where it stands.
    pub fn on_leave(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> MergeButton {
        self.on_leave = Some(Rc::new(on));
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> MergeButton {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> MergeButton {
        self.size = size;
        self
    }

    pub fn busy(mut self, busy: bool) -> MergeButton {
        self.busy = busy;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> MergeButton {
        self.disabled = disabled;
        self
    }

    /// `aria-label`: its name, in place of its words.
    pub fn label(mut self, label: impl Into<SharedString>) -> MergeButton {
        self.label = Some(label.into());
        self
    }
}

impl Styled for MergeButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What a merge button keeps: how wide Merge was as it was pressed here, and when, so the press is answered once,
/// here; and when that answer began.
#[derive(Default)]
struct Kept {
    pressed: Option<(Pixels, Instant)>,
    answered: Option<Instant>,
}

/// Where Merge was last drawn, for the width the pressed answer keeps.
type Seen = Rc<Cell<Option<Bounds<Pixels>>>>;

impl RenderOnce for MergeButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let words = &althar_words::words().kit.primitives.merge_button;
        let id = self.id.clone();
        let small = self.size == ButtonSize::Small;
        let children: SharedString = self.words.clone().unwrap_or_else(|| {
            match self.when_green {
                true => words.when_green,
                false => words.merge,
            }
            .into()
        });
        let kept = window.use_keyed_state((id.clone(), "merge"), cx, |_, _| Kept::default());
        let seen: Seen = window
            .use_keyed_state((id.clone(), "seen"), cx, |_, _| Rc::new(Cell::new(None)))
            .read(cx)
            .clone();
        // Each press noted, so a card that moves as it is pressed answers it where it goes (MergeFeel).
        let press = {
            let (kept, seen) = (kept.clone(), seen.clone());
            move |whole: bool, then: Option<Then>| -> Then {
                let (kept, seen) = (kept.clone(), seen.clone());
                Rc::new(move |window: &mut Window, cx: &mut App| {
                    let at = motion::now(cx);
                    note_press(at);
                    let width = match whole {
                        true => seen
                            .get()
                            // In whole pixels, as the web's `offsetWidth` is.
                            .map(|bounds| bounds.size.width.round())
                            .unwrap_or_default(),
                        false => Pixels::ZERO,
                    };
                    kept.update(cx, |kept, _| {
                        kept.pressed = Some((width, at));
                        kept.answered = None;
                    });
                    if let Some(then) = &then {
                        then(window, cx);
                    }
                })
            }
        };
        let menu = MenuOf {
            id: id.clone(),
            bypass: self
                .on_bypass_queue
                .clone()
                .map(|bypass| press(false, Some(bypass))),
            waits: self.busy || self.disabled,
        };

        // Pressed: Merge, still where it was and as wide, gives, a ring spreads from it, and a check draws in;
        // Merging, to whoever reads.
        if self.standing == Some(MergeStanding::Merging) && !self.strip {
            let now = motion::now(cx);
            let (width, answered) = kept.update(cx, |kept, _| {
                if kept.answered.is_none()
                    && let Some((_, at)) = kept.pressed
                    && now.saturating_duration_since(at) < ANSWERS_WITHIN
                {
                    kept.answered = Some(now);
                }
                (kept.pressed.map(|(width, _)| width), kept.answered)
            });
            return Answer {
                id,
                words: children,
                said: words.merging.into(),
                on_signal: self.variant == ButtonVariant::Signal,
                small,
                width,
                since: answered.map(|at| now.saturating_duration_since(at)),
                style: self.style,
            }
            .into_any_element();
        }

        let leave = match (&self.on_leave, self.standing) {
            (Some(on_leave), Some(MergeStanding::Waiting | MergeStanding::Queued)) => {
                let on_leave = on_leave.clone();
                Some(
                    Button::new((id.clone(), "leave"), words.leave)
                        .size(self.size)
                        .variant(ButtonVariant::Default)
                        .disabled(self.disabled)
                        .on_click(move |_, window, cx| on_leave(window, cx)),
                )
            }
            _ => None,
        };

        if let (Some(standing), false) = (self.standing, self.strip) {
            let bypass = standing == MergeStanding::Queued && self.on_bypass_queue.is_some();
            let said = Said {
                id: (id.clone(), "said").into(),
                standing,
                small,
                // Where it stands beside its menu, the pair takes the consumer's style, and it is as wide as its words.
                style: match bypass {
                    true => StyleRefinement::default().flex_grow(0.),
                    false => self.style.clone(),
                },
            };
            return match (bypass, leave) {
                (false, None) => said.into_any_element(),
                // Waiting for its checks: as wide as Merge was, where it stands across it and Don't merge, smaller,
                // at its end.
                (false, Some(leave)) => el(&STYLES, "waits")
                    .tag("span")
                    .element(said.grows())
                    .element(leave)
                    .into_any_element(),
                (true, leave) => leave
                    .into_iter()
                    .fold(el(&STYLES, "pair").tag("span"), El::element)
                    .refine(&self.style)
                    .element(said)
                    .element(
                        menu.around(
                            Button::new((id.clone(), "options"), words.options)
                                .size(self.size)
                                .variant(ButtonVariant::Quiet)
                                .aria_label(words.more)
                                .trailing_icon(IconName::ChevronD)
                                .disabled(self.disabled),
                        ),
                    )
                    .into_any_element(),
            };
        }
        if let (Some(standing), true) = (self.standing, self.strip) {
            let doing = match standing {
                MergeStanding::Merging => words.merging,
                MergeStanding::Queued => words.queued,
                _ => words.merged,
            };
            return NextStep::new(id, children)
                .busy(true)
                .doing(doing)
                .on_press(|_, _| {})
                .into_any_element();
        }
        if self.queued {
            return match self.on_bypass_queue {
                None => div().into_any_element(),
                Some(_) => {
                    let mut options = Button::new((id.clone(), "options"), words.options)
                        .size(self.size)
                        .variant(ButtonVariant::Quiet)
                        .aria_label(words.more)
                        .trailing_icon(IconName::ChevronD)
                        .busy(self.busy)
                        .disabled(self.disabled);
                    options.style().refine(&self.style);
                    menu.around(options)
                }
            };
        }
        let Some(on_merge) = self.on_merge.clone() else {
            return div().into_any_element();
        };
        if self.strip {
            let merge = press(false, Some(on_merge));
            let mut step = NextStep::new(id, children)
                .signal(self.variant == ButtonVariant::Signal)
                .busy(self.busy)
                .disabled(self.disabled)
                .on_press(move |window, cx| merge(window, cx));
            if let Some(label) = self.label {
                step = step.label(label);
            }
            if self.on_bypass_queue.is_some() {
                step = step.menu(words.more, move |chevron| menu.around(chevron));
            }
            return step.into_any_element();
        }
        let merge = press(true, Some(on_merge));
        let stands = placed(&id);
        let measured = |part: AnyElement| -> AnyElement {
            let seen = seen.clone();
            // The button stands where the web's does: where its parent is a column, it stretches across it, and a
            // consumer's `> *` reaches it through this box (`.actions > * { flex: 1 1 0 }`).
            El::new()
                .style("position", "relative")
                .style("display", "flex")
                .style("flex-direction", "column")
                .style("max-width", "100%")
                .element(part)
                .element(
                    canvas(move |bounds, _, _| seen.set(Some(bounds)), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .element(stands)
                .into_any_element()
        };
        match self.on_bypass_queue {
            None => {
                let mut button = Button::new(id, children)
                    .variant(self.variant)
                    .size(self.size)
                    .busy(self.busy)
                    .disabled(self.disabled)
                    .on_click(move |_, window, cx| merge(window, cx));
                if let Some(label) = self.label {
                    button = button.aria_label(label);
                }
                button.style().refine(&self.style);
                // A button's words stay in its middle however wide it is stretched.
                button
                    .style()
                    .justify_content
                    .get_or_insert(gpui_kit::JustifyContent::Center);
                measured(button.into_any_element())
            }
            Some(_) => {
                let mut split = SplitButton::new(id, children, words.more)
                    .variant(self.variant)
                    .size(self.size)
                    .busy(self.busy)
                    .disabled(self.disabled)
                    .on_click(move |_, window, cx| merge(window, cx))
                    .menu(move |chevron| menu.around(chevron));
                split.style().refine(&self.style);
                measured(split.into_any_element())
            }
        }
    }
}

/// The menu of other ways to merge, round what opens it.
struct MenuOf {
    id: ElementId,
    /// Merging without the queue, where the host allows it.
    bypass: Option<Then>,
    /// While the merge works or can't, its alternative waits too.
    waits: bool,
}

impl MenuOf {
    fn around(self, trigger: impl Presses) -> AnyElement {
        let words = &althar_words::words().kit.primitives.merge_button;
        let bypass = self.bypass;
        Menu::new((self.id, "menu"), trigger, words.more)
            .align(Align::End)
            .width(280.)
            .child(
                MenuItem::new(words.without_queue)
                    .description(words.bypass_note)
                    .disabled(self.waits)
                    .on_select(move |_, window, cx| {
                        if let Some(bypass) = &bypass {
                            bypass(window, cx);
                        }
                    }),
            )
            .into_any_element()
    }
}

/// Where a pressed merge stands, in the button's place and of its size: words, not a control.
#[derive(IntoElement)]
struct Said {
    id: ElementId,
    standing: MergeStanding,
    small: bool,
    style: StyleRefinement,
}

impl Said {
    /// `.waits > .standing`: across the room, its words in the middle.
    fn grows(mut self) -> Said {
        self.style.flex_grow = Some(1.);
        self.style.flex_shrink = Some(1.);
        self.style.justify_content = Some(gpui_kit::JustifyContent::Center);
        self
    }
}

impl RenderOnce for Said {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let words = &althar_words::words().kit.primitives.merge_button;
        let merged = self.standing == MergeStanding::Merged;
        // `animation: arrive var(--fast) var(--ease-out)`: from 0.96 and 0.6, once, as it comes.
        let came = *window
            .use_keyed_state((self.id.clone(), "came"), cx, |_, cx| motion::now(cx))
            .read(cx);
        let progress = match cx.reduce_motion() {
            true => 1.,
            false => {
                let elapsed = motion::now(cx).saturating_duration_since(came);
                let progress = tokens::EASE_OUT
                    .sample((elapsed.as_secs_f32() / tokens::FAST.as_secs_f32()).min(1.));
                if progress < 1. {
                    window.request_animation_frame();
                }
                progress
            }
        };
        let said = div()
            .id(self.id)
            .role(Role::Status)
            .flex()
            .items_center()
            .gap(px(if self.small { 6. } else { 7. }))
            .h(px(if self.small { 26. } else { 30. }))
            .px(px(if self.small { 9. } else { 12. }))
            .rounded(px(if self.small { 6. } else { 7. }))
            .text_size(px(if self.small { 12. } else { 12.5 }))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .max_w_full()
            .map(|said| match merged {
                true => said
                    .text_color(colour(theme.ok_ink))
                    .bg(wash(colour(theme.ok), 0.12)),
                false => said
                    .text_color(colour(theme.t_1))
                    .bg(colour(theme.live_dim)),
            })
            .map(|said| match merged {
                true => said.child(Icon::new(IconName::Check).size(11.)),
                false => said.child(
                    div()
                        .flex_none()
                        .size(px(6.))
                        .rounded_full()
                        .bg(colour(theme.live)),
                ),
            })
            .child(div().child(match self.standing {
                MergeStanding::Queued => words.queued,
                MergeStanding::Waiting => words.waiting,
                _ => words.merged,
            }));
        // What the consumer sets lands on the box that moves; the status grows to it.
        // Its words where the room it takes has them (`justify-content`).
        let centred = self.style.justify_content;
        let mut room = div().flex().flex_grow(1.).max_w_full();
        room.style().refine(&self.style);
        moved(
            room.child(
                said.flex_grow(1.)
                    .when_some(centred, |mut said, centred| {
                        said.style().justify_content = Some(centred);
                        said
                    })
                    .aria(polite())
                    .observe(),
            ),
            Transform {
                scale: 0.96 + 0.04 * progress,
                opacity: 0.6 + 0.4 * progress,
                ..Transform::NONE
            },
        )
    }
}

/// Merge pressed: still where it was and as wide, in its own colour, with a check where its words were. It gives, a
/// ring spreads from it and the check draws in, as the press is answered (feel.ts's `answerPress`).
#[derive(IntoElement)]
struct Answer {
    id: ElementId,
    words: SharedString,
    said: SharedString,
    on_signal: bool,
    small: bool,
    /// How wide Merge was as it was pressed here.
    width: Option<Pixels>,
    /// How long ago the press was answered; `None` where it was pressed elsewhere, or long ago.
    since: Option<Duration>,
    style: StyleRefinement,
}

/// The check's strokes, in its 24-unit box: `M5 13L9 17L19 7`.
const CHECK: [(f32, f32); 3] = [(5., 13.), (9., 17.), (19., 7.)];

impl RenderOnce for Answer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let reduce = cx.reduce_motion();
        let ink = colour(match self.on_signal {
            true => theme.on_signal,
            false => theme.t_1,
        });
        // A press let go: back from under the pointer, a hair past where it was, still. A ring the size of what it
        // rings spreads 9px past it, fading; the check draws in.
        let give = spring_easing(0.26, 0.42, 32);
        let spread = Duration::from_millis(520);
        let (draw_delay, draw) = (Duration::from_millis(40), Duration::from_millis(240));
        let (scale, ring_grow, ring_opacity, drawn) = match self.since {
            None => (1., 0., 0., 1.),
            Some(since) => {
                let running = since < give.duration.max(spread).max(draw_delay + draw);
                if running {
                    window.request_animation_frame();
                }
                let drawn_at =
                    (since.saturating_sub(draw_delay).as_secs_f32() / draw.as_secs_f32()).min(1.);
                match reduce {
                    // With less motion, the check fades in and nothing else moves.
                    true => (1., 0., 0., -drawn_at),
                    false => {
                        let given = give
                            .sample((since.as_secs_f32() / give.duration.as_secs_f32()).min(1.));
                        let spread_at = tokens::EASE_OUT
                            .sample((since.as_secs_f32() / spread.as_secs_f32()).min(1.));
                        (
                            motion::mix(GIVES, 1., given),
                            spread_at,
                            match since < spread {
                                true => 0.85 * (1. - spread_at),
                                false => 0.,
                            },
                            tokens::EASE_OUT.sample(drawn_at),
                        )
                    }
                }
            }
        };
        let radius = if self.small { 6. } else { 7. };
        let ring_radius = if self.small { 15. } else { 16. };
        let signal = colour(theme.signal);
        let stands = placed(&self.id);
        let pressed = div()
            .id(self.id)
            .role(Role::Status)
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .h(px(if self.small { 26. } else { 30. }))
            .px(px(if self.small { 9. } else { 12. }))
            .rounded(px(radius))
            .text_size(px(if self.small { 12. } else { 12.5 }))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .max_w_full()
            .text_color(ink)
            .when_some(
                self.width.filter(|width| *width > Pixels::ZERO),
                |pressed, width| pressed.min_w(width),
            )
            .map(|pressed| match self.on_signal {
                true => pressed.bg(colour(theme.signal_fill)),
                false => {
                    let mut lifted = vec![edge(1., colour(theme.line_2))];
                    lifted.extend(shadows(theme.lift));
                    pressed.bg(colour(theme.paper)).shadow(lifted)
                }
            })
            // Its words, out of sight and not read, keep its width where it wasn't pressed here.
            .child({
                let mut room = div().child(self.words);
                room.style().visibility = Some(Visibility::Hidden);
                Unsaid::new(room)
            })
            // `grid-area: 1 / 1; place-items: center`: the check over where its words were.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_grow(1.)
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                // A share above 0 drawn in; below it, the whole check faded in that far.
                                let (share, fade) = match drawn < 0. {
                                    true => (1., -drawn),
                                    false => (drawn, 1.),
                                };
                                paint_check(bounds, share, ink.opacity(fade), window);
                            },
                        )
                        .flex_none()
                        .size(px(15.)),
                    ),
            )
            .child(VisuallyHidden::new(self.said))
            .child(stands)
            .when(ring_opacity > 0., |pressed| {
                let out = px(-9. * ring_grow);
                pressed.child(
                    div()
                        .absolute()
                        .top(out)
                        .left(out)
                        .right(out)
                        .bottom(out)
                        .rounded(px(radius + (ring_radius - radius) * ring_grow))
                        .border(px(1.5))
                        .border_color(signal)
                        .opacity(ring_opacity)
                        .part("ring"),
                )
            });
        let mut room = div().flex().flex_grow(1.).max_w_full();
        room.style().refine(&self.style);
        // As the web names it, where it is gone by the end: by its class.
        observe::say(observe::Said {
            part: Some("pressed"),
            ..observe::Said::default()
        });
        moved(
            room.child(pressed.flex_grow(1.).aria(polite()).observe()),
            Transform {
                scale,
                ..Transform::NONE
            },
        )
    }
}

/// The check, `share` of its length drawn from its start, in a 15px box of 24 units: a 2.2-unit stroke, its ends and
/// its corner round.
pub(super) fn paint_check(
    bounds: Bounds<Pixels>,
    share: f32,
    ink: gpui_kit::Hsla,
    window: &mut Window,
) {
    let unit = f32::from(bounds.size.width) / 24.;
    let at = |(x, y): (f32, f32)| -> Point<Pixels> {
        point(
            bounds.origin.x + px(x * unit),
            bounds.origin.y + px(y * unit),
        )
    };
    let half = 1.1 * unit;
    let lengths: Vec<f32> = CHECK
        .windows(2)
        .map(|pair| ((pair[1].0 - pair[0].0).powi(2) + (pair[1].1 - pair[0].1).powi(2)).sqrt())
        .collect();
    let mut left = share.clamp(0., 1.) * lengths.iter().sum::<f32>();
    if left <= 0. {
        return;
    }
    ring::fill(&ring::disc(at(CHECK[0]), half), ink, window);
    for (pair, length) in CHECK.windows(2).zip(lengths) {
        let part = left.min(length);
        let (from, to) = (pair[0], pair[1]);
        let end = (
            from.0 + (to.0 - from.0) * part / length,
            from.1 + (to.1 - from.1) * part / length,
        );
        let (dx, dy) = ((to.0 - from.0) / length, (to.1 - from.1) / length);
        let (nx, ny) = (-dy * 1.1, dx * 1.1);
        ring::fill(
            &[
                at((from.0 + nx, from.1 + ny)),
                at((end.0 + nx, end.1 + ny)),
                at((end.0 - nx, end.1 - ny)),
                at((from.0 - nx, from.1 - ny)),
            ],
            ink,
            window,
        );
        ring::fill(&ring::disc(at(end), half), ink, window);
        left -= part;
        if left <= 0. {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{ANSWERS_WITHIN, note_press, take_press};

    #[test]
    fn a_press_is_answered_once_and_forgotten_after_a_moment() {
        let start = Instant::now();
        note_press(start);
        assert!(take_press(start + Duration::from_millis(200)));
        assert!(
            !take_press(start + Duration::from_millis(300)),
            "once for a press"
        );
        note_press(start);
        assert!(
            !take_press(start + ANSWERS_WITHIN + Duration::from_millis(1)),
            "nothing answered it in time"
        );
    }
}

#[cfg(all(test, feature = "test-support"))]
mod plays {
    use gpui_kit::{IntoElement, VisualTestContext, accesskit};

    use super::{MergeButton, MergeStanding};
    use crate::{
        observe::Node,
        primitives::{
            NextSteps,
            harness::{Count, app, click, nodes, open},
        },
    };
    use gpui_kit::ParentElement as _;

    fn find(role: accesskit::Role, name: &str, cx: &mut VisualTestContext) -> Option<Node> {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label().unwrap_or_default() == name)
    }

    fn any(role: accesskit::Role, cx: &mut VisualTestContext) -> bool {
        nodes(cx).iter().any(|node| node.node.role() == role)
    }

    /// `keeps the normal merge primary`: Merge merges; the other way is a menu away, named, and the card under a strip
    /// hears neither.
    #[test]
    fn the_normal_merge_stays_primary() {
        for strip in [false, true] {
            let (normal, bypass, card) = (Count::default(), Count::default(), Count::default());
            let mut app = app();
            let (n, b, c) = (normal.clone(), bypass.clone(), card.clone());
            let cx = open(&mut app, move |_, _| {
                use gpui_kit::{
                    InteractiveElement as _, StatefulInteractiveElement as _, Styled as _,
                };
                let (n, b, c) = (n.clone(), b.clone(), c.clone());
                gpui_kit::div()
                    .id("card")
                    .w(gpui_kit::px(300.))
                    .on_click(move |_, _, _| c.bump())
                    .child(
                        NextSteps::new().child(
                            MergeButton::new("merge")
                                .words("Accept and merge")
                                .strip(strip)
                                .on_merge(move |_, _| n.bump())
                                .on_bypass_queue(move |_, _| b.bump()),
                        ),
                    )
                    .into_any_element()
            });
            let merge = find(accesskit::Role::Button, "Accept and merge", cx).expect("Merge");
            click(merge.bounds.center(), cx);
            assert_eq!((normal.get(), bypass.get()), (1, 0), "strip {strip}");
            assert!(!strip || card.get() == 0, "merge's press reached the card");
            let more =
                find(accesskit::Role::Button, "Other ways to merge", cx).expect("the other ways");
            click(more.bounds.center(), cx);
            assert_eq!(normal.get(), 1);
            assert!(
                !strip || card.get() == 0,
                "the chevron's press reached the card"
            );
            let item = find(accesskit::Role::MenuItem, "Merge without queue", cx)
                .expect("the menu's item");
            click(item.bounds.center(), cx);
            assert_eq!(bypass.get(), 1, "strip {strip}");
            // A step's press is its own: the card it sits on doesn't open.
            if strip {
                assert_eq!(card.get(), 0);
            }
        }
    }

    /// `offers a normal button without an authorized bypass callback`.
    #[test]
    fn without_leave_to_bypass_it_is_one_button() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            MergeButton::new("merge")
                .words("Merge")
                .on_merge(|_, _| {})
                .into_any_element()
        });
        assert!(
            find(accesskit::Role::Button, "Merge", cx)
                .is_some_and(|merge| !merge.node.is_disabled())
        );
        assert!(find(accesskit::Role::Button, "Other ways to merge", cx).is_none());
    }

    /// `prevents duplicate actions when pending or disabled`.
    #[test]
    fn pending_or_disabled_nothing_merges_twice() {
        for (busy, strip) in [(true, true), (true, false), (false, true), (false, false)] {
            let (normal, bypass) = (Count::default(), Count::default());
            let mut app = app();
            let (n, b) = (normal.clone(), bypass.clone());
            let cx = open(&mut app, move |_, _| {
                let (n, b) = (n.clone(), b.clone());
                NextSteps::new()
                    .child(
                        MergeButton::new("merge")
                            .words("Merging")
                            .busy(busy)
                            .disabled(!busy)
                            .strip(strip)
                            .on_merge(move |_, _| n.bump())
                            .on_bypass_queue(move |_, _| b.bump()),
                    )
                    .into_any_element()
            });
            let merge = find(accesskit::Role::Button, "Merging", cx).expect("Merge");
            click(merge.bounds.center(), cx);
            assert!(
                find(accesskit::Role::Button, "Other ways to merge", cx)
                    .is_some_and(|more| more.node.is_disabled()),
                "busy {busy}, strip {strip}"
            );
            assert_eq!(
                (normal.get(), bypass.get()),
                (0, 0),
                "busy {busy}, strip {strip}"
            );
        }
    }

    /// `lets an authorized person merge a queued PR directly without offering to queue it again`.
    #[test]
    fn queued_it_offers_only_the_bypass() {
        let (normal, bypass) = (Count::default(), Count::default());
        let mut app = app();
        let (n, b) = (normal.clone(), bypass.clone());
        let cx = open(&mut app, move |_, _| {
            let (n, b) = (n.clone(), b.clone());
            MergeButton::new("merge")
                .words("Merge")
                .queued(true)
                .on_merge(move |_, _| n.bump())
                .on_bypass_queue(move |_, _| b.bump())
                .into_any_element()
        });
        assert!(find(accesskit::Role::Button, "Merge", cx).is_none());
        click(
            find(accesskit::Role::Button, "Other ways to merge", cx)
                .expect("the other ways")
                .bounds
                .center(),
            cx,
        );
        click(
            find(accesskit::Role::MenuItem, "Merge without queue", cx)
                .expect("the item")
                .bounds
                .center(),
            cx,
        );
        assert_eq!((normal.get(), bypass.get()), (0, 1));
    }

    /// `has no action for a queued PR without bypass permission, or a settled PR`.
    #[test]
    fn queued_without_leave_or_settled_it_offers_nothing() {
        let mut queued = app();
        let cx = open(&mut queued, |_, _| {
            MergeButton::new("merge")
                .words("Merge")
                .queued(true)
                .on_merge(|_, _| {})
                .into_any_element()
        });
        assert!(!any(accesskit::Role::Button, cx));
        let mut settled = app();
        let cx = open(&mut settled, |_, _| {
            MergeButton::new("merge").into_any_element()
        });
        assert!(!any(accesskit::Role::Button, cx));
    }

    /// Merging, what it said before keeps its width and isn't read.
    #[test]
    fn merging_reads_that_alone() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            MergeButton::new("merge")
                .words("Accept it")
                .standing(Some(MergeStanding::Merging))
                .into_any_element()
        });
        let tree = cx.update(|window, cx| window.read_accessibility_tree(cx));
        let read: Vec<String> = (tree.expect("the tree").nodes.iter())
            .filter_map(|(_, node)| node.value().map(str::to_owned))
            .collect();
        let merging = althar_words::words().kit.primitives.merge_button.merging;
        assert!(read.iter().any(|words| words == merging), "{read:?}");
        assert!(!read.iter().any(|words| words == "Accept it"), "{read:?}");
    }

    /// `shows where it stands in its place, with nothing to press again`; in the queue, bypassing it is still a menu
    /// away.
    #[test]
    fn where_it_stands_is_in_its_place() {
        for standing in [
            MergeStanding::Merging,
            MergeStanding::Queued,
            MergeStanding::Merged,
        ] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                MergeButton::new("merge")
                    .words("Merge")
                    .standing(Some(standing))
                    .on_merge(|_, _| {})
                    .into_any_element()
            });
            assert!(any(accesskit::Role::Status, cx), "{standing:?}");
            // Read out politely as it changes, as Chromium reads `role="status"`.
            assert!(
                nodes(cx)
                    .iter()
                    .any(|node| node.node.role() == accesskit::Role::Status
                        && node.node.live() == Some(accesskit::Live::Polite)),
                "{standing:?}"
            );
            assert!(
                find(accesskit::Role::Button, "Merge", cx).is_none(),
                "{standing:?}"
            );
        }
        let bypass = Count::default();
        let mut app = app();
        let b = bypass.clone();
        let cx = open(&mut app, move |_, _| {
            let b = b.clone();
            MergeButton::new("merge")
                .standing(Some(MergeStanding::Queued))
                .on_merge(|_, _| {})
                .on_bypass_queue(move |_, _| b.bump())
                .into_any_element()
        });
        assert!(any(accesskit::Role::Status, cx));
        click(
            find(accesskit::Role::Button, "Other ways to merge", cx)
                .expect("the other ways")
                .bounds
                .center(),
            cx,
        );
        click(
            find(accesskit::Role::MenuItem, "Merge without queue", cx)
                .expect("the item")
                .bounds
                .center(),
            cx,
        );
        assert_eq!(bypass.get(), 1);
    }
}

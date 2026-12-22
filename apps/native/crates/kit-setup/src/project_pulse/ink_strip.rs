//! `setup/ProjectPulse/InkStrip`: a project's inks as a strip that turns under a notch, the chosen one always in it: a
//! press on a dot or a step turns the strip the shorter way to it, and Surprise me rolls it the long way, a whole turn
//! and more, slowing as it lands on an ink the project didn't have. The strip is the wheel four times over, so there
//! are inks either side of every one and room for a roll; once still, it steps back into the second wheel unseen. Only
//! the second wheel's dots are the radio group (one stop in the tab order, arrows move and choose); the others are for
//! the pointer alone. With motion reduced nothing turns: a roll picks at once.
//!
//! The web hears the strip's end from its `transitionend`; here a timer of the same length says it, and the strip
//! settles then. The window's ends fade out (`mask-image`, which the engine doesn't draw) under two gradients of the
//! card's own paper laid over them, which hide what the mask would.

use std::{rc::Rc, time::Duration};

use althar_kit::{
    ActiveTheme,
    control::focus_handle,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{IconName, ProjectInk},
    primitives::{
        Button, ButtonSize, ButtonVariant, IconButton, IconButtonSize, OpenWith, Pressable, Tipped,
        Tooltip, ink_name,
        roving::{Orientation, Roving},
    },
    slot::Slotted,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Entity, InteractiveElement as _, IntoElement,
    KeyUpEvent, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, accesskit, div, linear_color_stop, linear_gradient, prelude::FluentBuilder as _,
    relative,
};

use super::pulse::INK_WHEEL;

static STYLES: Module = Module::new("setup/ProjectPulse/InkStrip.module.css");

/// How far apart the dots are, in pixels.
const STEP: f32 = 36.;
const ROUND: usize = INK_WHEEL.len();
/// The wheel four times over: inks either side of every one, and room for a roll's whole turn and more.
const COPIES: usize = 4;
/// A roll's length, as the strip's CSS has it, and a little over: where its end isn't heard, it lands by then.
const ROLL_LATE: Duration = Duration::from_millis(1400 + 250);
/// A turn's, `--move`, and a little over.
const TURN_LATE: Duration = Duration::from_millis(406 + 60);

type Pick = Rc<dyn Fn(ProjectInk, &mut Window, &mut App)>;
type Point = Rc<dyn Fn(Option<ProjectInk>, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Make = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;
type Roll = Rc<dyn Fn(ProjectInk, &mut Window, &mut App)>;

/// The copy of ink `at` nearest the strip's place: where a turn the shorter way goes.
fn nearest(at: usize, place: usize) -> usize {
    let mut best = at;
    for copy in 1..COPIES {
        let one = at + copy * ROUND;
        if one.abs_diff(place) < best.abs_diff(place) {
            best = one;
        }
    }
    best
}

/// How far a roll to the ink at `to` goes from `place`: two wheels and the ink, or three where that is too short.
fn ahead_of(to: usize, place: usize) -> usize {
    let two = to + 2 * ROUND;
    let far = if two as f32 - place as f32 >= ROUND as f32 * 0.75 {
        two
    } else {
        to + 3 * ROUND
    };
    far.min(COPIES * ROUND - 1)
}

/// Where the strip stands, by dots from its start, as it follows the ink chosen, and rolls.
struct Strip {
    place: usize,
    was: usize,
    snap: bool,
    /// A roll's landing, until it lands.
    land: Option<Then>,
    rolling: bool,
    /// How many rolls have landed: the notch ticks at each, two names so the next one plays again.
    landed: u32,
    /// Which turn's timer may still settle it.
    turn: u64,
}

/// Settles the strip once still: a roll lands, and the strip steps back into the second wheel, or turns on where
/// another ink was chosen meanwhile.
fn settle(strip: &Entity<Strip>, turn: u64, window: &mut Window, cx: &mut App) {
    if strip.read(cx).turn != turn {
        return;
    }
    let land = strip.update(cx, |strip, _| {
        strip.rolling = false;
        let land = strip.land.take();
        if land.is_some() {
            strip.landed += 1;
        }
        land
    });
    if let Some(land) = land {
        land(window, cx);
    }
    let (at, place) = {
        let strip = strip.read(cx);
        (strip.was, strip.place)
    };
    if place % ROUND != at {
        strip.update(cx, |strip, _| strip.place = nearest(at, place));
        later(strip, TURN_LATE, window, cx);
    } else if !(ROUND..2 * ROUND).contains(&place) {
        strip.update(cx, |strip, _| {
            strip.snap = true;
            strip.place = at + ROUND;
        });
        let unsnap = strip.clone();
        window.on_next_frame(move |window, cx| {
            unsnap.update(cx, |strip, _| strip.snap = false);
            window.refresh();
        });
    }
    window.refresh();
}

/// Asks the strip to settle after `after`, unless another turn has come by then.
fn later(strip: &Entity<Strip>, after: Duration, window: &mut Window, cx: &mut App) {
    let turn = strip.update(cx, |strip, _| {
        strip.turn += 1;
        strip.turn
    });
    let strip = strip.clone();
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(after).await;
            cx.update(|window, cx| settle(&strip, turn, window, cx))
                .ok();
        })
        .detach();
}

/// A random ink other than `not`: the clock's nanoseconds say which, as nothing here needs better.
fn another(not: ProjectInk) -> ProjectInk {
    let others: Vec<ProjectInk> = INK_WHEEL.into_iter().filter(|one| *one != not).collect();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos() as usize);
    others[nanos % others.len()]
}

/// What a dot is made from once the tooltip round it has said what it needs to.
#[derive(IntoElement)]
struct Made(Make);

impl RenderOnce for Made {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(window, cx)
    }
}

/// A dot of the strip: its own element, or the tooltip round a radio.
#[allow(clippy::large_enum_variant)]
enum Dot {
    Plain(El),
    Radio(Tooltip),
}

/// A project's inks as a strip that turns under a notch.
#[derive(IntoElement)]
pub struct InkStrip {
    id: ElementId,
    value: ProjectInk,
    taken: Vec<(ProjectInk, SharedString)>,
    on_pick: Pick,
    on_point: Option<Point>,
    on_roll: Option<Roll>,
    on_land: Option<Then>,
}

impl InkStrip {
    pub fn new(
        id: impl Into<ElementId>,
        value: ProjectInk,
        on_pick: impl Fn(ProjectInk, &mut Window, &mut App) + 'static,
    ) -> InkStrip {
        InkStrip {
            id: id.into(),
            value,
            taken: Vec::new(),
            on_pick: Rc::new(on_pick),
            on_point: None,
            on_roll: None,
            on_land: None,
        }
    }

    /// Which other project has each ink, by its name.
    pub fn taken(mut self, taken: Vec<(ProjectInk, SharedString)>) -> InkStrip {
        self.taken = taken;
        self
    }

    /// An ink pointed at, or none.
    pub fn on_point(
        mut self,
        on: impl Fn(Option<ProjectInk>, &mut Window, &mut App) + 'static,
    ) -> InkStrip {
        self.on_point = Some(Rc::new(on));
        self
    }

    /// A roll starts, from the ink it had.
    pub fn on_roll(mut self, on: impl Fn(ProjectInk, &mut Window, &mut App) + 'static) -> InkStrip {
        self.on_roll = Some(Rc::new(on));
        self
    }

    /// The roll lands.
    pub fn on_land(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> InkStrip {
        self.on_land = Some(Rc::new(on));
        self
    }
}

fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

impl RenderOnce for InkStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let said = &words().kit.setup.project_pulse;
        let id = self.id.clone();
        let theme = cx.theme().tokens;
        let at = INK_WHEEL
            .iter()
            .position(|one| *one == self.value)
            .unwrap_or(0);
        let reduced = cx.reduce_motion();
        let strip = window.use_keyed_state((id.clone(), "strip"), cx, |_, _| Strip {
            place: at + ROUND,
            was: at,
            snap: false,
            land: None,
            rolling: false,
            landed: 0,
            turn: 0,
        });
        // A new ink chosen turns the strip to it, unless a roll is under way, which lands where it lands first.
        if strip.read(cx).was != at {
            let rolling = strip.read(cx).rolling;
            strip.update(cx, |strip, _| {
                strip.was = at;
                if !rolling {
                    strip.place = if reduced {
                        at + ROUND
                    } else {
                        nearest(at, strip.place)
                    };
                }
            });
            if !rolling && !reduced {
                later(&strip, TURN_LATE, window, cx);
            }
        }
        let (place, snap, rolling, landed) = {
            let strip = strip.read(cx);
            (strip.place, strip.snap, strip.rolling, strip.landed)
        };

        let on_pick = self.on_pick.clone();
        let step = |by: isize| -> Then {
            let pick = on_pick.clone();
            let value = self.value;
            Rc::new(move |window, cx| {
                let to = (at as isize + by).rem_euclid(ROUND as isize) as usize;
                pick(INK_WHEEL.get(to).copied().unwrap_or(value), window, cx);
            })
        };
        let roll = {
            let (strip, pick, on_roll, value) = (
                strip.clone(),
                on_pick.clone(),
                self.on_roll.clone(),
                self.value,
            );
            let on_land = self.on_land.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                if strip.read(cx).rolling {
                    return;
                }
                let to = another(value);
                // Kept at once; only the strip and the stage wait for it to land.
                if !cx.reduce_motion() {
                    if let Some(on_roll) = &on_roll {
                        on_roll(value, window, cx);
                    }
                    let index = INK_WHEEL.iter().position(|one| *one == to).unwrap_or(0);
                    let on_land = on_land.clone();
                    strip.update(cx, |strip, _| {
                        strip.rolling = true;
                        strip.place = ahead_of(index, strip.place);
                        strip.land = Some(Rc::new(move |window, cx| {
                            if let Some(on_land) = &on_land {
                                on_land(window, cx);
                            }
                        }));
                    });
                    later(&strip, ROLL_LATE, window, cx);
                }
                pick(to, window, cx);
                window.refresh();
            }
        };

        let labels: Vec<SharedString> = INK_WHEEL
            .iter()
            .map(|ink| {
                match self.taken.iter().find(|(taken, _)| taken == ink) {
                    Some((_, whose)) => words()
                        .kit
                        .primitives
                        .ink_swatches
                        .whose(ink_name(*ink), whose),
                    None => ink_name(*ink).to_owned(),
                }
                .into()
            })
            .collect();
        let focuses: Vec<_> = INK_WHEEL
            .iter()
            .map(|ink| focus_handle(&sub(&id, format!("dot-{}", ink.as_str())), window, cx))
            .collect();
        let choose = {
            let (pick, value) = (on_pick.clone(), self.value);
            Rc::new(move |index: usize, window: &mut Window, cx: &mut App| {
                let ink = INK_WHEEL[index];
                if ink != value {
                    pick(ink, window, cx);
                }
            })
        };
        let group = Roving {
            focuses: focuses.clone(),
            enabled: (0..ROUND).collect(),
            choose,
            orientation: Orientation::Horizontal,
        };

        let mut dots: Vec<Dot> = Vec::new();
        for copy in 0..COPIES {
            for (index, ink) in INK_WHEEL.into_iter().enumerate() {
                let taken = self.taken.iter().any(|(taken, _)| *taken == ink);
                let swatch = format!("var(--project-{})", ink.as_str());
                let on_point = self.on_point.clone();
                let dot = |class: &'static str| {
                    let part = el(&STYLES, class)
                        .tag("button")
                        .style("--swatch", swatch.clone());
                    if taken {
                        part.attr("data-taken", "")
                    } else {
                        part
                    }
                };
                if copy != 1 {
                    let (pick, point) = (on_pick.clone(), on_point.clone());
                    let dot_id = sub(&id, format!("copy-{copy}-{}", ink.as_str()));
                    dots.push(Dot::Plain(
                        dot("dot").id(dot_id.clone()).on(div()
                            .id(dot_id)
                            .cursor_pointer()
                            .on_click(move |_, window, cx| pick(ink, window, cx))
                            .on_hover(move |over, window, cx| {
                                if let Some(point) = &point {
                                    point(over.then_some(ink), window, cx);
                                }
                            })),
                    ));
                    continue;
                }
                let name = labels[index].clone();
                let dot_id = sub(&id, format!("dot-{}", ink.as_str()));
                let focus = focuses[index].clone();
                let checked = ink == self.value;
                let stop = checked;
                let (click, space, keys) =
                    (group.choose.clone(), group.choose.clone(), group.clone());
                let tip = {
                    let (name, focus, dot_id) = (name.clone(), focus.clone(), dot_id.clone());
                    OpenWith(Box::new(move |opening| {
                        let make = Made(Box::new(move |window, cx| {
                            let (root, pointer) = Pressable {
                                on_click: Some(Rc::new(move |event, window, cx| {
                                    if !matches!(event, ClickEvent::Keyboard(_)) {
                                        click(index, window, cx);
                                    }
                                })),
                                focus: Some(focus.clone()),
                                slot: Slotted {
                                    description: opening.description,
                                    on_key_down: Some(Rc::new(move |event, window, cx| {
                                        keys.key(index, event, window, cx)
                                    })),
                                    on_hover: on_point.as_ref().map(|point| {
                                        let point = point.clone();
                                        Rc::new(move |over: &bool, window: &mut Window, cx: &mut App| {
                                            point(over.then_some(ink), window, cx)
                                        }) as _
                                    }),
                                    ..Slotted::default()
                                },
                                ..Pressable::new(
                                    dot_id.clone(),
                                    name.clone(),
                                    forced::take(Kind::new("button").role("radio").attr(
                                        "aria-checked",
                                        if checked { "true" } else { "false" },
                                    )),
                                )
                            }
                            .build(window, cx);
                            // One stop for the wheel, the chosen ink: said after the button's own, which is one always.
                            let handle = focus.clone().tab_stop(stop);
                            let root = root
                                .on_key_up(move |event: &KeyUpEvent, window, cx| {
                                    let key = &event.keystroke;
                                    if key.key == "space" && !key.modifiers.modified() {
                                        space(index, window, cx);
                                        window.prevent_default();
                                    }
                                })
                                .role(Role::RadioButton)
                                .aria_toggled(if checked {
                                    accesskit::Toggled::True
                                } else {
                                    accesskit::Toggled::False
                                })
                                .track_focus(&handle);
                            let part = el(&STYLES, "dot")
                                .tag("button")
                                .style("--swatch", format!("var(--project-{})", ink.as_str()))
                                .id(dot_id.clone())
                                .pointer(pointer)
                                .on(root)
                                .observed();
                            let part = if taken {
                                part.attr("data-taken", "")
                            } else {
                                part
                            };
                            part.into_any_element()
                        }));
                        (make.into_any_element(), true)
                    }))
                };
                dots.push(Dot::Radio(
                    Tooltip::new(sub(&id, format!("tip-{}", ink.as_str())), tip, name)
                        .focus(&focus),
                ));
            }
        }

        let paper = althar_kit::theme::colour(theme.paper);
        // Opaque at the window's end, clear a share in.
        let fade = |right: bool| {
            let (from, to) = if right {
                (paper.opacity(0.), paper)
            } else {
                (paper, paper.opacity(0.))
            };
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(relative(0.18))
                .map(|fade| if right { fade.right_0() } else { fade.left_0() })
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(from, 0.),
                    linear_color_stop(to, 1.),
                ))
        };
        let before = IconButton::new(sub(&id, "before"), IconName::ChevronL, said.before)
            .size(IconButtonSize::Small)
            .on_click({
                let by = step(-1);
                move |_, window, cx| by(window, cx)
            })
            .tipped(sub(&id, "before-tip"), window, cx);
        let after = IconButton::new(sub(&id, "after"), IconName::Chevron, said.after)
            .size(IconButtonSize::Small)
            .on_click({
                let by = step(1);
                move |_, window, cx| by(window, cx)
            })
            .tipped(sub(&id, "after-tip"), window, cx);
        let surprise = Button::new(sub(&id, "surprise"), said.surprise)
            .class(&STYLES, "surprise")
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
            .icon(IconName::Reload)
            .on_click(roll);

        // The ring is a spread shadow round nothing, which the engine fills in: drawn as an outline instead.
        let mut notch = el(&STYLES, "notch")
            .tag("span")
            .style("box-shadow", "none")
            .style("outline", "2px solid var(--t-1)");
        if landed > 0 {
            notch = notch.attr("data-landed", if landed % 2 == 1 { "odd" } else { "even" });
        }
        let mut track = el(&STYLES, "track")
            .id(sub(&id, "track"))
            .on(div()
                .id(sub(&id, "track"))
                .role(Role::RadioGroup)
                .aria_label(said.colour))
            .observed()
            .style(
                "transform",
                format!("translateX({}px)", -(place as f32 * STEP + STEP / 2.)),
            );
        if snap {
            track = track.attr("data-snap", "");
        }
        if rolling {
            track = track.attr("data-rolling", "");
        }
        el(&STYLES, "strip")
            .id(sub(&id, "strip"))
            .child(el(&STYLES, "step").styling(before))
            .child(
                el(&STYLES, "window")
                    .child(notch)
                    .child(dots.into_iter().fold(track, |track, dot| match dot {
                        Dot::Plain(dot) => track.child(dot),
                        Dot::Radio(tip) => track.element(tip),
                    }))
                    .element(fade(false))
                    .element(fade(true)),
            )
            .child(el(&STYLES, "step").styling(after))
            .element(surprise)
    }
}

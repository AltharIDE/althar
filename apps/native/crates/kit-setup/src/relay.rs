//! `setup/Relay`: reach this computer from anywhere, wherever the person meets it, each drawn as the wire: its
//! setting, a card on their account's page ([`RelayCard`]); a band at the head of Computers while this computer is
//! reached only on its Wi-Fi, or stopped ([`RelayBand`]); and one line at the foot of Pair a phone ([`RelayOffer`]).
//! Each press acts in place: the switch, Reach it from anywhere, Sign in (whose code the app puts under it), Make a
//! new key. What went wrong says what still works, its own network, and the one way on. Nothing nags: the band and
//! the line say nothing more once it's on, but where.
//!
//! [`RelayWire`] is the drawing: this computer, Althar's relay and your phone (a worker, at Add a worker's foot) on a
//! dotted board, joined by lines drawn as the link stands. The board's dots (a `radial-gradient` tiled every 14px)
//! and the lines (the web's `<svg>` lines, dashed in screen pixels) are painted here, beside their `El`s, as the
//! engine draws neither; what travels along a line (`march`, `travel`) stands still, as an infinite animation does
//! where it starts.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    css::{El, Module, el},
    foundations::{Icon, IconName, device::device},
    primitives::{
        Button, ButtonSize, ButtonVariant, LinkButton, Problem, ProblemSize, Spinner, SpinnerSize,
        Switch,
    },
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, div, fill, point, prelude::FluentBuilder as _, px, size,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/Relay/Relay.module.css");
static WIRE: Module = Module::new("setup/Relay/RelayWire.module.css");

/// How the relay stands, as these show it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RelayStage {
    /// Signed out, and never on here.
    Out,
    /// It was on; it stopped as the sign-in here ran out.
    Lapsed,
    /// It was on; it stopped as this computer was unlinked from the account elsewhere.
    Removed,
    Off,
    Connecting {
        #[serde(default)]
        problem: Option<SharedString>,
    },
    On,
    /// Another computer linked with a copy of this one's relay key and took its place.
    Copied,
    /// Refused for another reason, in its words.
    Stopped {
        problem: SharedString,
    },
}

impl RelayStage {
    /// As data names it.
    pub fn kind(&self) -> &'static str {
        match self {
            RelayStage::Out => "out",
            RelayStage::Lapsed => "lapsed",
            RelayStage::Removed => "removed",
            RelayStage::Off => "off",
            RelayStage::Connecting { .. } => "connecting",
            RelayStage::On => "on",
            RelayStage::Copied => "copied",
            RelayStage::Stopped { .. } => "stopped",
        }
    }

    /// How the wire draws it.
    pub fn wire(&self) -> WireStage {
        match self {
            RelayStage::On => WireStage::On,
            RelayStage::Connecting { .. } => WireStage::Connecting,
            RelayStage::Copied => WireStage::Copied,
            RelayStage::Stopped { .. } | RelayStage::Lapsed | RelayStage::Removed => {
                WireStage::Stopped
            }
            RelayStage::Out | RelayStage::Off => WireStage::Off,
        }
    }

    /// Signed in here: the relay has a switch.
    pub fn signed_in(&self) -> bool {
        !matches!(
            self,
            RelayStage::Out | RelayStage::Lapsed | RelayStage::Removed
        )
    }
}

/// A paired phone that couldn't reach this computer away from its Wi-Fi: its name, and when, as the person reads it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RelayMissed {
    pub name: SharedString,
    pub when: SharedString,
}

/// This computer, as the drawing names it: its name, and where it answers on its own network.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct RelayHere {
    pub name: SharedString,
    #[serde(default, rename = "where")]
    pub place: Option<SharedString>,
}

/// How the link stands, as drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireStage {
    Off,
    Connecting,
    On,
    Stopped,
    Copied,
}

impl WireStage {
    fn as_str(self) -> &'static str {
        match self {
            WireStage::Off => "off",
            WireStage::Connecting => "connecting",
            WireStage::On => "on",
            WireStage::Stopped => "stopped",
            WireStage::Copied => "copied",
        }
    }
}

/// As a card's head, a band's picture or a dialog's line: only the card has room for names, so the others draw the
/// three by their marks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WireSize {
    #[default]
    Card,
    Band,
    Mini,
}

impl WireSize {
    fn as_str(self) -> &'static str {
        match self {
            WireSize::Card => "card",
            WireSize::Band => "band",
            WireSize::Mini => "mini",
        }
    }
}

/// What reaches it at the far end: a phone, or a worker where it's drawn at Add a worker's foot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RelayFar {
    #[default]
    Phone,
    Worker,
}

/// How a line between two of them is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineStage {
    Draft,
    Checking,
    Connected,
    Broken,
}

impl LineStage {
    fn as_str(self) -> &'static str {
        match self {
            LineStage::Draft => "draft",
            LineStage::Checking => "checking",
            LineStage::Connected => "connected",
            LineStage::Broken => "broken",
        }
    }
}

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// The web's `.line line`: a stroke 1.25 wide along the middle of a box 12 high, dashed 3 on and 4 off in screen
/// pixels unless `solid`, from `from` to `to` as shares of the box's width.
pub(crate) fn stroke(
    bounds: Bounds<Pixels>,
    (from, to): (f32, f32),
    ink: Hsla,
    solid: bool,
    window: &mut Window,
) {
    let width = f32::from(bounds.size.width);
    let (start, end) = (width * from, width * to);
    let top = bounds.origin.y + px(6. - 1.25 / 2.);
    let mut piece = |from: f32, to: f32| {
        window.paint_quad(fill(
            Bounds::new(
                point(bounds.origin.x + px(from), top),
                size(px(to - from), px(1.25)),
            ),
            ink,
        ));
    };
    if solid {
        piece(start, end);
        return;
    }
    let mut at = start;
    while at < end {
        piece(at, (at + 3.).min(end));
        at += 7.;
    }
}

/// A line between two of the board's three: the web's `<svg class={s.line}>`.
fn line(stage: LineStage, broken: bool, copied: bool, cx: &App) -> El {
    let theme = cx.theme().tokens;
    let (ink, solid) = match stage {
        LineStage::Draft => (colour(theme.t_4), false),
        LineStage::Checking => (colour(theme.live), false),
        // `color-mix(in srgb, var(--live) 45%, transparent)`.
        LineStage::Connected => (colour(theme.live).opacity(0.45), true),
        LineStage::Broken if copied => (colour(theme.danger), true),
        LineStage::Broken => (colour(theme.t_4), false),
    };
    let comet = colour(theme.live);
    el(&WIRE, "line")
        .tag("svg")
        .attr("data-stage", stage.as_str())
        .element(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    if broken {
                        stroke(bounds, (0., 0.38), ink, solid, window);
                        stroke(bounds, (0.62, 1.), ink, solid, window);
                    } else {
                        stroke(bounds, (0., 1.), ink, solid, window);
                    }
                    if stage == LineStage::Connected {
                        // `.comet` where its `travel` starts: its dash just off the line's start, its round end's
                        // half showing.
                        window.paint_quad(fill(
                            Bounds::new(
                                point(bounds.origin.x, bounds.origin.y + px(5.)),
                                size(px(1.), px(2.)),
                            ),
                            comet,
                        ));
                    }
                },
            )
            .size_full(),
        )
}

/// The board's dots: `radial-gradient(circle, var(--line-2) 0.8px, transparent 1.2px)` every 14px, from its corner.
pub(crate) fn dots(cx: &App) -> AnyElement {
    let ink = colour(cx.theme().tokens.line_2);
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let (width, height) =
                        (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    let mut y = 7.;
                    while y - 1. < height {
                        let mut x = 7.;
                        while x - 1. < width {
                            window.paint_quad(
                                fill(
                                    Bounds::new(
                                        point(
                                            bounds.origin.x + px(x - 1.),
                                            bounds.origin.y + px(y - 1.),
                                        ),
                                        size(px(2.), px(2.)),
                                    ),
                                    ink,
                                )
                                .corner_radii(px(1.)),
                            );
                            x += 14.;
                        }
                        y += 14.;
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// The relay, drawn as Connect a workspace draws a connection. Decoration: the words beside it say what it shows.
#[derive(IntoElement)]
pub struct RelayWire {
    id: ElementId,
    stage: WireStage,
    size: WireSize,
    here: RelayHere,
    phone: Option<SharedString>,
    far: RelayFar,
}

impl RelayWire {
    pub fn new(id: impl Into<ElementId>, stage: WireStage, here: RelayHere) -> RelayWire {
        RelayWire {
            id: id.into(),
            stage,
            size: WireSize::Card,
            here,
            phone: None,
            far: RelayFar::Phone,
        }
    }

    pub fn size(mut self, size: WireSize) -> RelayWire {
        self.size = size;
        self
    }

    /// The phone paired with it, where one is; else "Your phone", pencilled.
    pub fn phone(mut self, phone: Option<SharedString>) -> RelayWire {
        self.phone = phone;
        self
    }

    pub fn far(mut self, far: RelayFar) -> RelayWire {
        self.far = far;
        self
    }
}

impl RenderOnce for RelayWire {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.relay_wire;
        let (stage, size) = (self.stage, self.size);
        let named = size == WireSize::Card;
        let on = stage == WireStage::On;
        let broken = matches!(stage, WireStage::Stopped | WireStage::Copied);
        let copied = stage == WireStage::Copied;
        let left = if on {
            LineStage::Connected
        } else if stage == WireStage::Connecting {
            LineStage::Checking
        } else if broken {
            LineStage::Broken
        } else {
            LineStage::Draft
        };
        let label = match stage {
            WireStage::Connecting => Some(t.linking),
            WireStage::Copied => Some(t.displaced),
            _ => None,
        };
        let glyph = if size == WireSize::Mini { 11. } else { 15. };
        let far_icon = match self.far {
            RelayFar::Phone => IconName::Phone,
            RelayFar::Worker => IconName::Worker,
        };
        let far_name: SharedString = match self.far {
            RelayFar::Worker => t.your_worker.into(),
            RelayFar::Phone => self.phone.unwrap_or(t.your_phone.into()),
        };
        let far_where = if on {
            t.anywhere
        } else if self.far == RelayFar::Worker {
            t.network_only
        } else {
            t.wifi_only
        };
        let here_where: SharedString = if on {
            t.linked.into()
        } else {
            self.here.place.clone().unwrap_or_default()
        };
        let card = |icon: IconName, name: SharedString, place: SharedString| {
            el(&WIRE, "card")
                .tag("span")
                .child(
                    el(&WIRE, "glyph")
                        .tag("span")
                        .element(Icon::new(icon).size(glyph)),
                )
                .when(named, |card| {
                    card.child(
                        el(&WIRE, "words")
                            .tag("span")
                            .child(el(&WIRE, "name").tag("span").text(name))
                            .child(el(&WIRE, "where").tag("span").text(place)),
                    )
                })
        };
        el(&WIRE, "frame")
            .attr("data-size", size.as_str())
            .id(self.id.clone())
            .child(
                el(&WIRE, "board")
                    .attr("data-size", size.as_str())
                    .attr("data-stage", stage.as_str())
                    .child(
                        card(IconName::Computer, self.here.name.clone(), here_where)
                            .attr("data-here", ""),
                    )
                    .child(
                        el(&WIRE, "wire")
                            .tag("span")
                            .when_some(label.filter(|_| named), |wire, label| {
                                wire.child(el(&WIRE, "how").tag("span").text(label))
                            })
                            .child(line(left, broken, copied, cx)),
                    )
                    .child(
                        el(&WIRE, "node")
                            .tag("span")
                            .map(|node| match stage {
                                WireStage::Connecting => node.element(
                                    Spinner::new(sub(&self.id, "linking")).size(SpinnerSize::Small),
                                ),
                                _ => node.element(
                                    Icon::new(if broken {
                                        IconName::Problem
                                    } else {
                                        IconName::Globe
                                    })
                                    .size(glyph),
                                ),
                            })
                            .when(named, |node| {
                                node.child(el(&WIRE, "nodeName").tag("span").text(t.relay))
                            }),
                    )
                    .child(
                        el(&WIRE, "wire")
                            .tag("span")
                            .when(named && on, |wire| {
                                wire.child(el(&WIRE, "how").tag("span").text(t.end_to_end))
                            })
                            .child(line(
                                if on {
                                    LineStage::Connected
                                } else {
                                    LineStage::Draft
                                },
                                false,
                                copied,
                                cx,
                            )),
                    )
                    .child(
                        card(far_icon, far_name, far_where.into())
                            .when(!on, |card| card.attr("data-pencil", "")),
                    )
                    .element(dots(cx)),
            )
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Turned = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// The drawing, for a stage.
fn drawing(
    id: &ElementId,
    stage: &RelayStage,
    size: WireSize,
    here: RelayHere,
    phone: Option<SharedString>,
    far: RelayFar,
) -> RelayWire {
    RelayWire::new(sub(id, "wire"), stage.wire(), here)
        .size(size)
        .phone(phone)
        .far(far)
}

/// The kit's words for the relay, with this device named.
struct Text {
    said: althar_words::types::RelayText,
    this: &'static str,
    this_capital: &'static str,
}

fn text() -> Text {
    let device = device();
    Text {
        said: words().kit.setup.relay,
        this: device.this,
        this_capital: device.This,
    }
}

/* ---- the setting, on the account's page ---------------------------------------------- */

/// What a story's JSON gives the card beside its handlers.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayCardProps {
    pub stage: RelayStage,
    pub here: RelayHere,
    #[serde(default)]
    pub phone: Option<SharedString>,
    /// A paired phone's try from away, said under the switch while it's off.
    #[serde(default)]
    pub missed: Option<RelayMissed>,
    /// Lit for a moment, where another place sent the person here.
    #[serde(default)]
    pub lit: bool,
}

/// The relay's setting, a card on the account's page.
#[derive(IntoElement)]
pub struct RelayCard {
    id: ElementId,
    props: RelayCardProps,
    on_change: Option<Turned>,
    on_new_key: Option<Then>,
}

impl RelayCard {
    pub fn new(id: impl Into<ElementId>, props: RelayCardProps) -> RelayCard {
        RelayCard {
            id: id.into(),
            props,
            on_change: None,
            on_new_key: None,
        }
    }

    pub fn on_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> RelayCard {
        self.on_change = Some(Rc::new(on));
        self
    }

    pub fn on_new_key(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RelayCard {
        self.on_new_key = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for RelayCard {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = text();
        let id = self.id;
        let RelayCardProps {
            stage,
            here,
            phone,
            missed,
            lit,
        } = self.props;
        let title: SharedString = t.said.title(t.this).into();
        let line: Option<SharedString> = match &stage {
            RelayStage::Out => Some(t.said.free.into()),
            RelayStage::Lapsed => Some(t.said.lapsed.into()),
            RelayStage::Removed => Some(t.said.removed(t.this).into()),
            RelayStage::On => Some(t.said.note_on.into()),
            RelayStage::Off => Some(t.said.note.into()),
            _ => None,
        };
        let connecting = matches!(stage, RelayStage::Connecting { .. });
        let words = el(&STYLES, "words")
            .tag("span")
            .child(el(&STYLES, "title").tag("span").text(title.clone()))
            .when_some(line, |words, line| {
                words.child(el(&STYLES, "line").tag("span").text(line))
            })
            .when(connecting, |words| {
                words.child(
                    el(&STYLES, "connecting")
                        .tag("span")
                        .element(Spinner::new(sub(&id, "connecting")).size(SpinnerSize::Small))
                        .text(t.said.connecting),
                )
            })
            .when_some(
                match &stage {
                    RelayStage::Connecting { problem } => problem.clone(),
                    _ => None,
                },
                |words, problem| words.child(el(&STYLES, "line").tag("span").text(problem)),
            )
            .when_some(
                missed.filter(|_| stage == RelayStage::Off),
                |words, missed| {
                    words.child(
                        el(&STYLES, "missed")
                            .tag("span")
                            .child(
                                El::new()
                                    .tag("svg")
                                    .styling(Icon::new(IconName::Phone).size(12.)),
                            )
                            .text(t.said.missed(&missed.name, &missed.when)),
                    )
                },
            );
        let on_change = self.on_change;
        let on_new_key = self.on_new_key;
        el(&STYLES, "card")
            .tag("section")
            .when(lit, |card| card.attr("data-lit", "true"))
            .on(div()
                .id(id.clone())
                .role(Role::Region)
                .aria_label(title.clone()))
            .observed()
            .element(drawing(
                &id,
                &stage,
                WireSize::Card,
                here,
                phone,
                RelayFar::Phone,
            ))
            .child(
                el(&STYLES, "body")
                    .child(words)
                    .when(stage.signed_in(), |body| {
                        let mut switch =
                            Switch::new(sub(&id, "switch"), stage != RelayStage::Off).label(title);
                        if let Some(on_change) = on_change {
                            switch =
                                switch.on_change(move |on, window, cx| on_change(on, window, cx));
                        }
                        body.element(switch)
                    }),
            )
            .when(stage == RelayStage::Copied, |card| {
                let mut new_key =
                    Button::new(sub(&id, "new-key"), t.said.new_key).size(ButtonSize::Small);
                if let Some(on) = on_new_key {
                    new_key = new_key.on_click(move |_, window, cx| on(window, cx));
                }
                card.child(
                    el(&STYLES, "under").element(
                        Problem::new(
                            sub(&id, "copied"),
                            El::new()
                                .tag("span")
                                .text(format!("{} ", t.said.copied(t.this)))
                                .child(
                                    el(&STYLES, "quiet")
                                        .tag("span")
                                        .text(t.said.copied_safe(t.this)),
                                ),
                        )
                        .size(ProblemSize::Small)
                        .action(new_key),
                    ),
                )
            })
            .when_some(
                match &stage {
                    RelayStage::Stopped { problem } => Some(problem.clone()),
                    _ => None,
                },
                |card, problem| {
                    card.child(el(&STYLES, "under").element(
                        Problem::new(sub(&id, "stopped"), problem).size(ProblemSize::Small),
                    ))
                },
            )
    }
}

/* ---- Computers: a band at its head ---------------------------------------------------- */

/// What a story's JSON gives the band beside its handlers and what is under it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayBandProps {
    pub stage: RelayStage,
    pub here: RelayHere,
    #[serde(default)]
    pub phone: Option<SharedString>,
    #[serde(default)]
    pub missed: Option<RelayMissed>,
}

/// A band at the head of Computers while this computer is reached only on its Wi-Fi, or stopped.
#[derive(IntoElement)]
pub struct RelayBand {
    id: ElementId,
    props: RelayBandProps,
    on_turn_on: Option<Then>,
    on_sign_in: Option<Then>,
    on_new_key: Option<Then>,
    on_account: Option<Then>,
    under: Option<AnyElement>,
}

impl RelayBand {
    pub fn new(id: impl Into<ElementId>, props: RelayBandProps) -> RelayBand {
        RelayBand {
            id: id.into(),
            props,
            on_turn_on: None,
            on_sign_in: None,
            on_new_key: None,
            on_account: None,
            under: None,
        }
    }

    pub fn on_turn_on(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RelayBand {
        self.on_turn_on = Some(Rc::new(on));
        self
    }

    pub fn on_sign_in(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RelayBand {
        self.on_sign_in = Some(Rc::new(on));
        self
    }

    pub fn on_new_key(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RelayBand {
        self.on_new_key = Some(Rc::new(on));
        self
    }

    /// Opens the account, where the setting is: offered once it's on.
    pub fn on_account(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RelayBand {
        self.on_account = Some(Rc::new(on));
        self
    }

    /// Under it, across it: the sign-in's code while it waits, as the app draws it.
    pub fn under(mut self, under: impl IntoElement) -> RelayBand {
        self.under = Some(under.into_any_element());
        self
    }
}

/// A small button that calls `on`.
fn press(id: ElementId, label: &'static str, on: Option<Then>) -> Button {
    let mut button = Button::new(id, label).size(ButtonSize::Small);
    if let Some(on) = on {
        button = button.on_click(move |_, window, cx| on(window, cx));
    }
    button
}

impl RenderOnce for RelayBand {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = text();
        let id = self.id;
        let RelayBandProps {
            stage,
            here,
            phone,
            missed,
        } = self.props;
        let waits = self.under.is_some();
        let sign_in = |label: &'static str, on: Option<Then>| {
            (!waits).then(|| {
                press(sub(&id, "sign-in"), label, on)
                    .icon(IconName::External)
                    .into_any_element()
            })
        };
        let (title, line, action): (SharedString, Option<SharedString>, Option<AnyElement>) =
            match &stage {
                RelayStage::On => (
                    t.said.band_on(t.this_capital).into(),
                    Some(t.said.band_on_line.into()),
                    self.on_account.map(|on| {
                        LinkButton::new(sub(&id, "account"), t.said.in_your_account)
                            .on_click(move |_, window, cx| on(window, cx))
                            .into_any_element()
                    }),
                ),
                RelayStage::Connecting { problem } => {
                    (t.said.connecting.into(), problem.clone(), None)
                }
                RelayStage::Copied => (
                    t.said.band_copied(t.this_capital).into(),
                    Some(t.said.band_copied_line.into()),
                    Some(
                        press(sub(&id, "new-key"), t.said.new_key, self.on_new_key)
                            .into_any_element(),
                    ),
                ),
                RelayStage::Lapsed | RelayStage::Removed => (
                    t.said.band_stopped(t.this_capital).into(),
                    Some(if stage == RelayStage::Lapsed {
                        t.said.band_lapsed.into()
                    } else {
                        t.said.band_removed.into()
                    }),
                    sign_in(t.said.sign_in_again, self.on_sign_in),
                ),
                RelayStage::Stopped { problem } => (
                    t.said.band_stopped(t.this_capital).into(),
                    Some(problem.clone()),
                    None,
                ),
                RelayStage::Out => (
                    t.said.band_title(t.this_capital).into(),
                    Some(t.said.band_out.into()),
                    sign_in(t.said.sign_in, self.on_sign_in),
                ),
                RelayStage::Off => (
                    t.said.band_title(t.this_capital).into(),
                    Some(match &missed {
                        None => t.said.band_off.into(),
                        Some(missed) => t.said.missed(&missed.name, &missed.when).into(),
                    }),
                    Some(
                        press(sub(&id, "turn-on"), t.said.turn_on, self.on_turn_on)
                            .variant(ButtonVariant::Signal)
                            .into_any_element(),
                    ),
                ),
            };
        let slim = matches!(stage, RelayStage::On | RelayStage::Connecting { .. });
        let connecting = matches!(stage, RelayStage::Connecting { .. });
        el(&STYLES, "bandFrame").id(sub(&id, "frame")).child(
            el(&STYLES, "band")
                .tag("section")
                .when(slim, |band| band.attr("data-slim", "true"))
                .attr("data-stage", stage.kind())
                .on(div()
                    .id(id.clone())
                    .role(Role::Region)
                    .aria_label(t.said.title(t.this)))
                .observed()
                .child(el(&STYLES, "bandDrawing").element(drawing(
                    &id,
                    &stage,
                    WireSize::Band,
                    here,
                    phone,
                    RelayFar::Phone,
                )))
                .child(
                    el(&STYLES, "bandBody")
                        .child(
                            el(&STYLES, "words")
                                .tag("span")
                                .child(
                                    el(&STYLES, "bandTitle")
                                        .tag("span")
                                        .when(connecting, |title| {
                                            title.element(
                                                Spinner::new(sub(&id, "connecting"))
                                                    .size(SpinnerSize::Small),
                                            )
                                        })
                                        .text(title),
                                )
                                .when_some(line, |words, line| {
                                    words.child(el(&STYLES, "line").tag("span").text(line))
                                }),
                        )
                        .when_some(action, |body, action| body.element(action))
                        .when_some(self.under, |body, under| {
                            body.child(el(&STYLES, "bandUnder").element(under))
                        }),
                ),
        )
    }
}

/* ---- the line at the foot of Pair a phone -------------------------------------------------- */

/// What a story's JSON gives the line beside its handlers and what is under it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayOfferProps {
    pub stage: RelayStage,
    /// Whose dialog's foot it's at: Pair a phone's, or Add a worker's.
    #[serde(default)]
    pub at: RelayFar,
}

/// One line at the foot of Pair a phone, or of Add a worker.
#[derive(IntoElement)]
pub struct RelayOffer {
    id: ElementId,
    props: RelayOfferProps,
    on_turn_on: Option<Then>,
    on_sign_in: Option<Then>,
    on_new_key: Option<Then>,
    under: Option<AnyElement>,
}

impl RelayOffer {
    pub fn new(id: impl Into<ElementId>, props: RelayOfferProps) -> RelayOffer {
        RelayOffer {
            id: id.into(),
            props,
            on_turn_on: None,
            on_sign_in: None,
            on_new_key: None,
            under: None,
        }
    }

    pub fn on_turn_on(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RelayOffer {
        self.on_turn_on = Some(Rc::new(on));
        self
    }

    pub fn on_sign_in(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RelayOffer {
        self.on_sign_in = Some(Rc::new(on));
        self
    }

    pub fn on_new_key(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RelayOffer {
        self.on_new_key = Some(Rc::new(on));
        self
    }

    /// Under it: the sign-in's code while it waits, as the app draws it.
    pub fn under(mut self, under: impl IntoElement) -> RelayOffer {
        self.under = Some(under.into_any_element());
        self
    }
}

impl RenderOnce for RelayOffer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = text();
        let id = self.id;
        let RelayOfferProps { stage, at } = self.props;
        let worker = at == RelayFar::Worker;
        // Turned on from this line: it says so once, rather than vanishing under the press.
        let pressed = window.use_keyed_state((id.clone(), "pressed"), cx, |_, _| false);
        let was_pressed = *pressed.read(cx);
        let press_then = |act: Option<Then>| -> Option<Then> {
            let pressed = pressed.clone();
            Some(Rc::new(move |window, cx| {
                pressed.update(cx, |pressed, _| *pressed = true);
                if let Some(act) = &act {
                    act(window, cx);
                }
                window.refresh();
            }))
        };
        let waits = self.under.is_some();
        let (words, action, tone): (El, Option<Button>, Option<&'static str>) = match &stage {
            RelayStage::Out | RelayStage::Lapsed | RelayStage::Removed => {
                let again = stage != RelayStage::Out;
                let said = match (again, worker) {
                    (true, true) => t.said.worker_again(t.this),
                    (true, false) => t.said.offer_again(t.this),
                    (false, true) => t.said.worker_out(t.this),
                    (false, false) => t.said.offer_out(t.this),
                };
                (
                    El::new().text(said),
                    (!waits).then(|| {
                        press(
                            sub(&id, "sign-in"),
                            if again {
                                t.said.sign_in_again
                            } else {
                                t.said.sign_in
                            },
                            press_then(self.on_sign_in),
                        )
                        .icon(IconName::External)
                    }),
                    None,
                )
            }
            RelayStage::Off => (
                El::new().text(if worker {
                    t.said.worker_off(t.this)
                } else {
                    t.said.offer_off(t.this)
                }),
                Some(
                    press(
                        sub(&id, "turn-on"),
                        t.said.turn_on,
                        press_then(self.on_turn_on),
                    )
                    .variant(ButtonVariant::Signal),
                ),
                None,
            ),
            RelayStage::Copied => (
                El::new().text(t.said.offer_copied(t.this)),
                Some(press(sub(&id, "new-key"), t.said.new_key, self.on_new_key)),
                Some("problem"),
            ),
            _ if !was_pressed => return div().into_any_element(),
            RelayStage::Connecting { .. } => (El::new().text(t.said.connecting), None, None),
            RelayStage::Stopped { problem } => {
                (El::new().text(problem.clone()), None, Some("problem"))
            }
            RelayStage::On => (
                El::new().child(
                    el(&STYLES, "done")
                        .tag("span")
                        .element(Icon::new(IconName::Check).size(13.))
                        .text(if worker {
                            t.said.worker_on(t.this)
                        } else {
                            t.said.offer_on.to_owned()
                        }),
                ),
                None,
                Some("done"),
            ),
        };
        el(&STYLES, "offer")
            .when_some(tone, |offer, tone| offer.attr("data-tone", tone))
            .element(drawing(
                &id,
                &stage,
                WireSize::Mini,
                RelayHere {
                    name: t.this_capital.into(),
                    place: None,
                },
                None,
                at,
            ))
            .child(words.tag("span").class(&STYLES, "offerWords"))
            .when_some(action, |offer, action| offer.element(action))
            .when_some(self.under, |offer, under| {
                offer.child(el(&STYLES, "offerUnder").element(under))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::observe::Node;
    use gpui_kit::{
        AnyElement, App, IntoElement as _, ParentElement as _, Role, TestAppContext,
        VisualTestContext, Window, accesskit::Toggled, div,
    };

    use super::{
        RelayBand, RelayBandProps, RelayCard, RelayCardProps, RelayFar, RelayHere, RelayMissed,
        RelayOffer, RelayOfferProps, RelayStage, RelayWire, WireStage, text,
    };
    use crate::harness::{Count, app, click, frame, nodes, open};

    fn here() -> RelayHere {
        RelayHere {
            name: "MacBook Pro".into(),
            place: Some("mara-mbp.local".into()),
        }
    }

    /// Every word the window paints, its lines joined, as a page's text content.
    fn painted(cx: &mut VisualTestContext) -> String {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let lines: Vec<String> = cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        });
        lines
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The words painted inside a node.
    fn words_in(node: &Node, cx: &mut VisualTestContext) -> String {
        let lines = cx.update(|window, _| althar_kit::observe::painted_text(window));
        lines[node.lines.clone()]
            .iter()
            .map(|line| line.text.to_string())
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn find(cx: &mut VisualTestContext, role: Role, name: &str) -> Option<Node> {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
    }

    fn of_role(cx: &mut VisualTestContext, role: Role) -> Vec<Node> {
        nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == role)
            .collect()
    }

    fn press(cx: &mut VisualTestContext, name: &str) {
        let button =
            find(cx, Role::Button, name).unwrap_or_else(|| panic!("no button named {name:?}"));
        click(button.bounds.center(), cx);
    }

    /// What a test shows, and shows again changed: the window draws what the cell holds.
    type Shown<T> = Rc<RefCell<T>>;

    fn show<'a, T: Clone + 'static>(
        app: &'a mut TestAppContext,
        shown: &Shown<T>,
        draw: impl Fn(T, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> &'a mut VisualTestContext {
        let shown = shown.clone();
        open(app, move |window, cx| {
            draw(shown.borrow().clone(), window, cx)
        })
    }

    fn card_props(stage: RelayStage) -> RelayCardProps {
        RelayCardProps {
            stage,
            here: here(),
            phone: None,
            missed: None,
            lit: false,
        }
    }

    fn band_props(stage: RelayStage) -> RelayBandProps {
        RelayBandProps {
            stage,
            here: here(),
            phone: None,
            missed: None,
        }
    }

    #[derive(Clone, Default)]
    struct Handlers {
        turn_on: Count,
        sign_in: Count,
        new_key: Count,
    }

    fn offer(
        at: RelayFar,
        on: &Handlers,
    ) -> impl Fn(RelayStage, &mut Window, &mut App) -> AnyElement + 'static {
        let on = on.clone();
        move |stage, _, _| {
            let (turn_on, sign_in, new_key) =
                (on.turn_on.clone(), on.sign_in.clone(), on.new_key.clone());
            RelayOffer::new("offer", RelayOfferProps { stage, at })
                .on_turn_on(move |_, _| turn_on.bump())
                .on_sign_in(move |_, _| sign_in.bump())
                .on_new_key(move |_, _| new_key.bump())
                .into_any_element()
        }
    }

    fn band(
        on: &Handlers,
        account: &Count,
    ) -> impl Fn((RelayStage, Option<&'static str>), &mut Window, &mut App) -> AnyElement + 'static
    {
        let (on, account) = (on.clone(), account.clone());
        move |(stage, under), _, _| {
            let (turn_on, sign_in, new_key, account) = (
                on.turn_on.clone(),
                on.sign_in.clone(),
                on.new_key.clone(),
                account.clone(),
            );
            let band = RelayBand::new("band", band_props(stage))
                .on_turn_on(move |_, _| turn_on.bump())
                .on_sign_in(move |_, _| sign_in.bump())
                .on_new_key(move |_, _| new_key.bump())
                .on_account(move |_, _| account.bump());
            match under {
                Some(code) => band.under(div().child(code)).into_any_element(),
                None => band.into_any_element(),
            }
        }
    }

    fn card(
        changed: &Rc<RefCell<Vec<bool>>>,
        new_key: &Count,
    ) -> impl Fn(RelayCardProps, &mut Window, &mut App) -> AnyElement + 'static {
        let (changed, new_key) = (changed.clone(), new_key.clone());
        move |props, _, _| {
            let (changed, new_key) = (changed.clone(), new_key.clone());
            RelayCard::new("card", props)
                .on_change(move |on, _, _| changed.borrow_mut().push(on))
                .on_new_key(move |_, _| new_key.bump())
                .into_any_element()
        }
    }

    // The relay's card on the account.

    #[test]
    fn has_a_switch_only_where_someone_is_signed_in_here() {
        for stage in [RelayStage::Out, RelayStage::Lapsed, RelayStage::Removed] {
            let mut app = app();
            let cx = show(
                &mut app,
                &Rc::new(RefCell::new(card_props(stage))),
                card(&Default::default(), &Default::default()),
            );
            assert!(of_role(cx, Role::Switch).is_empty());
        }
        let mut app = app();
        let cx = show(
            &mut app,
            &Rc::new(RefCell::new(card_props(RelayStage::On))),
            card(&Default::default(), &Default::default()),
        );
        let title = format!("Reach {} from anywhere", text().this);
        let switch = find(cx, Role::Switch, &title).expect("the switch");
        assert_eq!(switch.node.toggled(), Some(Toggled::True));
    }

    #[test]
    fn says_what_still_works_where_it_stopped_with_the_sign_in() {
        let mut app = app();
        let cx = show(
            &mut app,
            &Rc::new(RefCell::new(card_props(RelayStage::Lapsed))),
            card(&Default::default(), &Default::default()),
        );
        assert!(painted(cx).contains(
            "Stopped when your sign-in here ran out. Phones on its Wi-Fi still reach it."
        ));
    }

    #[test]
    fn turns_on_and_off_by_its_switch_and_a_copied_key_is_shut_out_by_a_new_one() {
        let (changed, new_key) = (Rc::new(RefCell::new(Vec::new())), Count::default());
        let shown = Rc::new(RefCell::new(card_props(RelayStage::Off)));
        let mut app = app();
        let cx = show(&mut app, &shown, card(&changed, &new_key));
        let switch = of_role(cx, Role::Switch).remove(0);
        click(switch.bounds.center(), cx);
        assert_eq!(*changed.borrow(), [true]);
        *shown.borrow_mut() = card_props(RelayStage::Copied);
        painted(cx);
        let alert = of_role(cx, Role::Alert).remove(0);
        let said = words_in(&alert, cx);
        let this = text().this;
        assert!(
            said.contains(&format!("Another computer is using {this}’s relay key")),
            "{said}"
        );
        assert!(said.contains("Nobody got in with it"), "{said}");
        press(cx, "Make a new key");
        assert_eq!(new_key.get(), 1);
    }

    #[test]
    fn says_a_phones_miss_from_away_only_while_its_off() {
        let missed = Some(RelayMissed {
            name: "Mara’s iPhone".into(),
            when: "today at 08:12".into(),
        });
        let shown = Rc::new(RefCell::new(RelayCardProps {
            missed: missed.clone(),
            ..card_props(RelayStage::Off)
        }));
        let mut app = app();
        let cx = show(
            &mut app,
            &shown,
            card(&Default::default(), &Default::default()),
        );
        assert!(
            painted(cx)
                .contains("Mara’s iPhone couldn’t reach it away from its Wi-Fi, today at 08:12.")
        );
        *shown.borrow_mut() = RelayCardProps {
            missed,
            ..card_props(RelayStage::Connecting { problem: None })
        };
        let said = painted(cx);
        assert!(!said.contains("couldn’t reach it away"), "{said}");
        assert!(said.contains("Connecting to the relay…"), "{said}");
    }

    #[test]
    fn hides_its_drawing_from_assistive_technology_the_words_say_it() {
        let shown = Rc::new(RefCell::new(RelayCardProps {
            phone: Some("Mara’s iPhone".into()),
            ..card_props(RelayStage::On)
        }));
        let mut app = app();
        let cx = show(
            &mut app,
            &shown,
            card(&Default::default(), &Default::default()),
        );
        // The drawing paints the phone's name, and no node says it.
        assert!(painted(cx).contains("Mara’s iPhone"));
        assert!(nodes(cx).iter().all(|node| {
            !node
                .node
                .label()
                .is_some_and(|name| name.contains("Mara’s iPhone"))
        }));
        let title = format!("Reach {} from anywhere", text().this);
        assert!(find(cx, Role::Region, &title).is_some_and(|region| region.visible));
    }

    // The wire.

    #[test]
    fn draws_a_worker_at_its_far_end_where_a_worker_is_what_reaches_it_and_a_phone_otherwise() {
        type Wire = (WireStage, Option<&'static str>, RelayFar);
        let shown: Shown<Wire> = Rc::new(RefCell::new((WireStage::Off, None, RelayFar::Worker)));
        let mut app = app();
        let cx = show(&mut app, &shown, |(stage, phone, far), _, _| {
            RelayWire::new("wire", stage, here())
                .phone(phone.map(Into::into))
                .far(far)
                .into_any_element()
        });
        let said = painted(cx);
        assert!(said.contains("Your worker"), "{said}");
        assert!(said.contains("On its network only"), "{said}");
        *shown.borrow_mut() = (WireStage::On, None, RelayFar::Worker);
        let said = painted(cx);
        assert!(said.contains("Anywhere"), "{said}");
        *shown.borrow_mut() = (WireStage::Off, Some("Mara’s iPhone"), RelayFar::Phone);
        let said = painted(cx);
        assert!(said.contains("Mara’s iPhone"), "{said}");
        assert!(said.contains("On its Wi-Fi only"), "{said}");
    }

    // The band at the head of Computers.

    #[test]
    fn turns_it_on_in_place_and_signs_in_in_place_its_code_under_it() {
        let on = Handlers::default();
        let shown = Rc::new(RefCell::new((RelayStage::Off, None)));
        let mut app = app();
        let cx = show(&mut app, &shown, band(&on, &Default::default()));
        press(cx, "Reach it from anywhere");
        assert_eq!(on.turn_on.get(), 1);
        *shown.borrow_mut() = (RelayStage::Out, None);
        frame(cx);
        press(cx, "Sign in");
        assert_eq!(on.sign_in.get(), 1);
        // While the code waits, it's under the band, and Sign in isn't offered twice.
        *shown.borrow_mut() = (RelayStage::Out, Some("KX4-27Q"));
        assert!(painted(cx).contains("KX4-27Q"));
        assert!(find(cx, Role::Button, "Sign in").is_none());
    }

    #[test]
    fn once_on_says_so_slimly_and_where_its_setting_is() {
        let account = Count::default();
        let shown = Rc::new(RefCell::new((RelayStage::On, None)));
        let mut app = app();
        let cx = show(&mut app, &shown, band(&Default::default(), &account));
        let said = painted(cx);
        assert!(
            said.contains(&format!(
                "{} is reachable from anywhere",
                text().this_capital
            )),
            "{said}"
        );
        press(cx, "In your account");
        assert_eq!(account.get(), 1);
    }

    // Pair a phone's line.

    #[test]
    fn offers_the_relay_where_it_isnt_on_and_says_nothing_once_it_is() {
        let shown = Rc::new(RefCell::new(RelayStage::Out));
        let mut app = app();
        let cx = show(
            &mut app,
            &shown,
            offer(RelayFar::Phone, &Default::default()),
        );
        let said = painted(cx);
        assert!(
            said.contains(&format!(
                "Sign in, and your phone reaches {} away from its Wi-Fi too. Free.",
                text().this
            )),
            "{said}"
        );
        *shown.borrow_mut() = RelayStage::Lapsed;
        frame(cx);
        assert!(find(cx, Role::Button, "Sign in again").is_some_and(|button| button.visible));
        *shown.borrow_mut() = RelayStage::On;
        assert_eq!(painted(cx), "");
    }

    #[test]
    fn speaks_of_a_worker_at_the_foot_of_add_a_worker() {
        let this = text().this;
        let shown = Rc::new(RefCell::new(RelayStage::Out));
        let mut app = app();
        let cx = show(
            &mut app,
            &shown,
            offer(RelayFar::Worker, &Default::default()),
        );
        let said = painted(cx);
        assert!(
            said.contains(&format!(
                "Sign in, and a worker away from {this}’s network reaches it through Althar’s relay. Free."
            )),
            "{said}"
        );
        *shown.borrow_mut() = RelayStage::Off;
        let said = painted(cx);
        assert!(
            said.contains(&format!("Only a worker on {this}’s network reaches it.")),
            "{said}"
        );
    }

    #[test]
    fn turned_on_from_it_says_so_once_its_on_rather_than_vanishing_under_the_press() {
        let on = Handlers::default();
        let shown = Rc::new(RefCell::new(RelayStage::Off));
        let mut app = app();
        let cx = show(&mut app, &shown, offer(RelayFar::Phone, &on));
        press(cx, "Reach it from anywhere");
        assert_eq!(on.turn_on.get(), 1);
        *shown.borrow_mut() = RelayStage::Connecting { problem: None };
        assert!(painted(cx).contains("Connecting to the relay…"));
        *shown.borrow_mut() = RelayStage::On;
        assert!(painted(cx).contains("Reachable from anywhere"));
    }
}

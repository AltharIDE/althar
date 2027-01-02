//! `composer/MergingPill`: what is on its way into a branch, as a pill on the composer's edge beside whatever else
//! floats there, so it stays in view while the thread scrolls on: "Merging", then each pull request a mark and its
//! number. Pressed, it opens into a card the composer's width, a row for each: its mark, number and title, where it
//! stands, and why it came back or what it waits for under it. Its head, or Escape, folds it back. What came back says
//! why on the composer's notice line while the pill is folded ([`MergingBack`]).
//!
//! What it doesn't do as the web does:
//!
//! - The pill and the card reshape into each other through the kit's `edge_morph`, on an edge of the pill's own, which
//!   tells the composer's (`edge_held`) as it changes: what else floats there glides, and the notice comes and goes.
//! - The web reads a piece's text size as drawn from its box over its whole-pixel height; the pill's words are given
//!   that size here ([`PILL_READ`]), so they open into the card's and fold back a hair off them, as the web's do.
//! - The tokens keep to one line, and those with no room are marked `data-cut` and wait in the card, with "…" after
//!   the last that fits. The web reads which wrapped past the line from the page; here it is read from the frame
//!   where all of them are laid out, once for a set of rows ([`Cut`]), so a pill that is given more room later keeps
//!   what it cut until its rows change.
//! - Escape folds the card where focus is in it; the web's listens on the document, from anywhere but a field.
//! - A pull request's row is a link: it carries the link role and opens its address through
//!   [`MergingPill::on_open_url`], or the system's where none is given.
//! - The card's rows take the room between the card's foot and the top of the window ([`rows_room`]); the web's top is
//!   the conversation the pill floats over (`data-floats-host`), which has no counterpart here.
//! - Words of its own (`text`) aren't carried: a consumer that words these differently changes the words.

use std::{cell::RefCell, collections::HashSet, rc::Rc, time::Instant};

use althar_kit::{
    control::{Pointer, focus_handle},
    css::{El, Module, el},
    forced::{self, Forced, Kind},
    foundations::{
        Icon, IconName,
        merge_line::{MergeLineState, merge_line_text},
    },
    motion::{
        MOVE,
        edge_morph::{Edge, edge_around, edge_morph},
        reduced_motion,
    },
    observe::{Observe as _, ObservePart as _},
    primitives::{LiveDot, Pressable, VisuallyHidden, provided},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Div, Element, ElementId, Entity, FocusHandle,
    GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement, KeyDownEvent,
    LayoutId, MouseButton, ParentElement as _, Pixels, Point, RenderOnce, Role, SharedString,
    Stateful, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, canvas, div,
    prelude::FluentBuilder as _, px, size,
};
use serde::Deserialize;

use crate::composer::NoticeLeft;

static STYLES: Module = Module::new("composer/MergingPill/MergingPill.module.css");

/// Kept clear over the opened card, under the top of the conversation it floats over.
const ROOM_ABOVE: f32 = 12.;
/// The card's padding under its rows (`.card`).
const CARD_FOOT: f32 = 4.;
/// The card's head (`.head`).
const HEAD: f32 = 34.;
/// The least its rows ever get: one, which scrolls to the others.
const ONE_ROW: f32 = 30.;

/// The pill's text size (`.pill`), and the card's (`.card`): a mark's, which meets its match by centres.
const PILL_FONT: f32 = 11.5;
const CARD_FONT: f32 = 12.5;
/// The share of their size the web reads words drawn at, in the pill and in the card: their line's height (1.45 of
/// their size) over that height in whole pixels, as `shootEdge` has it of an inline box.
const PILL_READ: f32 = PILL_FONT * 1.45 / 17.;
const CARD_READ: f32 = CARD_FONT * 1.45 / 18.;

/// A piece of the kit's CSS engine named as the web names it, inside what moves it, so it is read where it is drawn.
/// A part of the pill's is another than the card's of its name: the capture would read the two as one that jumped.
struct Named(Stateful<Div>, Option<Part>);

/// What a part is named, and whether it is the card's.
type Part = (&'static str, bool);

impl Styled for Named {
    fn style(&mut self) -> &mut StyleRefinement {
        self.0.style()
    }
}

impl IntoElement for Named {
    type Element = AnyElement;

    fn into_element(self) -> AnyElement {
        match self.1 {
            Some((name, true)) => self.0.sized_part(name).into_any_element(),
            Some((name, false)) => self.0.shaped_part(name, "pill", None).into_any_element(),
            None => self.0.into_any_element(),
        }
    }
}

/// Words or a mark both shapes have (`data-m`): it glides from where its match stood.
fn piece(
    el: El,
    edge: &Edge,
    id: &ElementId,
    key: String,
    center: bool,
    font: f32,
    part: Option<Part>,
) -> El {
    let edge = edge.clone();
    let read = match (center, font == CARD_FONT) {
        (true, _) => 1.,
        (_, true) => CARD_READ,
        (_, false) => PILL_READ,
    };
    el.on(div().id((id.clone(), key.clone())))
        .finish(move |host| {
            edge.piece(key, center, px(font), Named(host, part))
                .read_at(read)
                .into_any_element()
        })
}

/// What only one shape has (`data-m-in`): it fades in once what travels has all but landed.
fn fresh(el: El, edge: &Edge, id: &ElementId, key: String, part: &'static str) -> El {
    let part = Some((part, true));
    let edge = edge.clone();
    el.on(div().id((id.clone(), key.clone())))
        .finish(move |host| edge.fresh(key, Named(host, part)))
}

/// The surface (`data-m-box`): the kit's, reshaping, in the style its CSS gives it.
fn reshaping(
    el: El,
    edge: &Edge,
    id: &ElementId,
    key: String,
    read: Entity<Read>,
    turned: bool,
    card: bool,
) -> El {
    let edge = edge.clone();
    el.on(div().id((id.clone(), "surface")))
        .finish(move |mut host| {
            let mut surface = edge.surface(key);
            *surface.style() = host.style().clone();
            SurfaceRead {
                surface: surface.into_any_element(),
                probe: None,
                read,
                turned,
                card,
            }
            .into_any_element()
        })
}

/// Where the surface is drawn, for the gallery's motion capture: the kit's surface paints its box between its two
/// shapes without saying where, so the same box is worked out here, on the same timing from the same frame, and an
/// empty part named `surface` is laid in it.
#[derive(Default)]
struct Read {
    open: Option<bool>,
    shown: Option<Bounds<Pixels>>,
    from: Option<(Bounds<Pixels>, Instant)>,
}

struct SurfaceRead {
    surface: AnyElement,
    probe: Option<AnyElement>,
    read: Entity<Read>,
    /// The shape changed this frame.
    turned: bool,
    /// Whether it is the card's ([`Named`]).
    card: bool,
}

impl Element for SurfaceRead {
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
        (self.surface.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let now = cx.background_executor().now();
        let travel = !reduced_motion(cx);
        let turned = self.turned;
        let (drawn, plays) = self.read.update(cx, |read, _| {
            if turned {
                read.from = read.shown.filter(|_| travel).map(|shown| (shown, now));
            }
            let between = read.from.and_then(|(from, since)| {
                let elapsed = now.saturating_duration_since(since);
                (!MOVE.done(elapsed)).then(|| {
                    let progress = MOVE.progress(elapsed);
                    Bounds::new(
                        from.origin + (bounds.origin - from.origin) * progress,
                        size(
                            from.size.width + (bounds.size.width - from.size.width) * progress,
                            from.size.height + (bounds.size.height - from.size.height) * progress,
                        ),
                    )
                })
            });
            if between.is_none() {
                read.from = None;
            }
            let drawn = between.unwrap_or(bounds);
            read.shown = Some(drawn);
            (drawn, read.from.is_some())
        });
        self.surface.prepaint(window, cx);
        // Laid out in the window rather than moved there, as GPUI moves an element by whole pixels.
        let mut probe = div()
            .size_full()
            .child(
                div()
                    .absolute()
                    .left(drawn.origin.x)
                    .top(drawn.origin.y)
                    .w(drawn.size.width)
                    .h(drawn.size.height)
                    .shaped_part(
                        "surface",
                        if self.card { "card" } else { "pill" },
                        Some(plays),
                    ),
            )
            .into_any_element();
        probe.prepaint_as_root(
            Point::default(),
            window.viewport_size().map(AvailableSpace::Definite),
            window,
            cx,
        );
        self.probe = Some(probe);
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
        self.surface.paint(window, cx);
        if let Some(probe) = &mut self.probe {
            probe.paint(window, cx);
        }
    }
}

/// One on its way.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergingRow {
    /// Tells it from the others, the same as it moves.
    pub key: SharedString,
    /// As people say it: #1224, or its task's name while it has no pull request.
    pub label: SharedString,
    /// Its pull request's title; empty where it has none yet.
    #[serde(default)]
    pub title: SharedString,
    /// Where its pull request is; none while it has none.
    #[serde(default)]
    pub url: Option<SharedString>,
    pub state: MergeLineState,
    /// For one sent back or in conflict: what is wrong, and who settles it.
    #[serde(default)]
    pub reason: Option<SharedString>,
    /// For one kept for later, not in the line yet: what it waits for, "once its checks pass".
    #[serde(default)]
    pub once: Option<SharedString>,
}

impl MergingRow {
    fn trouble(&self) -> bool {
        matches!(
            self.state,
            MergeLineState::SentBack | MergeLineState::Conflict
        )
    }

    /// Not in line yet: no pull request, or one kept for later.
    fn later(&self) -> bool {
        self.url.is_none() || self.once.is_some()
    }

    /// The class its row and token take for where it stands.
    fn tone(&self) -> Option<&'static str> {
        match self.state {
            MergeLineState::Merged => Some("merged"),
            _ if self.trouble() => Some("back"),
            MergeLineState::Checks | MergeLineState::Merging => Some("live"),
            _ => None,
        }
    }

    /// Where it stands, in words: a kept merge that waits is "not in line yet".
    fn said(&self) -> String {
        if self.later() && self.state == MergeLineState::Waiting {
            words().kit.composer.merging_pill.later.to_string()
        } else {
            self.state.text(merge_line_text()).to_string()
        }
    }
}

/// What a story's JSON gives the pill, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MergingPillProps {
    pub rows: Vec<MergingRow>,
    /// The branch they go into, where it isn't the repository's default.
    pub branch: Option<SharedString>,
    /// Opened into its card. Whoever holds what else opens on the composer's edge drives it.
    pub open: Option<bool>,
    pub default_open: bool,
    /// All in: it goes, back to `--scale-pop` as it fades.
    pub leaving: bool,
}

/// A reason or a wait as a sentence: its first letter up.
fn sentence(said: &str) -> String {
    let mut chars = said.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// How much room the card's rows get: between the card's foot and the top of what it floats over, less what is kept
/// clear over it, its head and its foot, and never less than a row.
pub fn rows_room(card_bottom: f32, over_top: f32, head: f32) -> f32 {
    (card_bottom - over_top - ROOM_ABOVE - head - CARD_FOOT).max(ONE_ROW)
}

/// Which tokens had no room on the line, for a set of rows, read once from the frame that laid them all out.
#[derive(Clone, Default)]
struct Cut {
    /// What the rows were when it was read.
    rows: Vec<(SharedString, MergeLineState)>,
    measured: bool,
    /// The frames it was laid out whole before it was read: the first lays the edge out before its width is
    /// known to what is sized by it (`40cqi`), so the second is the one read.
    laid: u8,
    cut: Vec<bool>,
    /// Some had no room, so "…" takes some of its own: they are laid out whole again beside it, and cut by that, as the
    /// web's cuts them again with it there.
    beside_more: bool,
}

type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnUrl = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// The merges on their way into a branch ([module docs](self)).
#[derive(IntoElement)]
pub struct MergingPill {
    id: ElementId,
    props: MergingPillProps,
    on_open_change: Option<OnOpenChange>,
    on_open_url: Option<OnUrl>,
    forced: Forced,
}

impl MergingPill {
    pub fn new(id: impl Into<ElementId>, props: MergingPillProps) -> MergingPill {
        MergingPill {
            id: id.into(),
            props,
            on_open_change: None,
            on_open_url: None,
            forced: forced::take(Kind::new("button")),
        }
    }

    /// Asks to open or fold it, as the person presses it or Escape folds it.
    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> MergingPill {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// Opens where a pull request is. Without it, the system opens it.
    pub fn on_open_url(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> MergingPill {
        self.on_open_url = Some(Rc::new(on));
        self
    }
}

/// The mark before each: a check for what merged, a live dot while it runs, a ring for what waits its turn, a fainter
/// one for what isn't in line yet, a cross for what came back.
fn mark(row: &MergingRow, id: &ElementId, part: &str) -> El {
    match row.state {
        MergeLineState::Merged => El::new()
            .tag("svg")
            .styling(Icon::new(IconName::Check).size(11.)),
        MergeLineState::Checks | MergeLineState::Merging => El::new()
            .element(LiveDot::new((id.clone(), format!("dot-{part}-{}", row.key))).ping(true)),
        MergeLineState::SentBack | MergeLineState::Conflict => El::new()
            .tag("svg")
            .styling(Icon::new(IconName::Close).size(11.)),
        MergeLineState::Waiting | MergeLineState::Queued => {
            el(&STYLES, if row.later() { "ring faint" } else { "ring" })
                .tag("span")
                .attr("aria-hidden", "true")
        }
    }
}

impl RenderOnce for MergingPill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.merging_pill;
        let id = self.id.clone();
        let MergingPillProps {
            rows,
            branch,
            open: given,
            default_open,
            leaving,
        } = self.props.clone();
        let kept = window.use_keyed_state((id.clone(), "open"), cx, move |_, _| default_open);
        let open = given.unwrap_or(*kept.read(cx));
        // Focus follows what was pressed into what it became.
        let handed = window.use_keyed_state((id.clone(), "handed"), cx, |_, _| false);
        let on_change = self.on_open_change.clone();
        let controlled = given.is_some();
        let toggle = {
            let (kept, handed) = (kept.clone(), handed.clone());
            Rc::new(move |next: bool, window: &mut Window, cx: &mut App| {
                handed.update(cx, |handed, _| *handed = true);
                if !controlled {
                    kept.update(cx, |kept, _| *kept = next);
                }
                if let Some(on) = &on_change {
                    on(next, window, cx);
                }
                window.refresh();
            })
        };

        if rows.is_empty() {
            return div().into_any_element();
        }
        let name = if branch.is_none() { t.merging } else { t.into };
        let named: String = match &branch {
            None => name.to_string(),
            Some(branch) => t.into_branch(name, branch),
        };
        let pill_id: ElementId = (id.clone(), "pill").into();
        let head_id: ElementId = (id.clone(), "head").into();
        let (pill_focus, head_focus): (FocusHandle, FocusHandle) = (
            focus_handle(&pill_id, window, cx),
            focus_handle(&head_id, window, cx),
        );
        if *handed.read(cx) {
            handed.update(cx, |handed, _| *handed = false);
            (if open { &head_focus } else { &pill_focus }).focus(window, cx);
        }
        // Its pieces' names on the edge, its own, so two pills' never meet in a morph.
        let own = format!("{:?}", id);
        let edge = edge_morph(
            (id.clone(), "edge"),
            if open { "open" } else { "folded" },
            window,
            cx,
        );
        let read = window.use_keyed_state((id.clone(), "surface"), cx, |_, _| Read::default());
        let turned = read.update(cx, |read, _| {
            read.open.replace(open).is_some_and(|was| was != open)
        });
        let named_branch = branch.clone();
        let name_words = |tag_class: &'static str| {
            let mut words = el(&STYLES, tag_class)
                .tag("span")
                .attr("data-m", format!("{own}name"))
                .text(name);
            if let Some(branch) = &named_branch {
                words = words.child(el(&STYLES, "mono").tag("span").text(format!(" {branch}")));
            }
            piece(
                words,
                &edge,
                &id,
                format!("{own}name"),
                false,
                if open { CARD_FONT } else { PILL_FONT },
                Some(("name", open)),
            )
        };
        let surface = || {
            reshaping(
                el(&STYLES, "surface")
                    .tag("span")
                    .attr("aria-hidden", "true"),
                &edge,
                &id,
                own.clone(),
                read.clone(),
                turned,
                open,
            )
        };

        if !open {
            return self.pill(
                rows,
                branch,
                leaving,
                named,
                name_words("name"),
                surface(),
                edge.clone(),
                pill_id,
                pill_focus,
                toggle,
                window,
                cx,
            );
        }

        // Opened, it grows up from the composer's edge: its rows take only the room between there and the top of the
        // window, so its head stays in view however tall the composer grows.
        let room = window.use_keyed_state((id.clone(), "room"), cx, |_, _| None::<f32>);
        let list_id = format!("{:?}-list", id);
        let escape = toggle.clone();
        let (head_press, head_pointer) = {
            let toggle = toggle.clone();
            Pressable {
                focus: Some(head_focus),
                expanded: Some(true),
                on_click: Some(Rc::new(move |_, window, cx| toggle(false, window, cx))),
                ..Pressable::new(
                    head_id.clone(),
                    match &branch {
                        Some(branch) => format!("{name} {branch}").into(),
                        None => name.into(),
                    },
                    self.forced,
                )
            }
            .build(window, cx)
        };
        let head = el(&STYLES, "head")
            .tag("button")
            .attr("type", "button")
            .attr("aria-expanded", "true")
            .attr("aria-controls", list_id.clone())
            .id(head_id)
            .pointer(head_pointer)
            .on(head_press)
            .finish(|button| button.observe().into_any_element())
            .child(name_words("name"))
            .child(fresh(
                el(&STYLES, "fold")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::ChevronD).size(12.)),
                    ),
                &edge,
                &id,
                format!("{own}fold"),
                "fold",
            ));

        let on_url = self.on_open_url.clone();
        let items = rows.iter().map(|row| {
            let note = if row.trouble() {
                row.reason.clone()
            } else {
                row.once.clone()
            };
            let drawn = |link: bool| {
                let mut parts = vec![
                    piece(
                        el(&STYLES, "rowMark")
                            .tag("span")
                            .child(mark(row, &id, "row")),
                        &edge,
                        &id,
                        format!("{own}mark-{}", row.key),
                        true,
                        CARD_FONT,
                        Some(("rowMark", true)),
                    ),
                    el(&STYLES, "rowName").tag("span").child(piece(
                        El::new()
                            .class(&STYLES, "number")
                            .when(row.url.is_none(), |e| e.class(&STYLES, "unnumbered"))
                            .tag("span")
                            .text(row.label.clone()),
                        &edge,
                        &id,
                        format!("{own}label-{}", row.key),
                        false,
                        CARD_FONT,
                        Some(("number", true)),
                    )),
                ];
                if !row.title.is_empty() {
                    let name = parts.remove(1);
                    parts.insert(
                        1,
                        name.child(fresh(
                            el(&STYLES, "title").tag("span").text(row.title.clone()),
                            &edge,
                            &id,
                            format!("{own}title-{}", row.key),
                            "title",
                        )),
                    );
                }
                parts.push(fresh(
                    el(&STYLES, "state").tag("span").text(row.said()),
                    &edge,
                    &id,
                    format!("{own}state-{}", row.key),
                    "state",
                ));
                if let Some(note) = note.as_ref().filter(|note| !note.is_empty()) {
                    parts.push(fresh(
                        el(&STYLES, "note").tag("span").text(sentence(note)),
                        &edge,
                        &id,
                        format!("{own}note-{}", row.key),
                        "note",
                    ));
                }
                let _ = link;
                parts
            };
            let tone = row.tone();
            let row_id: ElementId = (id.clone(), format!("row-{}", row.key)).into();
            let body = match row.url.as_ref().and_then(|url| safe_href(url)) {
                None => el(&STYLES, "row").tag("div").children(drawn(false)),
                Some(href) => {
                    let focus = focus_handle(&row_id, window, cx);
                    let pointer = Pointer::read(&row_id, &focus, Forced::default(), window, cx);
                    let name = format!(
                        "{} {} {} {}",
                        row.label,
                        row.title,
                        row.said(),
                        note.as_ref().map(|note| sentence(note)).unwrap_or_default()
                    );
                    let open = {
                        let (href, on_url) = (href.clone(), on_url.clone());
                        move |window: &mut Window, cx: &mut App| match &on_url {
                            Some(on) => on(&href, window, cx),
                            None => althar_kit::links::open(&href, cx),
                        }
                    };
                    let root = Pointer::track(
                        &row_id,
                        div()
                            .id(row_id.clone())
                            .role(Role::Link)
                            .aria_label(SharedString::from(
                                format!("{} {}", name.trim(), t_new_tab())
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" "),
                            ))
                            .aria_description(SharedString::from(format!(
                                "{} {}",
                                row.label, row.title
                            )))
                            .cursor_pointer()
                            .track_focus(&focus.tab_stop(true))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(move |_, window, cx| open(window, cx)),
                        window,
                        cx,
                    );
                    el(&STYLES, "row link")
                        .tag("a")
                        .attr("href", href.clone())
                        .attr("target", "_blank")
                        .attr("title", format!("{} {}", row.label, row.title))
                        .id(row_id.clone())
                        .pointer(pointer)
                        .on(root)
                        .finish(|link| link.observe().into_any_element())
                        .children(drawn(true))
                        .element(VisuallyHidden::new(format!(" {}", t_new_tab())))
                }
            };
            let mut item = El::new()
                .tag("li")
                .on(div()
                    .id((id.clone(), format!("item-{}", row.key)))
                    .role(Role::ListItem))
                .observed();
            if let Some(tone) = tone {
                item = item.class(&STYLES, tone);
            }
            item.child(body)
        });
        let list = el(&STYLES, "rows")
            .tag("ol")
            .attr("id", list_id)
            .on(div().id((id.clone(), "ol")).role(Role::List))
            .observed()
            .children(items);

        let shown = room.read(cx).unwrap_or(f32::NAN);
        let measure = {
            let room = room.clone();
            canvas(
                move |bounds: Bounds<Pixels>, window, cx| {
                    // Over the top of the window: the web's host is the conversation it floats over.
                    let next = rows_room(f32::from(bounds.bottom()), 0., HEAD);
                    if room.read(cx).is_none_or(|was| (was - next).abs() > 0.5) {
                        room.update(cx, |room, _| *room = Some(next));
                        window.refresh_before_shown();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        let card = el(&STYLES, "card")
            .when(leaving, |e| e.class(&STYLES, "going"))
            .tag("section")
            .attr("aria-label", named.clone())
            .when(!shown.is_nan(), |e| {
                e.style("--rows-room", format!("{shown}px"))
            })
            .on(div()
                .id(id.clone())
                .role(Role::Region)
                .aria_label(SharedString::from(named))
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                        cx.stop_propagation();
                        escape(false, window, cx);
                    }
                }))
            .observed()
            .child(surface())
            .child(head)
            .child(list)
            .element(measure);
        // Folded back, a still copy of it fades where it was, what moved on into the pill hidden in it.
        let still = move |here: &HashSet<SharedString>, _: &mut Window, _: &mut App| {
            still_card(&id, &rows, branch.as_ref(), leaving, shown, here)
        };
        edge.scope(edge.ghost("card", still, card))
            .into_any_element()
    }
}

/// Read after a link that opens a new tab.
fn t_new_tab() -> &'static str {
    merge_line_text().new_tab
}

/// An address a link may open: one that names a scheme the web kit's `safeHref` lets through (`http`, `https`,
/// `mailto`), or a path.
fn safe_href(url: &str) -> Option<String> {
    let lower = url.trim().to_ascii_lowercase();
    let scheme = lower.split_once(':').map(|(scheme, _)| scheme);
    match scheme {
        Some("http" | "https" | "mailto") | None => Some(url.trim().to_string()),
        Some(_) => None,
    }
}

impl MergingPill {
    /// The folded pill.
    #[allow(clippy::too_many_arguments)]
    fn pill(
        self,
        rows: Vec<MergingRow>,
        branch: Option<SharedString>,
        leaving: bool,
        named: String,
        name: El,
        surface: El,
        edge: Edge,
        pill_id: ElementId,
        focus: FocusHandle,
        toggle: OnOpenChange,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui_kit::AnyElement {
        let t = &words().kit.composer.merging_pill;
        let id = self.id.clone();
        let own = format!("{:?}", id);
        let parts: Vec<String> = rows
            .iter()
            .map(|row| t.row(&row.label, &row.said()))
            .collect();
        let heard: Vec<&str> = parts.iter().map(String::as_str).collect();
        let label = t.folded(&named, &heard);
        let (root, pointer) = Pressable {
            focus: Some(focus),
            expanded: Some(false),
            on_click: Some(Rc::new(move |_, window, cx| toggle(true, window, cx))),
            ..Pressable::new(pill_id.clone(), label.into(), self.forced)
        }
        .build(window, cx);

        // Which tokens had no room on the line: read once from the frame that laid them all out.
        let keys: Vec<(SharedString, MergeLineState)> = rows
            .iter()
            .map(|row| (row.key.clone(), row.state))
            .collect();
        let cut = window.use_keyed_state((id.clone(), "cut"), cx, |_, _| Cut::default());
        if cut.read(cx).rows != keys {
            cut.update(cx, |cut, _| {
                *cut = Cut {
                    rows: keys,
                    measured: false,
                    laid: 0,
                    cut: vec![false; rows.len()],
                    beside_more: false,
                }
            });
        }
        let now = cut.read(cx).clone();
        let tops: Rc<RefCell<Vec<Option<f32>>>> = Rc::new(RefCell::new(vec![None; rows.len()]));
        let cutting = now.beside_more || now.cut.iter().any(|cut| *cut);

        let tokens = el(&STYLES, "tokens")
            .tag("span")
            .when(cutting, |e| e.attr("data-cutting", ""))
            .children(rows.iter().enumerate().map(|(at, row)| {
                let record = tops.clone();
                let measure = canvas(
                    move |bounds: Bounds<Pixels>, _, _| {
                        record.borrow_mut()[at] = Some(f32::from(bounds.origin.y))
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full();
                let cut_now = now.cut.get(at).copied().unwrap_or(false);
                let mut token = El::new().class(&STYLES, "token");
                if let Some(tone) = row.tone() {
                    token = token.class(&STYLES, tone);
                }
                if row.later() {
                    token = token.class(&STYLES, "later");
                }
                token
                    .tag("span")
                    .when(now.cut.get(at).copied().unwrap_or(false), |e| {
                        e.attr("data-cut", "")
                    })
                    .attr(
                        "title",
                        if row.title.is_empty() {
                            row.label.to_string()
                        } else {
                            format!("{} {}", row.label, row.title)
                        },
                    )
                    .child({
                        let mark = el(&STYLES, "mark")
                            .tag("span")
                            .child(mark(row, &id, "pill"));
                        // One with no room isn't shown: it has nowhere to glide from.
                        match cut_now {
                            true => mark,
                            false => piece(
                                mark,
                                &edge,
                                &id,
                                format!("{own}mark-{}", row.key),
                                true,
                                PILL_FONT,
                                None,
                            ),
                        }
                    })
                    .child({
                        let label = el(&STYLES, "label").tag("span").text(row.label.clone());
                        match cut_now {
                            true => label,
                            false => piece(
                                label,
                                &edge,
                                &id,
                                format!("{own}label-{}", row.key),
                                false,
                                PILL_FONT,
                                Some(("label", false)),
                            ),
                        }
                    })
                    .element(measure)
            }))
            .element({
                let (cut, tops, count) = (cut.clone(), tops.clone(), rows.len());
                canvas(
                    move |_, window, cx| {
                        if cut.read(cx).measured {
                            return;
                        }
                        let tops = tops.borrow();
                        if tops.iter().filter(|top| top.is_some()).count() < count {
                            return;
                        }
                        if cut.read(cx).laid == 0 {
                            cut.update(cx, |cut, _| cut.laid = 1);
                            window.refresh_before_shown();
                            return;
                        }
                        let first = tops[0].unwrap_or(0.);
                        let wrapped: Vec<bool> = tops
                            .iter()
                            .map(|top| top.is_some_and(|top| top > first + 0.5))
                            .collect();
                        cut.update(cx, |cut, _| {
                            if !cut.beside_more && wrapped.contains(&true) {
                                (cut.beside_more, cut.laid) = (true, 1);
                                return;
                            }
                            cut.measured = true;
                            cut.cut = wrapped;
                        });
                        window.refresh_before_shown();
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size(px(0.))
            });

        let pill = el(&STYLES, "pill")
            .when(leaving, |e| e.class(&STYLES, "going"))
            .tag("button")
            .attr("type", "button")
            .attr("aria-expanded", "false")
            .id(pill_id)
            .pointer(pointer)
            .on(root)
            .finish(|button| button.observe().into_any_element())
            .child(surface)
            .child(name)
            .child(tokens)
            .child(
                el(&STYLES, "more")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text("…"),
            );
        // Once it opens, a still copy of it fades where it was, what moved on into the card hidden in it.
        let still = {
            let (id, cut, branch) = (id.clone(), now.cut.clone(), branch.clone());
            move |here: &HashSet<SharedString>, _: &mut Window, _: &mut App| {
                still_pill(&id, &rows, &cut, branch.as_ref(), leaving, here)
            }
        };
        edge.scope(edge.ghost("pill", still, pill))
            .into_any_element()
    }
}

/// The card as it stood, still: nothing of it takes a press, and what is `here` on the edge yet is hidden.
fn still_card(
    id: &ElementId,
    rows: &[MergingRow],
    branch: Option<&SharedString>,
    leaving: bool,
    room: f32,
    here: &HashSet<SharedString>,
) -> AnyElement {
    let t = &words().kit.composer.merging_pill;
    let own = format!("{:?}", id);
    let hidden = |el: El, key: String| match here.contains(key.as_str()) {
        true => el.style("visibility", "hidden"),
        false => el,
    };
    let mut name =
        el(&STYLES, "name")
            .tag("span")
            .text(if branch.is_none() { t.merging } else { t.into });
    if let Some(branch) = branch {
        name = name.child(el(&STYLES, "mono").tag("span").text(format!(" {branch}")));
    }
    let head = el(&STYLES, "head")
        .tag("button")
        .attr("type", "button")
        .child(hidden(name, format!("{own}name")))
        .child(
            el(&STYLES, "fold").tag("span").child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::ChevronD).size(12.)),
            ),
        );
    let items = rows.iter().map(|row| {
        let link = row.url.as_ref().is_some_and(|url| safe_href(url).is_some());
        let note = if row.trouble() {
            &row.reason
        } else {
            &row.once
        };
        let body = el(&STYLES, if link { "row link" } else { "row" })
            .tag(if link { "a" } else { "div" })
            .child(hidden(
                el(&STYLES, "rowMark")
                    .tag("span")
                    .child(mark(row, id, "still-row")),
                format!("{own}mark-{}", row.key),
            ))
            .child(
                el(&STYLES, "rowName")
                    .tag("span")
                    .child(hidden(
                        El::new()
                            .class(&STYLES, "number")
                            .when(row.url.is_none(), |e| e.class(&STYLES, "unnumbered"))
                            .tag("span")
                            .text(row.label.clone()),
                        format!("{own}label-{}", row.key),
                    ))
                    .when(!row.title.is_empty(), |e| {
                        e.child(el(&STYLES, "title").tag("span").text(row.title.clone()))
                    }),
            )
            .child(el(&STYLES, "state").tag("span").text(row.said()))
            .when_some(note.as_ref().filter(|note| !note.is_empty()), |e, note| {
                e.child(el(&STYLES, "note").tag("span").text(sentence(note)))
            });
        let mut item = El::new().tag("li");
        if let Some(tone) = row.tone() {
            item = item.class(&STYLES, tone);
        }
        item.child(body)
    });
    el(&STYLES, "card")
        .when(leaving, |e| e.class(&STYLES, "going"))
        .tag("section")
        .when(!room.is_nan(), |e| {
            e.style("--rows-room", format!("{room}px"))
        })
        .on(div().id((id.clone(), "still-card")))
        .finish(|card| card.part("card").into_any_element())
        .child(hidden(
            el(&STYLES, "surface")
                .tag("span")
                .attr("aria-hidden", "true"),
            own.clone(),
        ))
        .child(head)
        .child(el(&STYLES, "rows").tag("ol").children(items))
        .into_any_element()
}

/// The folded pill as it stood, still: nothing of it takes a press, and what is `here` on the edge yet is hidden.
fn still_pill(
    id: &ElementId,
    rows: &[MergingRow],
    cut: &[bool],
    branch: Option<&SharedString>,
    leaving: bool,
    here: &HashSet<SharedString>,
) -> AnyElement {
    let t = &words().kit.composer.merging_pill;
    let own = format!("{:?}", id);
    let hidden = |el: El, key: String| match here.contains(key.as_str()) {
        true => el.style("visibility", "hidden"),
        false => el,
    };
    let mut name =
        el(&STYLES, "name")
            .tag("span")
            .text(if branch.is_none() { t.merging } else { t.into });
    if let Some(branch) = branch {
        name = name.child(el(&STYLES, "mono").tag("span").text(format!(" {branch}")));
    }
    let cutting = cut.iter().any(|cut| *cut);
    let tokens = el(&STYLES, "tokens")
        .tag("span")
        .when(cutting, |e| e.attr("data-cutting", ""))
        .children(rows.iter().enumerate().map(|(at, row)| {
            let mut token = El::new().class(&STYLES, "token");
            if let Some(tone) = row.tone() {
                token = token.class(&STYLES, tone);
            }
            if row.later() {
                token = token.class(&STYLES, "later");
            }
            token
                .tag("span")
                .when(cut.get(at).copied().unwrap_or(false), |e| {
                    e.attr("data-cut", "")
                })
                .child(hidden(
                    el(&STYLES, "mark")
                        .tag("span")
                        .child(mark(row, id, "still")),
                    format!("{own}mark-{}", row.key),
                ))
                .child(hidden(
                    el(&STYLES, "label").tag("span").text(row.label.clone()),
                    format!("{own}label-{}", row.key),
                ))
        }));
    el(&STYLES, "pill")
        .when(leaving, |e| e.class(&STYLES, "going"))
        .tag("button")
        .attr("type", "button")
        .on(div().id((id.clone(), "still")))
        .finish(|button| button.part("pill").into_any_element())
        .child(hidden(
            el(&STYLES, "surface")
                .tag("span")
                .attr("aria-hidden", "true"),
            own.clone(),
        ))
        .child(hidden(name, format!("{own}name")))
        .child(tokens)
        .child(
            el(&STYLES, "more")
                .tag("span")
                .attr("aria-hidden", "true")
                .text("…"),
        )
        .into_any_element()
}

/// Why one came back, for the composer's notice line while its pill is folded: the first sent back or in conflict, or
/// nothing.
#[derive(IntoElement)]
pub struct MergingBack {
    rows: Vec<MergingRow>,
}

impl MergingBack {
    pub fn new(rows: Vec<MergingRow>) -> MergingBack {
        MergingBack { rows }
    }
}

impl RenderOnce for MergingBack {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.merging_pill;
        let back = self.rows.iter().find(|row| {
            row.trouble() && row.reason.as_ref().is_some_and(|reason| !reason.is_empty())
        });
        let Some((back, reason)) = back.and_then(|back| Some((back, back.reason.clone()?))) else {
            return div().into_any_element();
        };
        let line = t.back_line(
            &back.label,
            &if back.state == MergeLineState::SentBack {
                t.sent_back.to_string()
            } else {
                t.stood_at(back.state.text(merge_line_text()))
            },
        );
        let said = format!(" {}", sentence(&reason));
        let drawn = move || {
            el(&STYLES, "backLine")
                .child(el(&STYLES, "backWho").tag("span").text(line.clone()))
                .text(said.clone())
        };
        // As the pill opens it goes from a still copy of the notice; as it folds, it fades back in.
        if let Some(left) = provided::<NoticeLeft>() {
            let drawn = drawn.clone();
            left.leave(move || drawn().into_any_element());
        }
        match edge_around(cx) {
            Some(edge) => drawn()
                .on(div().id("merging-back"))
                .finish(move |line| edge.fresh("merging-back", line))
                .into_any_element(),
            None => drawn().into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/composer/MergingPill/MergingPill.test.tsx`.

    use std::cell::{Cell, RefCell};

    use gpui_kit::accesskit::Role;

    use super::*;
    use crate::harness::{app, classed, click, frame, keys, lines, open, with_role, words_of};

    const PULL: &str = "https://github.com/kestrel/api/pull/";

    fn rows() -> Vec<MergingRow> {
        serde_json::from_value(serde_json::json!([
            {"key": "1", "label": "#1224", "title": "Plan card offers Runs on", "url": format!("{PULL}1224"), "state": "merged"},
            {"key": "2", "label": "#1226", "title": "Keep for later shelves a task", "url": format!("{PULL}1226"),
             "state": "sent_back", "reason": "its checks failed. Its lead is on it."},
            {"key": "3", "label": "Workers readiness", "title": "", "url": null, "state": "waiting",
             "once": "once its checks pass"}
        ]))
        .unwrap()
    }

    fn props(rows: Vec<MergingRow>) -> MergingPillProps {
        MergingPillProps {
            rows,
            ..MergingPillProps::default()
        }
    }

    fn button_named(
        name: &str,
        cx: &mut gpui_kit::VisualTestContext,
    ) -> Option<althar_kit::observe::Node> {
        with_role(Role::Button, cx).into_iter().find(|node| {
            node.node
                .label()
                .is_some_and(|label| label.starts_with(name))
        })
    }

    #[test]
    fn reads_as_one_line_what_it_is_then_each_with_where_it_stands() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            MergingPill::new("pill", props(rows())).into_any_element()
        });
        let pill = button_named("Merging:", cx).expect("the pill");
        assert_eq!(
            pill.node.label(),
            Some("Merging: #1224 merged, #1226 sent back, Workers readiness not in line yet")
        );
        assert_eq!(pill.node.is_expanded(), Some(false));
        assert!(with_role(Role::List, cx).is_empty());
    }

    #[test]
    fn opens_into_a_row_for_each_and_folds_back_by_its_head() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            MergingPill::new("pill", props(rows())).into_any_element()
        });
        click(button_named("Merging:", cx).unwrap().bounds.center(), cx);
        let card = with_role(Role::Region, cx);
        assert_eq!(card.len(), 1);
        assert_eq!(card[0].node.label(), Some("Merging"));
        let items = with_role(Role::ListItem, cx);
        let said: Vec<String> = items.iter().map(|item| words_of(item, cx)).collect();
        assert!(
            said[0].contains("#1224Plan card offers Runs onMerged"),
            "{said:?}"
        );
        assert!(
            said[1].contains(
                "#1226Keep for later shelves a taskSent backIts checks failed. Its lead is on it."
            ),
            "{said:?}"
        );
        assert_eq!(
            said[2],
            "Workers readinessNot in line yetOnce its checks pass"
        );
        // A pull request opens where it is; what has none yet is no link.
        assert_eq!(with_role(Role::Link, cx).len(), 2);
        let head = button_named("Merging", cx).expect("the head");
        click(head.bounds.center(), cx);
        assert!(with_role(Role::Region, cx).is_empty());
        assert!(button_named("Merging:", cx).is_some());
    }

    #[test]
    fn a_pull_request_opens_where_it_is() {
        let mut app = app();
        let heard: Rc<RefCell<Vec<String>>> = Rc::default();
        let cx = open(&mut app, {
            let heard = heard.clone();
            move |_, _| {
                let heard = heard.clone();
                MergingPill::new(
                    "pill",
                    MergingPillProps {
                        default_open: true,
                        ..props(rows())
                    },
                )
                .on_open_url(move |url, _, _| heard.borrow_mut().push(url.to_string()))
                .into_any_element()
            }
        });
        let link = with_role(Role::Link, cx).remove(0);
        click(link.bounds.center(), cx);
        assert_eq!(*heard.borrow(), [format!("{PULL}1224")]);
    }

    #[test]
    fn folds_back_on_escape() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            MergingPill::new(
                "pill",
                MergingPillProps {
                    default_open: true,
                    ..props(rows())
                },
            )
            .into_any_element()
        });
        assert_eq!(with_role(Role::Region, cx).len(), 1);
        // Focus is in it once it has been pressed open.
        let head = button_named("Merging", cx).unwrap();
        click(head.bounds.center(), cx);
        click(button_named("Merging:", cx).unwrap().bounds.center(), cx);
        keys("escape", cx);
        assert!(with_role(Role::Region, cx).is_empty());
    }

    #[test]
    fn is_driven_by_whoever_holds_what_else_opens_on_the_edge() {
        let mut app = app();
        let heard: Rc<RefCell<Vec<bool>>> = Rc::default();
        let cx = open(&mut app, {
            let heard = heard.clone();
            move |_, _| {
                let heard = heard.clone();
                MergingPill::new(
                    "pill",
                    MergingPillProps {
                        open: Some(false),
                        ..props(rows())
                    },
                )
                .on_open_change(move |open, _, _| heard.borrow_mut().push(open))
                .into_any_element()
            }
        });
        click(button_named("Merging:", cx).unwrap().bounds.center(), cx);
        assert_eq!(heard.borrow().last(), Some(&true));
        // Driven, it stays as it is given until it is given otherwise.
        assert!(with_role(Role::Region, cx).is_empty());
    }

    #[test]
    fn opens_as_its_holder_says_and_folds_as_something_else_opens_there() {
        // The edge as the app holds it: what is open there, outside the pill, and a button for something else on it.
        let mut app = app();
        let held: Rc<Cell<bool>> = Rc::default();
        let heard: Rc<RefCell<Vec<bool>>> = Rc::default();
        let cx =
            open(&mut app, {
                let (held, heard) = (held.clone(), heard.clone());
                move |_, _| {
                    let (shut, held, heard) = (held.clone(), held.clone(), heard.clone());
                    div()
                        .child(div().id("runs").w(px(60.)).h(px(20.)).on_click(
                            move |_, window, _| {
                                shut.set(false);
                                window.refresh();
                            },
                        ))
                        .child(
                            MergingPill::new(
                                "pill",
                                MergingPillProps {
                                    open: Some(held.get()),
                                    ..props(rows())
                                },
                            )
                            .on_open_change(move |open, _, _| {
                                heard.borrow_mut().push(open);
                                held.set(open);
                            }),
                        )
                        .into_any_element()
                }
            });
        click(button_named("Merging:", cx).unwrap().bounds.center(), cx);
        assert_eq!(heard.borrow().last(), Some(&true));
        assert_eq!(with_role(Role::Region, cx).len(), 1);
        // Something else opening there folds it.
        click(crate::harness::inside(30., 10.), cx);
        assert!(with_role(Role::Region, cx).is_empty());
    }

    #[test]
    fn names_the_branch_where_it_isnt_the_default() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            MergingPill::new(
                "pill",
                MergingPillProps {
                    branch: Some("release/0.10".into()),
                    ..props(rows()[..1].to_vec())
                },
            )
            .into_any_element()
        });
        let pill = button_named("Merging into release/0.10:", cx);
        assert!(
            pill.is_some(),
            "{:?}",
            with_role(Role::Button, cx)
                .iter()
                .map(|b| b.node.label())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn draws_nothing_with_nothing_on_its_way() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            MergingPill::new("pill", props(Vec::new())).into_any_element()
        });
        assert!(with_role(Role::Button, cx).is_empty());
        assert!(lines(cx).is_empty());
    }

    #[test]
    fn says_each_state_its_own_way_a_kept_merge_with_a_pull_request_among_those_not_in_line_yet() {
        let row = |key: &str, state: &str, title: &str, extra: serde_json::Value| -> MergingRow {
            let mut value = serde_json::json!({
                "key": key, "label": format!("#{key}"), "title": title,
                "url": format!("{PULL}{key}"), "state": state,
            });
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            serde_json::from_value(value).unwrap()
        };
        let rows = vec![
            row("1", "checks", "A", serde_json::json!({})),
            row("2", "queued", "B", serde_json::json!({})),
            row(
                "3",
                "conflict",
                "C",
                serde_json::json!({"reason": "it conflicts with main"}),
            ),
            row(
                "4",
                "waiting",
                "",
                serde_json::json!({"once": "once it’s reviewed"}),
            ),
            row("5", "waiting", "E", serde_json::json!({})),
        ];
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            MergingPill::new(
                "pill",
                MergingPillProps {
                    default_open: true,
                    ..props(rows.clone())
                },
            )
            .into_any_element()
        });
        let items = with_role(Role::ListItem, cx);
        let said: Vec<String> = items.iter().map(|item| words_of(item, cx)).collect();
        assert!(said[0].contains("#1AChecks running"), "{said:?}");
        assert!(said[1].contains("#2BIn the queue"), "{said:?}");
        assert!(
            said[2].contains("#3CConflictIt conflicts with main"),
            "{said:?}"
        );
        assert!(
            said[3].contains("#4Not in line yetOnce it’s reviewed"),
            "{said:?}"
        );
        assert!(said[4].contains("#5EWaiting"), "{said:?}");
    }

    #[test]
    fn keeps_each_pills_pieces_its_own() {
        // Two pills on one edge name their pieces by their own ids, so one's never meet the other's.
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .child(MergingPill::new("one", props(rows()[..1].to_vec())))
                .child(MergingPill::new(
                    "two",
                    MergingPillProps {
                        branch: Some("release/0.10".into()),
                        ..props(rows()[..1].to_vec())
                    },
                ))
                .into_any_element()
        });
        let buttons = with_role(Role::Button, cx);
        assert_eq!(buttons.len(), 2);
        assert_ne!(buttons[0].path.last(), buttons[1].path.last());
    }

    #[test]
    fn gives_its_rows_only_the_room_between_its_foot_and_the_top_at_least_a_row() {
        // Its foot at 500, the top at 100: less 12 over it, its head's 34 and its foot's 4.
        assert_eq!(rows_room(500., 100., 34.), 350.);
        // A composer grown nearly to the top: one row, which scrolls to the rest.
        assert_eq!(rows_room(130., 100., 34.), 30.);
    }

    #[test]
    fn goes_folded_or_open_once_all_are_in() {
        let going = |cx: &mut gpui_kit::VisualTestContext, class: &str| {
            classed(class, cx)
                .iter()
                .any(|one| one.classes.iter().any(|name| name.as_ref() == "going"))
        };
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            MergingPill::new(
                "pill",
                MergingPillProps {
                    leaving: true,
                    ..props(rows())
                },
            )
            .into_any_element()
        });
        frame(cx);
        assert!(button_named("Merging:", cx).is_some());
        assert!(going(cx, "pill"));
        let mut app = crate::harness::app();
        let cx = open(&mut app, move |_, _| {
            MergingPill::new(
                "pill",
                MergingPillProps {
                    leaving: true,
                    default_open: true,
                    ..props(rows())
                },
            )
            .into_any_element()
        });
        assert_eq!(with_role(Role::Region, cx).len(), 1);
        assert!(going(cx, "card"));
    }

    #[test]
    fn leaves_an_escape_another_already_took_and_keeps_its_shape_through_a_press_that_changes_nothing()
     {
        let mut app = app();
        let heard: Rc<RefCell<Vec<bool>>> = Rc::default();
        let cx = open(&mut app, {
            let heard = heard.clone();
            move |_, _| {
                let heard = heard.clone();
                // Whoever holds it takes Escape first, and keeps it open whatever it is asked.
                div()
                    .capture_key_down(|event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            cx.stop_propagation();
                        }
                    })
                    .child(
                        MergingPill::new(
                            "pill",
                            MergingPillProps {
                                open: Some(true),
                                ..props(rows())
                            },
                        )
                        .on_open_change(move |open, _, _| heard.borrow_mut().push(open)),
                    )
                    .into_any_element()
            }
        });
        // Focus in the card, on its head.
        cx.update(|window, cx| window.focus_next(cx));
        frame(cx);
        keys("escape", cx);
        assert!(heard.borrow().is_empty(), "{:?}", heard.borrow());
        assert_eq!(with_role(Role::Region, cx).len(), 1);
        keys("enter", cx);
        assert_eq!(*heard.borrow(), [false]);
        assert_eq!(with_role(Role::Region, cx).len(), 1);
    }

    #[test]
    fn keeps_its_tokens_to_one_line_marking_those_with_no_room_and_says_there_are_more() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                // Room for the name and two of the three.
                .w(px(230.))
                .child(MergingPill::new("pill", props(rows())))
                .into_any_element()
        });
        // Which had no room is read from the frame that laid them all out, and holds from the next.
        frame(cx);
        frame(cx);
        // Those marked `data-cut` aren't drawn (`.tokens > [data-cut]`): the last of three here.
        let drawn: Vec<String> = crate::harness::with_attr("title", cx)
            .iter()
            .flat_map(|token| token.attrs.iter())
            .filter(|(name, _)| name.as_ref() == "title")
            .map(|(_, title)| title.to_string())
            .collect();
        assert_eq!(
            drawn,
            [
                "#1224 Plan card offers Runs on",
                "#1226 Keep for later shelves a task"
            ]
        );
        let tokens = classed("tokens", cx);
        assert!(
            tokens[0]
                .attrs
                .iter()
                .any(|(name, _)| name.as_ref() == "data-cutting")
        );
        assert_eq!(lines(cx), ["Merging", "#1224", "#1226", "…"]);
        // With room for all of them, none is marked and nothing says there are more.
        let mut app = crate::harness::app();
        let cx = open(&mut app, |_, _| {
            MergingPill::new("pill", props(rows())).into_any_element()
        });
        frame(cx);
        frame(cx);
        assert_eq!(crate::harness::with_attr("title", cx).len(), 3);
        assert!(crate::harness::with_attr("data-cutting", cx).is_empty());
        assert!(!lines(cx).iter().any(|line| line == "…"));
    }

    #[test]
    fn says_why_the_first_one_came_back_and_nothing_where_none_did() {
        let mut app = app();
        let cx = open(&mut app, |_, _| MergingBack::new(rows()).into_any_element());
        assert_eq!(
            lines(cx).join(""),
            "#1226 sent back. Its checks failed. Its lead is on it."
        );
        let mut app = crate::harness::app();
        let cx = open(&mut app, |_, _| {
            MergingBack::new(
                rows()
                    .into_iter()
                    .filter(|r| r.state != MergeLineState::SentBack)
                    .collect(),
            )
            .into_any_element()
        });
        assert!(lines(cx).is_empty());
    }

    #[test]
    fn says_a_conflict_as_one_on_the_notice_line() {
        let conflict: MergingRow = serde_json::from_value(serde_json::json!({
            "key": "c", "label": "#3", "title": "C", "url": format!("{PULL}3"),
            "state": "conflict", "reason": "it conflicts with main"
        }))
        .unwrap();
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            MergingBack::new(vec![conflict.clone()]).into_any_element()
        });
        assert_eq!(lines(cx).join(""), "#3 conflict. It conflicts with main");
    }

    #[test]
    fn reads_a_href_as_the_web_kit_lets_it_through() {
        assert!(safe_href("https://github.com/x").is_some());
        assert!(safe_href("javascript:alert(1)").is_none());
    }
}

//! `thread/StepGraph`: a task's steps as a graph: a lane for each agent that worked on it, each step a card in its
//! lane in the order the steps ran, straight lines from each to the next, and a marker over the lanes where each round
//! of work starts, saying who started it; what they said shows on hover. The canvas pans with a drag or the wheel and
//! zooms with a pinch or ctrl and the wheel, or from its controls; the agents stay at its left and the markers at its
//! top. A card opens its report in a popover by it, where the host gives one.
//!
//! Where things go is [`layout`] (`layout.ts`, apart from the window). The tree is the web's, on its module.
//!
//! What is written by hand beside it:
//!
//! - The lines between steps are an `<svg>` on the web; here one SVG document, drawn by `Picture` in the box the
//!   `.edges` element is, its paths and arrowheads written out with the colours `.edgeDone`, `.headLive` … name, from
//!   the theme.
//! - The room (the canvas's size) and the width of each round's marker are measured as drawn, by a `canvas` child as
//!   `Fold` measures its height, and used from the next frame (`window.refresh()`), as the web's layout effects do.
//! - The wheel, the drag and the keys are the canvas host's, doing what the web's handlers do through [`layout`]'s
//!   functions. A drag follows the pointer while it is over the canvas (no pointer capture here).
//! - `z-index` isn't drawn: the gutter, strip and controls come after what they cover, as they do in the tree.

pub mod layout;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _, HasPopup},
    control::{Pointer, focus_handle},
    css::{self, El, Latest, Module, el},
    forced::{self, Kind},
    foundations::{Logo, picture, picture::Picture, vocabulary::GraphNodeState},
    motion::from_its_corner,
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, HoverCard, Model, ModelInfo, OpenWith, Placement,
        Popover, Pressable, Tooltip,
    },
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{graph::graph_mark, part::IntoEl};
use layout::{
    CARD_H, CARD_W, EdgeLook, LANE, Layout, LayoutStep, MARKER_PAD, MarkerSize, MarkerSpan, Room,
    View, fit_view, layout_of, marker_slots, now_view, opening_view, showing, zoom_about,
};

static STYLES: Module = Module::new("thread/StepGraph/StepGraph.module.css");

/// How wide the agents' column is, and how tall the markers' strip.
const GUTTER: f64 = 168.;
const STRIP: f64 = 44.;
/// The space between a marker's dot, its words and its "after".
const MARKER_GAP: f64 = 7.;
/// How far an arrow key moves the canvas, and how much a press of a zoom control zooms.
const NUDGE: f64 = 64.;
const STEP_ZOOM: f64 = 1.2;
/// The dot grid's spacing, before zooming.
const DOTS: f64 = 18.;

/// Who works in a lane: an agent on its model, or Althar itself, which publishes.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StepGraphWho {
    Model { model: ModelInfo },
    Althar { name: SharedString },
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StepGraphLane {
    pub id: SharedString,
    pub who: StepGraphWho,
    /// The task's lead works in it.
    pub lead: bool,
}

impl Default for StepGraphWho {
    fn default() -> StepGraphWho {
        StepGraphWho::Althar {
            name: SharedString::default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StepGraphRound {
    pub id: SharedString,
    /// Who started it, as its marker says.
    pub by: SharedString,
    /// How long after the round before it started, where that was long: 17h later.
    pub after: Option<SharedString>,
    /// What was said, shown on hover.
    pub said: SharedString,
    /// What a change to its steps put in, said with what was said.
    pub changed: Option<SharedString>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StepGraphStep {
    pub id: SharedString,
    pub lane: SharedString,
    pub round: SharedString,
    pub label: SharedString,
    pub state: GraphNodeState,
    /// At its corner: how long it took or has taken, or where it stands in a word.
    pub corner: Option<SharedString>,
    /// What it came to, in a few words.
    pub outcome: Option<SharedString>,
    /// What it came to wants a look.
    pub warn: bool,
}

impl Default for StepGraphStep {
    fn default() -> StepGraphStep {
        StepGraphStep {
            id: SharedString::default(),
            lane: SharedString::default(),
            round: SharedString::default(),
            label: SharedString::default(),
            state: GraphNodeState::Next,
            corner: None,
            outcome: None,
            warn: false,
        }
    }
}

/// A step's report, in the popover its card opens.
pub type Detail = Rc<dyn Fn(&str, &mut Window, &mut App) -> AnyElement>;
type OnOpenChange = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
type Act = Rc<dyn Fn(&mut Window, &mut App)>;
type OnRound = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// A task's steps as a graph.
#[derive(Clone, IntoElement)]
pub struct StepGraph {
    id: ElementId,
    lanes: Vec<StepGraphLane>,
    rounds: Vec<StepGraphRound>,
    steps: Vec<StepGraphStep>,
    detail: Option<Detail>,
    open: Option<Option<SharedString>>,
    on_open_change: Option<OnOpenChange>,
    on_round: Option<OnRound>,
}

impl StepGraph {
    pub fn new(
        id: impl Into<ElementId>,
        lanes: Vec<StepGraphLane>,
        rounds: Vec<StepGraphRound>,
        steps: Vec<StepGraphStep>,
    ) -> StepGraph {
        StepGraph {
            id: id.into(),
            lanes,
            rounds,
            steps,
            detail: None,
            open: None,
            on_open_change: None,
            on_round: None,
        }
    }

    /// A step's report, in the popover its card opens. Without it, cards open nothing.
    pub fn detail(mut self, detail: Detail) -> StepGraph {
        self.detail = Some(detail);
        self
    }

    /// The step whose popover shows, where the host keeps it.
    pub fn open(mut self, open: Option<SharedString>) -> StepGraph {
        self.open = Some(open);
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> StepGraph {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// Goes to what started a round, as its marker is pressed. Without it, markers only show what was said.
    pub fn on_round(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> StepGraph {
        self.on_round = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for StepGraph {
    /// A part of its own: the canvas moved draws the graph, and none of the screen around it.
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = ElementId::from((self.id.clone(), "part"));
        css::kept(id, Anew, move |window, cx| self.clone().into_el(window, cx))
    }
}

type Placed = (Layout, Room, Option<SharedString>);

/// A drag in progress: where the press was, the view it began from, and whether it has gone past a few pixels.
#[derive(Clone, Copy)]
struct Drag {
    x: f64,
    y: f64,
    from: View,
    moved: bool,
}

/// What is never what it was.
struct Anew;

impl PartialEq for Anew {
    fn eq(&self, _: &Anew) -> bool {
        false
    }
}

/// What a card is drawn from. One whose report is open is drawn with the graph, as what the report says is its caller's.
struct CardFrom {
    step: StepGraphStep,
    n: usize,
    who: StepGraphWho,
    place: layout::PlacedCard,
    room: Option<Room>,
    opened: bool,
}

impl PartialEq for CardFrom {
    fn eq(&self, other: &CardFrom) -> bool {
        !self.opened
            && !other.opened
            && (&self.step, self.n, &self.who, &self.place, &self.room)
                == (&other.step, other.n, &other.who, &other.place, &other.room)
    }
}

/// What a handler uses that changes without what it is on being drawn again.
#[derive(Clone)]
struct Now {
    opened: Option<SharedString>,
    on_open_change: Option<OnOpenChange>,
    on_round: Option<OnRound>,
}

/// What the canvas keeps: its room, its view, which card is open, whether the person has moved it.
#[derive(Default)]
struct Kept {
    room: Option<Room>,
    view: Option<View>,
    own: Option<SharedString>,
    moved: bool,
    placed: bool,
    placed_for: Option<Placed>,
    drag: Option<Drag>,
    dragging: bool,
    /// The cards that had the focus as last drawn.
    focused: Rc<RefCell<HashSet<String>>>,
    /// Where the canvas is on screen, to take the wheel's point from.
    bounds_origin: (f64, f64),
    /// Each round's marker as measured: its width, and its "after"'s.
    ghosts: Ghosts,
}

/// Each round's marker as measured. Not read from the canvas's own state, as the cards' focus isn't: what reads that is drawn
/// again as the canvas moves.
type Ghosts = Rc<RefCell<HashMap<String, (f64, f64)>>>;

/// What the canvas's handlers need of how it was drawn.
#[derive(Clone)]
struct Env {
    kept: Entity<Kept>,
    focused: Rc<RefCell<HashSet<String>>>,
    controlled: bool,
    now: Latest<Now>,
}

impl Env {
    /// A view the person moves to closes what is open: its popover stays by the card it was opened from.
    fn moved(&self, window: &mut Window, cx: &mut App, next: impl FnOnce(View) -> View) {
        self.kept.update(cx, |kept, _| {
            kept.moved = true;
            if let Some(view) = kept.view {
                kept.view = Some(next(view));
            }
        });
        if self.now.get().opened.is_some() {
            self.open_step(None, window, cx);
        }
        window.refresh();
    }

    fn open_step(&self, id: Option<SharedString>, window: &mut Window, cx: &mut App) {
        if !self.controlled {
            self.kept.update(cx, |kept, _| kept.own = id.clone());
        }
        let on = self.now.get().on_open_change.clone();
        if let Some(on) = on {
            on(id, window, cx);
        }
        window.refresh();
    }
}

fn px_of(value: f64) -> SharedString {
    format!("{value}px").into()
}

impl IntoEl for StepGraph {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.step_graph;
        let id = self.id.clone();
        let kept = window.use_keyed_state((id.clone(), "step-graph"), cx, |_, _| Kept::default());
        let lane_ids: Vec<&str> = self.lanes.iter().map(|lane| lane.id.as_ref()).collect();
        let layout_steps: Vec<LayoutStep> = self
            .steps
            .iter()
            .map(|step| LayoutStep {
                id: &step.id,
                lane: &step.lane,
                round: &step.round,
                state: step.state,
            })
            .collect();
        let layout = layout_of(&lane_ids, &layout_steps);
        let opened = match &self.open {
            Some(open) => open.clone(),
            None => kept.read(cx).own.clone(),
        };
        // Placed as it is measured, and again as its steps or its room change, to keep where the task stands in
        // view: until the person moves it, after which it stays where they put it; and never while a report is open.
        kept.update(cx, |kept, _| {
            let Some(room) = kept.room else {
                return;
            };
            let key = (layout.clone(), room, opened.clone());
            if kept.placed_for.as_ref() == Some(&key) {
                return;
            }
            kept.placed_for = Some(key);
            if kept.placed && (kept.moved || opened.is_some()) {
                return;
            }
            kept.placed = true;
            kept.view = Some(opening_view(&layout, room));
        });
        let (room, view, dragging, moved) = {
            let kept = kept.read(cx);
            (kept.room, kept.view, kept.dragging, kept.moved)
        };
        // Once the person moves it, drawn on whole pixels of the device, as what is moved as it was last drawn has to be.
        let scale = f64::from(window.scale_factor());
        let whole = |at: f64| match moved {
            true => (at * scale).round() / scale,
            false => at,
        };
        let fitted = view;
        let view = view.map(|view| View {
            x: whole(view.x),
            y: whole(view.y),
            ..view
        });
        let now = Now {
            opened: opened.clone(),
            on_open_change: self.on_open_change.clone(),
            on_round: self.on_round.clone(),
        };
        let env = Env {
            kept: kept.clone(),
            focused: kept.read(cx).focused.clone(),
            controlled: self.open.is_some(),
            now: Latest::of((id.clone(), "now"), now, window, cx),
        };

        let canvas_id: ElementId = (id.clone(), "canvas").into();
        let focus = focus_handle(&canvas_id, window, cx);
        let pointer = Pointer::read(&canvas_id, &focus, forced::Forced::default(), window, cx);

        let at = |x: f64| view.map_or(0., |view| view.x + x * view.k);
        let top = |y: f64| view.map_or(0., |view| view.y + y * view.k);
        let lane_of = |id: &str| self.lanes.iter().find(|lane| lane.id == id);

        let mut section = el(
            &STYLES,
            if dragging {
                "canvas dragging"
            } else {
                "canvas"
            },
        )
        .tag("section")
        .style("width", "100%")
        .pointer(pointer);
        if let Some(view) = view {
            section = section
                // Said here rather than by the sheet's variables, which every part in the canvas is drawn from.
                // Both ways: one length alone leaves the other `auto`, which is all of the canvas.
                .style("background-size", format!("{0}px {0}px", DOTS * view.k))
                .style("background-position", format!("{}px {}px", view.x, view.y));
        }
        // The canvas's size, as drawn.
        section = section.element(room_canvas(kept.clone()));

        if let Some(view) = view {
            // The lanes run the canvas's width, and the lines between rounds its height, whatever is in view.
            let mut under = el(&STYLES, "under").attr("aria-hidden", "true");
            for (at, lane) in layout.lanes.iter().enumerate() {
                under = under.child(
                    el(&STYLES, "lane")
                        .scripted("lane", at as u64)
                        .style("top", px_of(top(lane.y)))
                        .style("height", px_of(LANE * view.k)),
                );
            }
            for (nth, round) in layout.rounds.iter().enumerate().skip(1) {
                under = under.child(
                    el(&STYLES, "line")
                        .scripted("line", nth as u64)
                        .style("left", px_of(at(round.x))),
                );
            }
            section = section.child(under);

            // The world: the lines, and the cards.
            let edges = {
                let lines = layout.clone();
                css::kept(
                    ElementId::from((id.clone(), "edges")),
                    layout.clone(),
                    move |_, cx| {
                        let svg = edges_svg(&lines, cx.theme().tokens);
                        div().size_full().child(Picture::new(svg))
                    },
                )
                .travels(true)
            };
            let mut cards = el(&STYLES, "cards")
                .tag("ol")
                .on(div().id((id.clone(), "cards")).role(Role::List))
                .observed();
            let shown: Vec<(usize, &StepGraphStep)> = self
                .steps
                .iter()
                .filter(|step| layout.cards.iter().any(|card| card.id == step.id))
                .enumerate()
                .collect();
            for (index, step) in shown {
                let Some(place) = layout.cards.iter().find(|card| card.id == step.id) else {
                    continue;
                };
                let Some(lane) = lane_of(&step.lane) else {
                    continue;
                };
                let card = Card {
                    id: (id.clone(), SharedString::from(format!("card-{}", step.id))).into(),
                    step: step.clone(),
                    n: index + 1,
                    who: lane.who.clone(),
                    state: state_word(step.state),
                    opened: opened.as_ref() == Some(&step.id),
                    interactive: self.detail.is_some(),
                    env: env.clone(),
                    place: place.clone(),
                    room,
                };
                let mut own = div()
                    .id((id.clone(), SharedString::from(format!("place-{}", step.id))))
                    .role(Role::ListItem);
                if self.detail.is_some() {
                    // A press on a card is no drag of the canvas: stopped around the card, once its popover has heard it.
                    own = own.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                }
                let mut item = el(&STYLES, "place")
                    .tag("li")
                    .on(own)
                    .style("left", px_of(place.x))
                    .style("top", px_of(place.y))
                    .style("width", px_of(CARD_W))
                    .style("height", px_of(CARD_H))
                    .observed();
                let from = CardFrom {
                    step: step.clone(),
                    n: card.n,
                    who: card.who.clone(),
                    place: place.clone(),
                    room,
                    opened: card.opened,
                };
                let (id, detail) = (id.clone(), self.detail.clone());
                item = item.element(
                    css::kept(
                        ElementId::from((
                            id.clone(),
                            SharedString::from(format!("kept-{}", step.id)),
                        )),
                        from,
                        move |window, cx| match &detail {
                            None => card.draw(None, window, cx).into_any_element(),
                            Some(detail) => reported(&id, &card, detail, window, cx),
                        },
                    )
                    // The canvas moved, it is put where it comes to be, not drawn again there in every frame.
                    .travels(true),
                );
                cards = cards.child(item);
            }
            let short = fitted.map_or_else(Default::default, |fitted| {
                gpui_kit::point(
                    px((fitted.x - view.x) as f32),
                    px((fitted.y - view.y) as f32),
                )
            });
            section = section.child(
                // The web's `translate(x, y) scale(k)`, the way in the scale rather than before it: so what it scales
                // about stays where it is as the canvas is moved, and what travels in it is drawn as it was. Its boxes stand
                // on whole pixels of its own, as under that, wherever the way leaves them.
                el(&STYLES, "world")
                    .style("transform", format!("scale({})", view.k))
                    .child(
                        El::new()
                            .scripted("world", 0)
                            .style("position", "absolute")
                            .style("left", px_of(view.x / view.k))
                            .style("top", px_of(view.y / view.k))
                            .around(move |world| {
                                let world = from_its_corner(world).into_any_element();
                                althar_kit::observe::from_whole(short, world)
                            })
                            .style("width", px_of(layout.w))
                            .style("height", px_of(layout.h))
                            .child(
                                el(&STYLES, "edges")
                                    .tag("svg")
                                    .style("width", px_of(layout.w))
                                    .style("height", px_of(layout.h))
                                    .attr("aria-hidden", "true")
                                    .element(edges),
                            )
                            .child(cards),
                    ),
            );

            // Where each round starts, held at the top as the canvas moves.
            let ghosts = kept.read(cx).ghosts.clone();
            let sizes: Vec<MarkerSize> = self
                .rounds
                .iter()
                .map(|round| {
                    let (marker, after) = ghosts
                        .borrow()
                        .get(round.id.as_ref())
                        .copied()
                        .unwrap_or((0., 0.));
                    let full = marker.ceil();
                    let tail = if round.after.is_some() {
                        after.ceil() + MARKER_GAP
                    } else {
                        0.
                    };
                    MarkerSize {
                        full,
                        bare: full - tail,
                    }
                })
                .collect();
            let spans: Vec<MarkerSpan> = self
                .rounds
                .iter()
                .map(
                    |round| match layout.rounds.iter().find(|placed| placed.id == round.id) {
                        None => MarkerSpan { from: 0., w: 0. },
                        Some(span) => MarkerSpan {
                            from: at(span.x) - GUTTER,
                            w: span.w * view.k,
                        },
                    },
                )
                .collect();
            let slots = marker_slots(&spans, &sizes);
            let mut strip = el(&STYLES, "strip")
                .tag("ol")
                .attr("aria-label", t.started)
                .style("height", px_of(STRIP))
                .style("left", px_of(GUTTER))
                .on(div()
                    .id((id.clone(), "strip"))
                    .role(Role::List)
                    .aria_label(t.started))
                .observed();
            for (index, round) in self.rounds.iter().enumerate() {
                let Some(Some(slot)) = slots.get(index) else {
                    continue;
                };
                let marker = Marker {
                    id: (
                        id.clone(),
                        SharedString::from(format!("marker-{}", round.id)),
                    )
                        .into(),
                    round: round.clone(),
                    now: self.on_round.is_some().then(|| env.now.clone()),
                    to_said: t.to_said,
                    after: slot.after,
                };
                strip = strip.child(
                    el(
                        &STYLES,
                        if slot.left <= 0. {
                            "markerAt pinned"
                        } else {
                            "markerAt"
                        },
                    )
                    .tag("li")
                    .scripted("markerAt", index as u64)
                    .on(div()
                        .id((
                            id.clone(),
                            SharedString::from(format!("marker-at-{}", round.id)),
                        ))
                        .role(Role::ListItem)
                        // Pressed, a marker is no press on the canvas; its card hears it first, and stays shut.
                        .when(self.on_round.is_some(), |at| {
                            at.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        }))
                    .observed()
                    .style("left", px_of(slot.left))
                    .style("width", px_of(MARKER_PAD + slot.width + 1.))
                    .element(
                        css::kept(
                            ElementId::from((marker.id.clone(), "kept")),
                            (round.clone(), slot.after, marker.now.is_some()),
                            move |window, cx| marker.clone().draw(window, cx),
                        )
                        .travels(true),
                    ),
                );
            }
            section = section.child(strip);

            // The same markers unconstrained and out of sight, for their widths.
            let mut measure = el(&STYLES, "measure")
                .tag("ol")
                // GPUI doesn't lay out what is `visibility: hidden` for a measuring `canvas`: it is clear instead.
                .style("visibility", "visible")
                .style("opacity", "0")
                .attr("aria-hidden", "true");
            for round in &self.rounds {
                let key = round.id.to_string();
                let mut marker = el(&STYLES, "marker")
                    .tag("span")
                    .child(el(&STYLES, "dot").tag("span"))
                    .child(
                        // Its words are written out: `::before { content: attr() }` has no width to measure here.
                        El::new().tag("span").text(round.by.clone()),
                    )
                    .element(measure_canvas(ghosts.clone(), key.clone(), false));
                if let Some(after) = &round.after {
                    marker = marker.child(
                        el(&STYLES, "after")
                            .tag("span")
                            .text(after.clone())
                            .element(measure_canvas(ghosts.clone(), key, true)),
                    );
                }
                measure = measure.child(el(&STYLES, "").tag("li").child(marker));
            }
            section = section.child(measure);

            // The agents, held at the left as the canvas moves. The cards say their agent too.
            let mut gutter = el(&STYLES, "gutter")
                .style("width", px_of(GUTTER))
                .attr("aria-hidden", "true")
                .child(el(&STYLES, "corner").style("height", px_of(STRIP)));
            for (at, placed) in layout.lanes.iter().enumerate() {
                let Some(lane) = lane_of(&placed.id) else {
                    continue;
                };
                let mut name = el(&STYLES, "name")
                    .scripted("name", at as u64)
                    .style("top", px_of(top(placed.y)))
                    .style("height", px_of(LANE * view.k))
                    .child(who(
                        &lane.who,
                        (id.clone(), SharedString::from(format!("who-{}", lane.id))).into(),
                    ));
                if lane.lead {
                    name = name.child(el(&STYLES, "lead").tag("span").text(t.lead));
                }
                gutter = gutter.child(name);
            }
            section = section.child(gutter);
        }

        // How far it is zoomed is all of the view that they say.
        let zoomed = view.map(|view| View {
            x: 0.,
            y: 0.,
            ..view
        });
        let held = {
            let (id, env, layout) = (id.clone(), env.clone(), layout.clone());
            css::kept(
                ElementId::from((id.clone(), "controls-part")),
                (room, zoomed, layout.clone()),
                move |window, cx| controls(&env, room, &layout, zoomed, &id, window, cx),
            )
        };
        section = section.element(held);

        let host_env = env.clone();
        let host = div()
            .id(canvas_id)
            .role(Role::Region)
            .aria_label(t.label)
            .aria_description(t.keys)
            .track_focus(&focus.clone().tab_stop(true))
            .on_key_down({
                let (env, layout, focus) = (host_env.clone(), layout.clone(), focus.clone());
                move |event, window, cx| {
                    // Only while the canvas has the focus itself, and no modifier is held.
                    let keys = &event.keystroke;
                    if !focus.is_focused(window)
                        || keys.modifiers.control
                        || keys.modifiers.platform
                        || keys.modifiers.alt
                    {
                        return;
                    }
                    let room = env.kept.read(cx).room;
                    let pan = |dx: f64, dy: f64| {
                        move |view: View| View {
                            x: view.x + dx,
                            y: view.y + dy,
                            ..view
                        }
                    };
                    match keys.key.as_str() {
                        "left" => env.moved(window, cx, pan(NUDGE, 0.)),
                        "right" => env.moved(window, cx, pan(-NUDGE, 0.)),
                        "up" => env.moved(window, cx, pan(0., NUDGE)),
                        "down" => env.moved(window, cx, pan(0., -NUDGE)),
                        "+" | "=" => zoom(&env, room, STEP_ZOOM, window, cx),
                        "-" => zoom(&env, room, 1. / STEP_ZOOM, window, cx),
                        "0" => {
                            if let Some(room) = room {
                                let fit = fit_view(&layout, room);
                                env.moved(window, cx, move |_| fit);
                            }
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                }
            })
            .on_pinch({
                let env = host_env.clone();
                move |event, window, cx| {
                    // About the pointer, as a page hears a pinch: ctrl and the wheel.
                    let origin = env.kept.read(cx).bounds_origin;
                    let point = (
                        f64::from(f32::from(event.position.x)) - origin.0,
                        f64::from(f32::from(event.position.y)) - origin.1,
                    );
                    let factor = 1. + f64::from(event.delta);
                    env.moved(window, cx, move |view| zoom_about(view, factor, point));
                    cx.stop_propagation();
                }
            })
            .on_scroll({
                let env = host_env.clone();
                move |event, window, cx| {
                    // The wheel pans; with a pinch or ctrl it zooms about the pointer.
                    let delta = event.delta.pixel_delta(px(20.));
                    let (dx, dy) = (f64::from(f32::from(delta.x)), f64::from(f32::from(delta.y)));
                    let bounds_origin = env.kept.read(cx).bounds_origin;
                    if event.modifiers.control || event.modifiers.platform {
                        let point = (
                            f64::from(f32::from(event.position.x)) - bounds_origin.0,
                            f64::from(f32::from(event.position.y)) - bounds_origin.1,
                        );
                        env.moved(window, cx, move |view| {
                            zoom_about(view, (dy * 0.01).exp(), point)
                        });
                    } else {
                        env.moved(window, cx, move |view| View {
                            x: view.x + dx,
                            y: view.y + dy,
                            ..view
                        });
                    }
                    cx.stop_propagation();
                }
            })
            // A trackpad's pinch, which a browser hears as the wheel with ctrl: it zooms as much as it says.
            .on_pinch({
                let env = host_env.clone();
                move |event, window, cx| {
                    let origin = env.kept.read(cx).bounds_origin;
                    let point = (
                        f64::from(f32::from(event.position.x)) - origin.0,
                        f64::from(f32::from(event.position.y)) - origin.1,
                    );
                    let factor = f64::from(1. + event.delta).max(0.01);
                    env.moved(window, cx, move |view| zoom_about(view, factor, point));
                    cx.stop_propagation();
                }
            })
            .on_mouse_down(MouseButton::Left, {
                let env = host_env.clone();
                move |event, _, cx| {
                    env.kept.update(cx, |kept, _| {
                        if let Some(view) = kept.view {
                            kept.drag = Some(Drag {
                                x: f64::from(f32::from(event.position.x)),
                                y: f64::from(f32::from(event.position.y)),
                                from: view,
                                moved: false,
                            });
                        }
                    });
                }
            })
            .on_mouse_move({
                let env = host_env.clone();
                move |event, window, cx| {
                    let Some(held) = env.kept.read(cx).drag else {
                        return;
                    };
                    let dx = f64::from(f32::from(event.position.x)) - held.x;
                    let dy = f64::from(f32::from(event.position.y)) - held.y;
                    if !held.moved && dx.abs() + dy.abs() <= 3. {
                        return;
                    }
                    env.kept.update(cx, |kept, _| {
                        kept.dragging = true;
                        if let Some(drag) = &mut kept.drag {
                            drag.moved = true;
                        }
                    });
                    env.moved(window, cx, move |_| View {
                        x: held.from.x + dx,
                        y: held.from.y + dy,
                        ..held.from
                    });
                }
            })
            .on_mouse_up(MouseButton::Left, {
                let env = host_env.clone();
                move |_, window, cx| end_drag(&env, window, cx)
            })
            .on_mouse_up_out(MouseButton::Left, {
                let env = host_env;
                move |_, window, cx| end_drag(&env, window, cx)
            });
        let section = section.on(host).observed();

        // A flex container fills its block; given outright, as the engine does not read it in a box sized by its content.
        el(&STYLES, "graph").style("width", "100%").child(section)
    }
}

fn end_drag(env: &Env, window: &mut Window, cx: &mut App) {
    env.kept.update(cx, |kept, _| {
        kept.drag = None;
        kept.dragging = false;
    });
    window.refresh();
}

fn zoom(env: &Env, room: Option<Room>, factor: f64, window: &mut Window, cx: &mut App) {
    let middle = room.map_or((0., 0.), |room| {
        (
            room.left + (room.w - room.left) / 2.,
            room.top + (room.h - room.top) / 2.,
        )
    });
    env.moved(window, cx, move |view| zoom_about(view, factor, middle));
}

/// The canvas's size as drawn, kept as the room: what the web's layout effect reads from `clientWidth` and
/// `clientHeight`.
fn room_canvas(kept: Entity<Kept>) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let room = Room {
                w: f64::from(f32::from(bounds.size.width)),
                h: f64::from(f32::from(bounds.size.height)),
                left: GUTTER,
                top: STRIP,
            };
            let origin = (
                f64::from(f32::from(bounds.origin.x)),
                f64::from(f32::from(bounds.origin.y)),
            );
            if kept.read(cx).room != Some(room) || kept.read(cx).bounds_origin != origin {
                kept.update(cx, |kept, _| {
                    kept.room = Some(room);
                    kept.bounds_origin = origin;
                });
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A hidden marker's width (or its "after"'s), as drawn.
fn measure_canvas(ghosts: Ghosts, key: String, after: bool) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let width = f64::from(f32::from(bounds.size.width));
            let now = ghosts.borrow().get(&key).copied().unwrap_or((0., 0.));
            let next = if after {
                (now.0, width)
            } else {
                (width, now.1)
            };
            if now != next {
                ghosts.borrow_mut().insert(key.clone(), next);
                window.refresh_before_shown();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn state_word(state: GraphNodeState) -> &'static str {
    let t = words().kit.thread.step_graph.state;
    match state {
        GraphNodeState::Done => t.done,
        GraphNodeState::Stopped => t.stopped,
        GraphNodeState::Next => t.next,
        GraphNodeState::Now => t.now,
        GraphNodeState::Added => t.added,
        GraphNodeState::Held => t.held,
        GraphNodeState::Waiting => t.waiting,
        GraphNodeState::Proposed => t.proposed,
    }
}

fn state_class(state: GraphNodeState) -> &'static str {
    match state {
        GraphNodeState::Done => "done",
        GraphNodeState::Now => "now",
        GraphNodeState::Next => "next",
        GraphNodeState::Added => "added",
        GraphNodeState::Stopped => "stopped",
        GraphNodeState::Waiting => "waiting",
        GraphNodeState::Held => "held",
        GraphNodeState::Proposed => "proposed",
    }
}

/// Who works in a lane: an agent on its model, or Althar itself.
fn who(who: &StepGraphWho, id: ElementId) -> El {
    match who {
        StepGraphWho::Model { model } => el(&STYLES, "model")
            .style("display", "inline-flex")
            .styling(Model::new(id, model.clone()).short(true)),
        StepGraphWho::Althar { name } => el(&STYLES, "althar")
            .tag("span")
            .element(Logo::new().size(11.))
            .text(name.clone()),
    }
}

/// The lines between steps, and their heads, as one SVG document: what `.edge` and its looks, `.head` and its looks say,
/// from the theme.
fn edges_svg(layout: &Layout, theme: &althar_tokens::Theme) -> String {
    let ink = |token: althar_tokens::Rgba| picture::css(colour(token));
    let look = |look: EdgeLook| -> (&'static str, String, bool) {
        match look {
            EdgeLook::Done => ("done", ink(theme.t_4), false),
            EdgeLook::Next => ("next", ink(theme.line_3), true),
            EdgeLook::Round => ("round", ink(theme.line_3), false),
            EdgeLook::Live => ("live", ink(theme.live), false),
            EdgeLook::You => ("you", ink(theme.signal), false),
        }
    };
    let (w, h) = (layout.w, layout.h);
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><defs>"#
    );
    for each in [
        EdgeLook::Done,
        EdgeLook::Next,
        EdgeLook::Live,
        EdgeLook::You,
        EdgeLook::Round,
    ] {
        let (name, colour, _) = look(each);
        svg.push_str(&format!(
            r#"<marker id="step-graph-{name}" viewBox="0 0 8 8" refX="7.5" refY="4" markerWidth="7" markerHeight="7" orient="auto" markerUnits="userSpaceOnUse"><path d="M 0 0.5 L 7.5 4 L 0 7.5 Z" fill="{colour}"/></marker>"#
        ));
    }
    svg.push_str("</defs>");
    for edge in &layout.edges {
        let (name, colour, dashed) = look(edge.look);
        svg.push_str(&format!(
            r#"<path d="{}" fill="none" stroke="{colour}" stroke-width="1.25" stroke-linejoin="round"{} marker-end="url(#step-graph-{name})"/>"#,
            edge.d,
            if dashed { r#" stroke-dasharray="3 4""# } else { "" },
        ));
    }
    svg.push_str("</svg>");
    svg
}

/// A card with the report it opens.
fn reported(
    id: &ElementId,
    card: &Card,
    detail: &Detail,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let step_id = card.step.id.clone();
    let content = detail(&step_id, window, cx);
    let (trigger_card, env) = (card.clone(), card.env.clone());
    Popover::new(
        (id.clone(), SharedString::from(format!("popover-{step_id}"))),
        OpenWith(Box::new(move |opening| {
            (
                crate::part::lazy(move |window, cx| trigger_card.draw(Some(opening), window, cx))
                    .into_any_element(),
                true,
            )
        })),
        card.step.label.clone(),
    )
    .width(420.)
    .open(card.opened)
    .on_open_change(move |next, window, cx| {
        env.open_step(next.then(|| step_id.clone()), window, cx)
    })
    .child(content)
    .into_any_element()
}

/// A step: its number, mark and time; its name; who made it and what it came to.
#[derive(Clone)]
struct Card {
    id: ElementId,
    step: StepGraphStep,
    n: usize,
    who: StepGraphWho,
    /// Its state, in words, for assistive technology.
    state: &'static str,
    opened: bool,
    /// It opens a report: a button, which the popover's trigger gives its focus and state. Else no control.
    interactive: bool,
    env: Env,
    place: layout::PlacedCard,
    room: Option<Room>,
}

impl Card {
    fn draw(
        &self,
        opening: Option<althar_kit::primitives::Opening>,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let step = &self.step;
        // A state the sheet draws as a plain card (`done`) has no class there.
        let card = |card: El| {
            card.class(&STYLES, "card")
                .maybe_class(&STYLES, state_class(step.state))
                .when(self.opened, |card| card.class(&STYLES, "opened"))
        };
        let mut top = el(&STYLES, "top")
            .tag("span")
            .child(el(&STYLES, "n").tag("span").text(format!("{:02}", self.n)));
        if let Some(mark) = graph_mark(step.state) {
            top = top.child(mark.class(&STYLES, "mark"));
        }
        if let Some(corner) = &step.corner {
            top = top.child(el(&STYLES, "when").tag("span").text(corner.clone()));
        }
        let mut foot = el(&STYLES, "foot")
            .tag("span")
            .child(who(&self.who, (self.id.clone(), "who").into()));
        if let Some(outcome) = &step.outcome {
            foot = foot.child(
                el(&STYLES, if step.warn { "outcome warn" } else { "outcome" })
                    .tag("span")
                    .text(outcome.clone()),
            );
        }
        let body = |card: El| {
            // `.top` is `order: -1`, which the engine doesn't read: it comes first in the tree.
            card.child(top)
                .child(el(&STYLES, "label").tag("span").text(step.label.clone()))
                .child(foot)
        };
        if !self.interactive {
            return body(card(El::new()));
        }
        // Named by what it holds, as the web's button is: its label, its state, its number, its corner, who, its outcome.
        let who_name = match &self.who {
            StepGraphWho::Model { model } => match &model.via {
                Some(via) => format!("{} , {via}", model.short).into(),
                None => model.short.clone(),
            },
            StepGraphWho::Althar { name } => name.clone(),
        };
        let mut parts = vec![
            format!("{} ,", step.label),
            self.state.to_string(),
            format!("{:02}", self.n),
        ];
        parts.extend(step.corner.iter().map(|c| c.to_string()));
        parts.push(who_name.to_string());
        parts.extend(step.outcome.iter().map(|c| c.to_string()));
        let name: SharedString = parts.join(" ").into();
        let mut pressable =
            Pressable::new(self.id.clone(), name, forced::take(Kind::new("button")));
        if let Some(opening) = opening {
            // Tabbed to, a card is brought into view: the person's move, which the canvas then keeps.
            let now = opening.focus.is_focused(window);
            let was = self.env.focused.borrow().contains(step.id.as_ref());
            if now != was {
                let mut focused = self.env.focused.borrow_mut();
                match now {
                    true => focused.insert(step.id.to_string()),
                    false => focused.remove(step.id.as_ref()),
                };
                drop(focused);
                self.env.kept.update(cx, |kept, _| {
                    if let (true, Some(room), Some(view)) = (now, self.room, kept.view) {
                        kept.moved = true;
                        kept.view = Some(showing(view, &self.place, room, 24.));
                    }
                });
                window.refresh();
            }
            pressable.focus = Some(opening.focus);
            pressable.expanded = opening.expanded;
            pressable.description = opening.description;
        }
        let (root, pointer) = pressable.build(window, cx);
        body(
            card(El::new())
                .tag("button")
                .id(self.id.clone())
                .pointer(pointer)
                .on(root)
                .finish(|card| {
                    card.aria(Aria {
                        has_popup: Some(HasPopup::Dialog),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
                }),
        )
    }
}

/// A round's marker, over the lanes where it starts: who started it, and what was said on hover.
#[derive(Clone)]
struct Marker {
    id: ElementId,
    round: StepGraphRound,
    /// Where it can be pressed, by whom that is heard.
    now: Option<Latest<Now>>,
    to_said: &'static str,
    after: bool,
}

impl Marker {
    fn draw(self, _: &mut Window, _: &mut App) -> El {
        let round = self.round;
        let title: SharedString = match &round.after {
            None => round.by.clone(),
            Some(after) => format!("{} · {}", round.by, after).into(),
        };
        let mut said = el(&STYLES, "saidCard")
            .tag("span")
            .child(el(&STYLES, "said").tag("span").text(round.said.clone()));
        if let Some(changed) = &round.changed {
            said = said.child(el(&STYLES, "changed").tag("span").text(changed.clone()));
        }
        if self.now.is_some() {
            said = said.child(el(&STYLES, "toSaid").tag("span").text(self.to_said));
        }
        let keep_after = self.after;
        let face = {
            let round = round.clone();
            move |marker: El| {
                let mut marker = marker
                    .child(
                        el(
                            &STYLES,
                            if round.changed.is_some() {
                                "dot dotChanged"
                            } else {
                                "dot"
                            },
                        )
                        .tag("span")
                        .attr("aria-hidden", "true"),
                    )
                    .child(el(&STYLES, "by").tag("span").text(round.by.clone()));
                if let (true, Some(after)) = (keep_after, &round.after) {
                    marker = marker.child(el(&STYLES, "after").tag("span").text(after.clone()));
                }
                marker
            }
        };
        let name: SharedString = match (&round.after, keep_after) {
            (Some(after), true) => format!("{} {}", round.by, after).into(),
            _ => round.by.clone(),
        };
        let (id, now, round_id) = (self.id.clone(), self.now, round.id.clone());
        let trigger = OpenWith(Box::new(move |opening| {
            (
                crate::part::lazy(move |window, cx| match now {
                    None => face(
                        el(&STYLES, "marker")
                            .tag("span")
                            .attr("tabindex", "0")
                            .attr("title", title)
                            .on(div()
                                .id(id.clone())
                                .track_focus(&opening.focus.clone().tab_stop(true))),
                    )
                    .into_any_element(),
                    Some(now) => {
                        let described = (title != name).then(|| title.clone());
                        let pressable = Pressable {
                            focus: Some(opening.focus.clone()),
                            description: described,
                            on_click: Some(Rc::new(move |_, window, cx| {
                                let on = now.get().on_round;
                                if let Some(on) = on {
                                    on(&round_id, window, cx);
                                }
                            })),
                            ..Pressable::new(id.clone(), name, forced::take(Kind::new("button")))
                        };
                        let (root, pointer) = pressable.build(window, cx);
                        face(
                            el(&STYLES, "marker")
                                .tag("button")
                                .attr("title", title)
                                .id(id.clone())
                                .pointer(pointer)
                                .on(root)
                                .finish(|marker| marker.observe().into_any_element()),
                        )
                        .into_any_element()
                    }
                })
                .into_any_element(),
                true,
            )
        }));
        // The marker is its stop's own child, as on the web, so it is no wider than it (`max-width: 100%`): what
        // holds its card here has no box.
        el(&STYLES, "").style("display", "contents").element(
            HoverCard::new((self.id, "hover"), trigger, said, round.said.clone())
                .placement(Placement::Below)
                .align(Align::Start)
                .width(340.),
        )
    }
}

/// Zoom, fit, where it stands.
fn controls(
    env: &Env,
    room: Option<Room>,
    layout: &Layout,
    view: Option<View>,
    id: &ElementId,
    _: &mut Window,
    _: &mut App,
) -> El {
    let t = words().kit.thread.step_graph;
    let button = |name: &'static str, label: &'static str, aria: Option<&'static str>, on: Act| {
        let mut button = Button::new((id.clone(), name), label)
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
            .on_click(move |_, window, cx| on(window, cx));
        if let Some(aria) = aria {
            button = button.aria_label(aria);
        }
        button
    };
    let zoom_out = {
        let env = env.clone();
        Rc::new(move |window: &mut Window, cx: &mut App| {
            zoom(&env, room, 1. / STEP_ZOOM, window, cx)
        })
    };
    let zoom_in = {
        let env = env.clone();
        Rc::new(move |window: &mut Window, cx: &mut App| zoom(&env, room, STEP_ZOOM, window, cx))
    };
    let fit = {
        let (env, layout) = (env.clone(), layout.clone());
        Rc::new(move |window: &mut Window, cx: &mut App| {
            if let Some(room) = room {
                let fit = fit_view(&layout, room);
                env.moved(window, cx, move |_| fit);
            }
        })
    };
    let to_now = {
        let (env, layout) = (env.clone(), layout.clone());
        Rc::new(move |window: &mut Window, cx: &mut App| {
            if let Some(room) = room {
                let layout = layout.clone();
                env.moved(window, cx, move |view| now_view(&layout, room, view.k));
            }
        })
    };
    let percent = (view.map_or(1., |view| view.k) * 100.).round();
    el(&STYLES, "controls")
        .style("top", px_of(STRIP + 12.))
        .attr("data-controls", "true")
        .on(div()
            .id((id.clone(), "controls"))
            .role(Role::Group)
            .aria_label(t.controls)
            // Pressing a control is no drag of the canvas.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
        .observed()
        .element(button("zoom-out", "\u{2212}", Some(t.zoom_out), zoom_out))
        .child(
            el(&STYLES, "percent")
                .tag("span")
                .live((id.clone(), "percent"))
                .text(t.zoom(percent)),
        )
        .element(button("zoom-in", "+", Some(t.zoom_in), zoom_in))
        .child(El::new().tag("i").attr("aria-hidden", "true"))
        .element(button("fit", t.fit, None, fit))
        .element(Tooltip::new(
            (id.clone(), "now-tip"),
            button("now", t.now, None, to_now),
            t.now_tip,
        ))
}

#[cfg(test)]
mod window_tests {
    //! The cases of the web's `StepGraph.test.tsx` that draw the graph ("a task's graph on screen": ten), as far as
    //! the window shows them. Where the web reads a `transform: scale()` on the world, these read the zoom the controls
    //! say (`30%`) and where the cards stand on screen. The layout and the view's arithmetic are `layout.rs`'s tests.
    //!
    //! Skipped: "brings a card it tabs to into view": the window has no Tab to walk to a card off screen (a card
    //! can only be pressed where it shows), and a press opens its report; the move to a focused card is `showing`,
    //! tested in `layout.rs`. "draws each line and its head" reads the SVG document the lines are written as
    //! (`edges_svg`), not the DOM's `class` attributes. Wheel deltas pan the other way than the DOM's (GPUI's
    //! delta is the content's).

    use std::{cell::RefCell, rc::Rc};

    use althar_kit::foundations::vocabulary::GraphNodeState;
    use gpui_kit::{
        IntoElement as _, Modifiers, ParentElement as _, PinchEvent, Role, ScrollDelta,
        ScrollEvent, Styled as _, TouchPhase, VisualTestContext, div, point, px,
    };

    use super::{
        StepGraph, StepGraphLane, StepGraphRound, StepGraphStep, StepGraphWho, edges_svg,
        layout::{LayoutStep, layout_of},
    };
    use crate::flow_test::{
        Count, after, app, frame, keys, named, names, open, opus, press, says, texts,
    };

    fn codex() -> althar_kit::primitives::ModelInfo {
        althar_kit::primitives::ModelInfo {
            id: "codex".into(),
            name: "Codex".into(),
            short: "Codex".into(),
            via: Some("via Codex CLI".into()),
            ..Default::default()
        }
    }

    fn lanes() -> Vec<StepGraphLane> {
        vec![
            StepGraphLane {
                id: "lead".into(),
                who: StepGraphWho::Model { model: opus() },
                lead: true,
            },
            StepGraphLane {
                id: "reviewer".into(),
                who: StepGraphWho::Model { model: codex() },
                lead: false,
            },
            StepGraphLane {
                id: "althar".into(),
                who: StepGraphWho::Althar {
                    name: "Althar".into(),
                },
                lead: false,
            },
        ]
    }

    fn steps() -> Vec<StepGraphStep> {
        vec![
            StepGraphStep {
                id: "implement".into(),
                lane: "lead".into(),
                round: "r1".into(),
                label: "Implement".into(),
                state: GraphNodeState::Done,
                corner: Some("24m".into()),
                ..Default::default()
            },
            StepGraphStep {
                id: "review-1".into(),
                lane: "reviewer".into(),
                round: "r1".into(),
                label: "Review 1".into(),
                state: GraphNodeState::Now,
                corner: Some("2m".into()),
                outcome: Some("3 findings".into()),
                warn: true,
            },
            StepGraphStep {
                id: "publish".into(),
                lane: "althar".into(),
                round: "r1".into(),
                label: "Pull request".into(),
                state: GraphNodeState::Next,
                ..Default::default()
            },
        ]
    }

    fn rounds() -> Vec<StepGraphRound> {
        vec![StepGraphRound {
            id: "r1".into(),
            by: "You asked".into(),
            said: "Retry the checkout.".into(),
            ..Default::default()
        }]
    }

    fn detail() -> super::Detail {
        Rc::new(|id, _, _| div().child(id.to_owned()).into_any_element())
    }

    type Steps = Rc<RefCell<Vec<StepGraphStep>>>;

    /// The graph in a canvas of a real size, with a report for each card.
    fn graph<'a>(
        app: &'a mut gpui_kit::TestAppContext,
        steps: &Steps,
        opened: Option<&'static str>,
        changed: &Count,
    ) -> &'a mut VisualTestContext {
        sized(app, steps, opened, changed, (1200., 600.))
    }

    fn sized<'a>(
        app: &'a mut gpui_kit::TestAppContext,
        steps: &Steps,
        opened: Option<&'static str>,
        changed: &Count,
        (width, height): (f32, f32),
    ) -> &'a mut VisualTestContext {
        let (steps, changed) = (steps.clone(), changed.clone());
        let cx = open(app, move |_, _| {
            let changed = changed.clone();
            let mut graph = StepGraph::new("graph", lanes(), rounds(), steps.borrow().clone())
                .detail(detail())
                .on_open_change(move |_, _, _| changed.bump());
            if let Some(opened) = opened {
                graph = graph.open(Some(opened.into()));
            }
            div()
                .w(px(width))
                .h(px(height))
                .child(graph)
                .into_any_element()
        });
        // The room is measured as drawn, and used from the next frame.
        frame(cx);
        after(std::time::Duration::from_millis(600), cx);
        cx
    }

    fn fresh(app: &mut gpui_kit::TestAppContext) -> &mut VisualTestContext {
        graph(
            app,
            &Rc::new(RefCell::new(steps())),
            None,
            &Count::default(),
        )
    }

    /// The zoom the controls say, in percent.
    fn percent(cx: &mut VisualTestContext) -> u32 {
        texts(cx)
            .iter()
            .find_map(|line| line.strip_suffix('%').and_then(|n| n.trim().parse().ok()))
            .expect("the zoom")
    }

    /// Where a card is on screen: its button's left and top.
    fn card(prefix: &str, cx: &mut VisualTestContext) -> (f32, f32) {
        let name = names(Role::Button, cx)
            .into_iter()
            .find(|name| name.starts_with(prefix))
            .unwrap_or_else(|| panic!("a card named {prefix}"));
        let bounds = named(Role::Button, &name, cx).expect("the card").bounds;
        (f32::from(bounds.left()), f32::from(bounds.top()))
    }

    fn wheel(dx: f32, dy: f32, modifiers: Modifiers, cx: &mut VisualTestContext) {
        cx.simulate_event(ScrollEvent {
            position: point(px(600.), px(400.)),
            delta: ScrollDelta::Pixels(point(px(dx), px(dy))),
            modifiers,
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        });
        frame(cx);
    }

    /// A trackpad's pinch zooms by what it says, about the point under it; a pinch in zooms back out.
    #[test]
    fn a_pinch_zooms_about_the_pointer() {
        let mut app = app();
        let cx = fresh(&mut app);
        let pinch = |delta: f32, cx: &mut VisualTestContext| {
            cx.simulate_event(PinchEvent {
                position: point(px(600.), px(400.)),
                delta,
                phase: TouchPhase::Moved,
                ..Default::default()
            });
            frame(cx);
        };
        let (was, at) = (percent(cx), card("Implement", cx));
        pinch(-0.2, cx);
        assert!(percent(cx).abs_diff((was as f32 * 0.8).round() as u32) <= 1);
        // About the point under it: what is left of it comes nearer to it.
        assert!((600. - card("Implement", cx).0 - (600. - at.0) * 0.8).abs() < 1.);
        pinch(0.25, cx);
        assert!(percent(cx).abs_diff(was) <= 1);
    }

    #[test]
    fn it_numbers_its_steps_says_where_each_stands_and_names_each_lanes_agent_the_leads_as_the_lead()
     {
        let mut app = app();
        let cx = fresh(&mut app);
        assert!(named(Role::Region, "The task’s steps", cx).is_some());
        let buttons = names(Role::Button, cx);
        for card in ["Implement", "Review 1", "Pull request"] {
            assert!(
                buttons.iter().any(|name| name.starts_with(card)),
                "{card} among {buttons:?}"
            );
        }
        for state in [", done", ", running", ", next"] {
            assert!(buttons.iter().any(|name| name.contains(state)), "{state}");
        }
        // Each is numbered, its corner and what it came to said, and each lane names its agent.
        for words in [
            "01",
            "02",
            "03",
            "24m",
            "2m",
            "3 findings",
            "Codex",
            "Althar",
            "lead",
        ] {
            assert!(says(words, cx), "{words}");
        }
        assert!(says("Opus 5", cx));
        // A step says how its agent is reached, as the agent's own name does.
        let through = buttons
            .iter()
            .any(|name| name.starts_with("Review 1") && name.contains("Codex , via Codex CLI"));
        assert!(through, "{buttons:?}");
    }

    #[test]
    fn a_card_is_named_by_its_label_and_where_it_stands() {
        // Chromium puts a space before a part out of the line, as the state's is; the web's unit test, with no stylesheet,
        // reads none.
        let mut app = app();
        let cx = fresh(&mut app);
        let buttons = names(Role::Button, cx);
        for card in [
            "Implement , done",
            "Review 1 , running",
            "Pull request , next",
        ] {
            assert!(
                buttons.iter().any(|name| name.starts_with(card)),
                "{card} among {buttons:?}"
            );
        }
    }

    /// An agent whose name says how it is reached is in a tip of its own; its name still gives way to what its step says.
    #[test]
    fn an_agents_name_is_cut_where_its_step_says_something_beside_it() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let mut lanes = lanes();
            lanes.truncate(1);
            lanes[0].who = StepGraphWho::Model {
                model: althar_kit::primitives::ModelInfo {
                    short: "A model with a long name".into(),
                    ..codex()
                },
            };
            let mut steps = steps();
            steps.truncate(1);
            steps[0].outcome = Some("Needs you".into());
            div()
                .w(px(1200.))
                .h(px(600.))
                .child(StepGraph::new("graph", lanes, rounds(), steps).detail(detail()))
                .into_any_element()
        });
        frame(cx);
        after(std::time::Duration::from_millis(600), cx);
        // In its lane's name at the left, and on the card.
        let names: Vec<String> = (texts(cx).into_iter())
            .filter(|line| line.starts_with("A model"))
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names.iter().all(|name| name.ends_with('…')), "{names:?}");
    }

    #[test]
    fn it_draws_each_line_and_its_head_in_its_look() {
        use althar_kit::ActiveTheme as _;
        let mut app = app();
        let _ = open(&mut app, |_, _| div().into_any_element());
        let layout = layout_of(
            &["lead", "reviewer", "althar"],
            &[
                LayoutStep {
                    id: "implement",
                    lane: "lead",
                    round: "r1",
                    state: GraphNodeState::Done,
                },
                LayoutStep {
                    id: "review-1",
                    lane: "reviewer",
                    round: "r1",
                    state: GraphNodeState::Now,
                },
                LayoutStep {
                    id: "publish",
                    lane: "althar",
                    round: "r1",
                    state: GraphNodeState::Next,
                },
            ],
        );
        let svg = app.update(|cx| edges_svg(&layout, cx.theme().tokens));
        // Two lines, each stroked in its look's colour and ended by its look's head.
        let lines: Vec<&str> = svg
            .split("<path d=")
            .skip(1)
            .filter(|p| p.contains("marker-end"))
            .collect();
        assert_eq!(lines.len(), 2);
        for line in lines {
            assert!(line.contains("stroke=\"") && line.contains("url(#step-graph-"));
        }
        assert_eq!(svg.matches("<marker ").count(), 5);
        assert!(svg.matches("<marker ").count() == svg.matches("fill=\"").count() - 2);
    }

    #[test]
    fn a_card_pressed_opens_it() {
        let mut app = app();
        let changed = Count::default();
        let cx = graph(&mut app, &Rc::new(RefCell::new(steps())), None, &changed);
        let (left, top) = card("Review 1", cx);
        crate::flow_test::click(point(px(left + 20.), px(top + 20.)), cx);
        assert_eq!(changed.get(), 1);
        // Its report stands beside it, and Escape closes it again.
        after(std::time::Duration::from_millis(600), cx);
        assert_eq!(names(Role::Dialog, cx), ["Review 1"]);
        assert!(says("review-1", cx));
        keys("escape", cx);
        after(std::time::Duration::from_millis(600), cx);
        assert!(names(Role::Dialog, cx).is_empty());
        // Focus is back on the card, so Enter opens it again.
        keys("enter", cx);
        after(std::time::Duration::from_millis(600), cx);
        assert_eq!(names(Role::Dialog, cx), ["Review 1"]);
    }

    /// Pressed where it shows in part, a card is brought into view whole, out from under the pointer as in a browser;
    /// pressed there it opens, and stays there as its report closes.
    #[test]
    fn a_card_pressed_where_it_is_cut_off_is_brought_into_view() {
        let mut app = app();
        let cx = fresh(&mut app);
        let (left, top) = card("Review 1", cx);
        let edge = super::GUTTER as f32;
        // Its left half under the lanes' names.
        wheel(edge - 70. - left, 0., Modifiers::none(), cx);
        assert_eq!(card("Review 1", cx), (edge - 70., top));
        crate::flow_test::click(point(px(edge + 20.), px(top + 20.)), cx);
        after(std::time::Duration::from_millis(600), cx);
        let whole = (edge + 40., top);
        assert_eq!(card("Review 1", cx), whole);
        crate::flow_test::click(point(px(edge + 60.), px(top + 20.)), cx);
        after(std::time::Duration::from_millis(600), cx);
        assert_eq!(names(Role::Dialog, cx), ["Review 1"]);
        keys("escape", cx);
        after(std::time::Duration::from_millis(600), cx);
        assert_eq!(card("Review 1", cx), whole);
    }

    #[test]
    fn it_zooms_with_the_primary_key_and_the_wheel_pans_with_the_wheel_alone_and_says_the_zoom_it_is_at()
     {
        let mut app = app();
        let cx = fresh(&mut app);
        let before = percent(cx);
        wheel(0., -40., Modifiers::control(), cx);
        assert_ne!(percent(cx), before);
        let zoomed = percent(cx);
        let at = card("Implement", cx);
        wheel(30., 10., Modifiers::none(), cx);
        assert_ne!(card("Implement", cx), at);
        assert_eq!(percent(cx), zoomed);
    }

    /// A graph of many steps is moved as it was drawn: a pan that drew each card again held up every frame of it.
    #[test]
    fn panned_it_moves_its_cards_and_draws_none_of_them_again() {
        let (mut one, mut app) = (app(), app());
        let drawn = Count::default();
        let cx = open(&mut app, {
            let drawn = drawn.clone();
            move |_, _| {
                let (drawn, said) = (drawn.clone(), detail());
                let counted: super::Detail = Rc::new(move |id, window, cx| {
                    drawn.bump();
                    said(id, window, cx)
                });
                let graph = StepGraph::new("graph", lanes(), rounds(), steps()).detail(counted);
                div()
                    .w(px(1200.))
                    .h(px(600.))
                    .child(graph)
                    .into_any_element()
            }
        });
        frame(cx);
        after(std::time::Duration::from_millis(600), cx);
        let pan = |cx: &mut VisualTestContext| {
            cx.simulate_event(ScrollEvent {
                position: point(px(600.), px(400.)),
                delta: ScrollDelta::Pixels(point(px(12.), px(7.))),
                touch_phase: TouchPhase::Moved,
                ..Default::default()
            });
            cx.run_until_parked();
        };
        // The first has the cards drawn past what shows of them, to have what comes into sight.
        pan(cx);
        let once = drawn.get();
        (0..5).for_each(|_| pan(cx));
        assert_eq!(drawn.get(), once);
        // Rested, each is drawn where it is.
        after(std::time::Duration::from_millis(400), cx);
        assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        // Read, a window draws all of itself: only now, or none of it would have travelled.
        let now = card("Implement", cx);
        let at = card("Implement", fresh(&mut one));
        assert_eq!((now.0 - at.0, now.1 - at.1), (72., 42.));
    }

    /// Zoomed, each box stands to its words and its lines as it did, however far the canvas is moved: put on the window's
    /// pixels and not its own, each went a part of one from them as it came to rest, or as the pointer came over it.
    #[test]
    fn zoomed_and_moved_it_is_as_it_would_be_drawn_there() {
        let mut app = app();
        let cx = fresh(&mut app);
        cx.simulate_event(PinchEvent {
            position: point(px(600.), px(300.)),
            delta: -0.13,
            modifiers: Modifiers::none(),
            phase: TouchPhase::Moved,
        });
        for (by, over) in [((3., 5.), 400.), ((7., 2.), 430.), ((1., 1.), 460.)] {
            cx.simulate_event(ScrollEvent {
                position: point(px(600.), px(300.)),
                delta: ScrollDelta::Pixels(point(px(by.0), px(by.1))),
                touch_phase: TouchPhase::Moved,
                ..Default::default()
            });
            cx.run_until_parked();
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
            cx.simulate_mouse_move(point(px(over), px(300.)), None, Modifiers::none());
            cx.run_until_parked();
            assert_eq!(cx.update(|window, cx| window.stale_in_frame(cx)), None);
        }
    }

    fn drag(from: (f32, f32), to: (f32, f32), cx: &mut VisualTestContext) {
        let (from, to) = (point(px(from.0), px(from.1)), point(px(to.0), px(to.1)));
        cx.simulate_mouse_down(from, gpui_kit::MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, gpui_kit::MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, gpui_kit::MouseButton::Left, Modifiers::none());
        frame(cx);
    }

    #[test]
    fn it_pans_as_it_is_dragged_which_closes_the_report_open() {
        let mut app = app();
        let changed = Count::default();
        let cx = graph(
            &mut app,
            &Rc::new(RefCell::new(steps())),
            Some("review-1"),
            &changed,
        );
        let at = card("Implement", cx);
        drag((300., 500.), (360., 530.), cx);
        assert_ne!(card("Implement", cx), at);
        assert!(changed.get() > 0);
    }

    /// As in a browser: the press is outside the report, which Radix shuts at it. The web's unit test presses before Radix
    /// has begun to listen, so its report stays open.
    #[test]
    fn a_press_without_a_drag_leaves_the_view_as_it_was_and_closes_the_report_as_any_press_outside()
    {
        let mut app = app();
        let changed = Count::default();
        let cx = graph(
            &mut app,
            &Rc::new(RefCell::new(steps())),
            Some("review-1"),
            &changed,
        );
        let at = card("Implement", cx);
        drag((300., 500.), (301., 501.), cx);
        assert_eq!(card("Implement", cx), at);
        assert_eq!(changed.get(), 1);
    }

    #[test]
    fn it_fits_all_of_it_and_goes_back_to_where_the_task_stands_from_its_controls() {
        let mut app = app();
        let cx = sized(
            &mut app,
            &Rc::new(RefCell::new(steps())),
            None,
            &Count::default(),
            (420., 260.),
        );
        let start = percent(cx);
        press(Role::Button, "Fit", cx);
        assert!(percent(cx) < start, "all of it, smaller");
        press(Role::Button, "Now", cx);
        assert_eq!(percent(cx), 90);
        press(Role::Button, "Zoom in", cx);
        assert_eq!(percent(cx), 108);
        press(Role::Button, "Zoom out", cx);
        assert_eq!(percent(cx), 90);
    }

    #[test]
    fn it_moves_from_its_own_keys_only_while_it_has_focus_itself_and_fits_all_of_it_on_0() {
        let mut app = app();
        let cx = sized(
            &mut app,
            &Rc::new(RefCell::new(steps())),
            None,
            &Count::default(),
            (420., 260.),
        );
        let at = card("Implement", cx);
        // The canvas has no focus yet: its keys do nothing.
        crate::flow_test::keys("left", cx);
        assert_eq!(card("Implement", cx), at);
        // A press on the canvas gives it the focus, and a modifier leaves the key to the host.
        crate::flow_test::click(point(px(300.), px(240.)), cx);
        let at = card("Implement", cx);
        crate::flow_test::keys("cmd-left", cx);
        assert_eq!(card("Implement", cx), at);
        for key in ["left", "right", "up", "down"] {
            let before = card("Implement", cx);
            crate::flow_test::keys(key, cx);
            assert_ne!(card("Implement", cx), before, "{key}");
        }
        crate::flow_test::keys("0", cx);
        let fit = percent(cx);
        assert!(fit < 90);
        crate::flow_test::keys("x", cx);
        assert_eq!(percent(cx), fit);
    }

    #[test]
    fn it_keeps_where_the_task_stands_in_view_as_steps_come_until_the_person_moves_it() {
        let mut app = app();
        let held: Steps = Rc::new(RefCell::new(steps()));
        let cx = sized(&mut app, &held, None, &Count::default(), (420., 260.));
        let at = card("Implement", cx);
        held.borrow_mut().push(StepGraphStep {
            id: "follow-up".into(),
            lane: "lead".into(),
            round: "r1".into(),
            label: "Follow-up".into(),
            state: GraphNodeState::Now,
            ..Default::default()
        });
        frame(cx);
        after(std::time::Duration::from_millis(600), cx);
        assert_ne!(card("Implement", cx), at);
        // Moved by the person, it stays where they put it as more comes.
        press(Role::Button, "Zoom in", cx);
        let theirs = card("Implement", cx);
        held.borrow_mut().push(StepGraphStep {
            id: "review-2".into(),
            lane: "reviewer".into(),
            round: "r1".into(),
            label: "Review 2".into(),
            state: GraphNodeState::Next,
            ..Default::default()
        });
        frame(cx);
        after(std::time::Duration::from_millis(600), cx);
        assert_eq!(card("Implement", cx), theirs);
    }

    /// Where the marker of the round `r1` stands on screen, and where its strip does: left edges.
    fn marker(cx: &mut VisualTestContext) -> Option<(f32, f32)> {
        let nodes = crate::flow_test::nodes(cx);
        let at = nodes.iter().find(|node| {
            node.node.role() == Role::ListItem
                && format!("{:?}", node.path).contains("marker-at-r1")
        })?;
        let strip = nodes
            .iter()
            .find(|node| node.node.role() == Role::List && node.node.label() == Some("Started by"))
            .or_else(|| {
                nodes.iter().find(|node| {
                    node.node.role() == Role::List && format!("{:?}", node.path).contains("strip")
                })
            })?;
        Some((f32::from(at.bounds.left()), f32::from(strip.bounds.left())))
    }

    #[test]
    fn it_holds_a_rounds_marker_at_the_strips_edge_while_its_start_is_panned_off_and_the_rest_of_it_shows()
     {
        let mut app = app();
        let cx = fresh(&mut app);
        // Its line is right of the agents to begin with.
        let (at, strip) = marker(cx).expect("the marker");
        assert!(at > strip, "{at} {strip}");
        // Panned so its line is left of the agents, a card of it still in view.
        wheel(-400., 0., Modifiers::none(), cx);
        let (at, strip) = marker(cx).expect("the marker, held");
        assert_eq!(at, strip);
        // Panned past all of it, it is gone.
        wheel(-4000., 0., Modifiers::none(), cx);
        assert!(marker(cx).is_none());
    }
}

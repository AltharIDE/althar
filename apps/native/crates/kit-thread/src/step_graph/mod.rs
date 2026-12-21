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
//!
//! Not ported: the step's `<VisuallyHidden>, state` inside its label (its button is named with it), the `text`
//! override, `aria-describedby` of the keys.

pub mod layout;

use std::{collections::HashMap, rc::Rc};

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    control::{Pointer, focus_handle},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{
        Logo, picture,
        picture::Picture,
        vocabulary::GraphNodeState,
    },
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, HoverCard, ModelInfo, Model, OpenWith,
        Placement, Popover, Pressable, Tooltip,
    },
    theme::colour,
    ActiveTheme as _,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, canvas, div, px,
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

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StepGraphLane {
    pub id: SharedString,
    pub who: StepGraphWho,
    /// The task's lead works in it.
    pub lead: bool,
}

impl Default for StepGraphLane {
    fn default() -> StepGraphLane {
        StepGraphLane {
            id: SharedString::default(),
            who: StepGraphWho::default(),
            lead: false,
        }
    }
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
type OnRound = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// A task's steps as a graph.
#[derive(IntoElement)]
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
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
    focused: std::collections::HashSet<String>,
    /// Where the canvas is on screen, to take the wheel's point from.
    bounds_origin: (f64, f64),
    /// Each round's marker as measured: its width, and its "after"'s.
    ghosts: HashMap<String, (f64, f64)>,
}

/// What the canvas's handlers need of how it was drawn.
#[derive(Clone)]
struct Env {
    kept: Entity<Kept>,
    opened: Option<SharedString>,
    controlled: bool,
    on_open_change: Option<OnOpenChange>,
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
        if self.opened.is_some() {
            self.open_step(None, window, cx);
        }
        window.refresh();
    }

    fn open_step(&self, id: Option<SharedString>, window: &mut Window, cx: &mut App) {
        if !self.controlled {
            self.kept.update(cx, |kept, _| kept.own = id.clone());
        }
        if let Some(on) = &self.on_open_change {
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
        let (room, view, dragging) = {
            let kept = kept.read(cx);
            (kept.room, kept.view, kept.dragging)
        };
        let env = Env {
            kept: kept.clone(),
            opened: opened.clone(),
            controlled: self.open.is_some(),
            on_open_change: self.on_open_change.clone(),
        };

        let canvas_id: ElementId = (id.clone(), "canvas").into();
        let focus = focus_handle(&canvas_id, window, cx);
        let pointer = Pointer::read(&canvas_id, &focus, forced::Forced::default(), window, cx);

        let at = |x: f64| view.map_or(0., |view| view.x + x * view.k);
        let top = |y: f64| view.map_or(0., |view| view.y + y * view.k);
        let lane_of = |id: &str| self.lanes.iter().find(|lane| lane.id == id);

        let mut section = el(&STYLES, if dragging { "canvas dragging" } else { "canvas" })
            .tag("section")
            .pointer(pointer);
        if let Some(view) = view {
            section = section
                .style("--dots", px_of(DOTS * view.k))
                .style("--dots-x", px_of(view.x))
                .style("--dots-y", px_of(view.y));
        }
        // The canvas's size, as drawn.
        section = section.element(room_canvas(kept.clone()));

        if let Some(view) = view {
            // The lanes run the canvas's width, and the lines between rounds its height, whatever is in view.
            let mut under = el(&STYLES, "under").attr("aria-hidden", "true");
            for lane in &layout.lanes {
                under = under.child(
                    el(&STYLES, "lane")
                        .style("top", px_of(top(lane.y)))
                        .style("height", px_of(LANE * view.k)),
                );
            }
            for round in layout.rounds.iter().skip(1) {
                under = under.child(el(&STYLES, "line").style("left", px_of(at(round.x))));
            }
            section = section.child(under);

            // The world: the lines, and the cards.
            let theme = cx.theme().tokens;
            let svg = edges_svg(&layout, &theme);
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
                let mut item = el(&STYLES, "place")
                    .tag("li")
                    .on(div()
                        .id((id.clone(), SharedString::from(format!("place-{}", step.id))))
                        .role(Role::ListItem))
                    .style("left", px_of(place.x))
                    .style("top", px_of(place.y))
                    .style("width", px_of(CARD_W))
                    .style("height", px_of(CARD_H))
                    .observed();
                item = match &self.detail {
                    None => item.child(card.draw(None, window, cx)),
                    Some(detail) => {
                        let step_id = step.id.clone();
                        let content = detail(&step.id, window, cx);
                        let trigger_card = card;
                        let popover = Popover::new(
                            (id.clone(), SharedString::from(format!("popover-{}", step.id))),
                            OpenWith(Box::new(move |opening| {
                                (
                                    crate::part::lazy(move |window, cx| {
                                        trigger_card.draw(Some(opening), window, cx)
                                    })
                                    .into_any_element(),
                                    true,
                                )
                            })),
                            step.label.clone(),
                        )
                        .width(420.)
                        .open(opened.as_ref() == Some(&step.id))
                        .on_open_change({
                            let env = env.clone();
                            move |next, window, cx| {
                                env.open_step(next.then(|| step_id.clone()), window, cx)
                            }
                        })
                        .child(content);
                        item.element(popover)
                    }
                };
                cards = cards.child(item);
            }
            section = section.child(
                el(&STYLES, "world")
                    .style("width", px_of(layout.w))
                    .style("height", px_of(layout.h))
                    .style(
                        "transform",
                        format!("translate({}px, {}px) scale({})", view.x, view.y, view.k),
                    )
                    .child(
                        el(&STYLES, "edges")
                            .tag("svg")
                            .style("width", px_of(layout.w))
                            .style("height", px_of(layout.h))
                            .attr("aria-hidden", "true")
                            .element(Picture::new(svg)),
                    )
                    .child(cards),
            );

            // Where each round starts, held at the top as the canvas moves.
            let sizes: Vec<MarkerSize> = self
                .rounds
                .iter()
                .map(|round| {
                    let (marker, after) = kept
                        .read(cx)
                        .ghosts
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
                .map(|round| {
                    match layout.rounds.iter().find(|placed| placed.id == round.id) {
                        None => MarkerSpan { from: 0., w: 0. },
                        Some(span) => MarkerSpan {
                            from: at(span.x) - GUTTER,
                            w: span.w * view.k,
                        },
                    }
                })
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
                    id: (id.clone(), SharedString::from(format!("marker-{}", round.id))).into(),
                    round: round.clone(),
                    on_round: self.on_round.clone(),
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
                    .on(div()
                        .id((id.clone(), SharedString::from(format!("marker-at-{}", round.id))))
                        .role(Role::ListItem))
                    .observed()
                    .style("left", px_of(slot.left))
                    .style("width", px_of(MARKER_PAD + slot.width + 1.))
                    .child(marker.draw(window, cx)),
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
                    .element(measure_canvas(kept.clone(), key.clone(), false));
                if let Some(after) = &round.after {
                    marker = marker.child(
                        el(&STYLES, "after")
                            .tag("span")
                            .text(after.clone())
                            .element(measure_canvas(kept.clone(), key, true)),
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
            for placed in &layout.lanes {
                let Some(lane) = lane_of(&placed.id) else {
                    continue;
                };
                let mut name = el(&STYLES, "name")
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

        section = section.child(controls(&env, room, &layout, view, &id, window, cx));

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
            .on_scroll_wheel({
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

        el(&STYLES, "graph").child(section)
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
fn measure_canvas(kept: Entity<Kept>, key: String, after: bool) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let width = f64::from(f32::from(bounds.size.width));
            let now = kept.read(cx).ghosts.get(&key).copied().unwrap_or((0., 0.));
            let next = if after { (now.0, width) } else { (width, now.1) };
            if now != next {
                kept.update(cx, |kept, _| {
                    kept.ghosts.insert(key.clone(), next);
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
        GraphNodeState::Done => "card done",
        GraphNodeState::Now => "card now",
        GraphNodeState::Next => "card next",
        GraphNodeState::Added => "card added",
        GraphNodeState::Stopped => "card stopped",
        GraphNodeState::Waiting => "card waiting",
        GraphNodeState::Held => "card held",
        GraphNodeState::Proposed => "card proposed",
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
    fn draw(&self, opening: Option<althar_kit::primitives::Opening>, window: &mut Window, cx: &mut App) -> El {
        let step = &self.step;
        let mut classes = state_class(step.state).to_string();
        if self.opened {
            classes.push_str(" opened");
        }
        let classes: &'static str = Box::leak(classes.into_boxed_str());
        let mut top = el(&STYLES, "top").tag("span").child(
            el(&STYLES, "n")
                .tag("span")
                .text(format!("{:02}", self.n)),
        );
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
                .child(
                    el(&STYLES, "label")
                        .tag("span")
                        .text(step.label.clone()),
                )
                .child(foot)
        };
        if !self.interactive {
            return body(el(&STYLES, classes));
        }
        // Named by what it holds, as the web's button is: its label, its state, its number, its corner, who, its outcome.
        let who_name = match &self.who {
            StepGraphWho::Model { model } => model.short.clone(),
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
        let mut pressable = Pressable::new(self.id.clone(), name, forced::take(Kind::new("button")));
        if let Some(opening) = opening {
            // Tabbed to, a card is brought into view: the person's move, which the canvas then keeps.
            let now = opening.focus.is_focused(window);
            let was = self.env.kept.read(cx).focused.contains(step.id.as_ref());
            if now != was {
                self.env.kept.update(cx, |kept, _| {
                    if now {
                        kept.focused.insert(step.id.to_string());
                        if let (Some(room), Some(view)) = (self.room, kept.view) {
                            kept.moved = true;
                            kept.view = Some(showing(view, &self.place, room, 24.));
                        }
                    } else {
                        kept.focused.remove(step.id.as_ref());
                    }
                });
                window.refresh();
            }
            pressable.focus = Some(opening.focus);
            pressable.expanded = opening.expanded;
            pressable.description = opening.description;
        }
        let (root, pointer) = pressable.build(window, cx);
        // A press on a card is no drag of the canvas.
        let root = root
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        body(
            el(&STYLES, classes)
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
struct Marker {
    id: ElementId,
    round: StepGraphRound,
    on_round: Option<OnRound>,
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
        if self.on_round.is_some() {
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
        let (id, on_round, round_id) = (self.id.clone(), self.on_round, round.id.clone());
        let trigger = OpenWith(Box::new(move |opening| {
            (
                crate::part::lazy(move |window, cx| match on_round {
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
                    Some(on) => {
                        let described = (title != name).then(|| title.clone());
                        let (pressable, forced) = (
                            |focus| Pressable {
                                focus: Some(focus),
                                description: described,
                                on_click: Some(Rc::new(move |_, window, cx| {
                                    on(&round_id, window, cx)
                                })),
                                ..Pressable::new(id.clone(), name, forced::take(Kind::new("button")))
                            },
                            (),
                        );
                        let _ = forced;
                        let (root, pointer) = pressable(opening.focus.clone()).build(window, cx);
                        face(
                            el(&STYLES, "marker")
                                .tag("button")
                                .attr("title", title)
                                .id(id.clone())
                                .pointer(pointer)
                                .on(root.on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation()
                                }))
                                .finish(|marker| marker.observe().into_any_element()),
                        )
                        .into_any_element()
                    }
                })
                .into_any_element(),
                true,
            )
        }));
        el(&STYLES, "")
            .element(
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
    let button = |name: &'static str, label: &'static str, aria: Option<&'static str>, on: Rc<dyn Fn(&mut Window, &mut App)>| {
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
        Rc::new(move |window: &mut Window, cx: &mut App| zoom(&env, room, 1. / STEP_ZOOM, window, cx))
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

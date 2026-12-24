//! `thread/Graph`: how a task's graph changes, in the thread. A change inside what the run may already do applies at
//! once and says so in one line ([`GraphChanged`]); for a few seconds it can be undone, and the nodes it adds are held
//! until then. A change that needs more than the run was given waits for you ([`GraphProposal`], an ask). The nodes
//! are drawn as [`GraphStrip`], and each one's mark as [`graph_mark`].
//!
//! What the engine does not draw: the Undo button's time left, which runs down under it as `scaleX` of its `::after`
//! (the number beside it is). The count starts when the line is first on screen (`dom::on_screen`) and holds while
//! the pointer is on the row; a focus within the row holds it on the web too, which is not read here yet.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use althar_kit::{
    css::{El, Module, el},
    dom::{Rhythm, on_screen::on_screen},
    foundations::{
        Icon, IconName,
        vocabulary::{AllowedBy, GraphAnswer, GraphNodeState},
    },
    motion,
    primitives::{
        AskAnswered, AskCard, AskFoot, AskNote, Button, ButtonSize, ButtonVariant, Disclosure,
        Fold, KeyValues, Model, ModelInfo, VisuallyHidden,
    },
};
use althar_words::{Part, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use serde::Deserialize;

use crate::{part::IntoEl, step::step_more};

static STYLES: Module = Module::new("thread/Graph/Graph.module.css");

/// One node of a task's graph.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GraphNode {
    pub id: SharedString,
    pub label: SharedString,
    pub state: GraphNodeState,
}

/// A step's mark, wherever a task's steps are drawn: done, a check; at work, a cobalt dot; waiting on you, a violet
/// one; waiting for an agent, held; added or proposed by a change, a plus, in your colour where it waits for your
/// say; a stopped attempt, hollow; to come, nothing.
pub fn graph_mark(state: GraphNodeState) -> Option<El> {
    let icon = |name: IconName, size: f32| El::new().tag("svg").styling(Icon::new(name).size(size));
    Some(match state {
        GraphNodeState::Done => icon(IconName::Check, 9.),
        GraphNodeState::Now => el(&STYLES, "dot").tag("span").attr("aria-hidden", "true"),
        GraphNodeState::Waiting => el(&STYLES, "dot dotYou")
            .tag("span")
            .attr("aria-hidden", "true"),
        GraphNodeState::Held => icon(IconName::Hold, 9.),
        GraphNodeState::Stopped => icon(IconName::Square, 8.),
        GraphNodeState::Added => icon(IconName::Plus, 9.),
        GraphNodeState::Proposed => el(&STYLES, "you")
            .tag("svg")
            .styling(Icon::new(IconName::Plus).size(9.)),
        GraphNodeState::Next => return None,
    })
}

fn node_class(state: GraphNodeState) -> &'static str {
    match state {
        GraphNodeState::Done => "node done",
        GraphNodeState::Now => "node now",
        GraphNodeState::Next => "node next",
        GraphNodeState::Added => "node added",
        GraphNodeState::Stopped => "node stopped",
        GraphNodeState::Waiting => "node waiting",
        GraphNodeState::Held => "node held",
        GraphNodeState::Proposed => "node proposed",
    }
}

/// The task's nodes in a row. Added nodes are dashed until they run; a stopped attempt stays, hollow.
#[derive(IntoElement)]
pub struct GraphStrip {
    id: ElementId,
    nodes: Vec<GraphNode>,
}

impl GraphStrip {
    pub fn new(id: impl Into<ElementId>, nodes: Vec<GraphNode>) -> GraphStrip {
        GraphStrip {
            id: id.into(),
            nodes,
        }
    }
}

impl RenderOnce for GraphStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for GraphStrip {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.graph_strip;
        let state_word = |state: GraphNodeState| match state {
            GraphNodeState::Done => t.state.done,
            GraphNodeState::Stopped => t.state.stopped,
            GraphNodeState::Next => t.state.next,
            GraphNodeState::Now => t.state.now,
            GraphNodeState::Added => t.state.added,
            GraphNodeState::Held => t.state.held,
            GraphNodeState::Waiting => t.state.waiting,
            GraphNodeState::Proposed => t.state.proposed,
        };
        let mut strip = el(&STYLES, "strip")
            .tag("ol")
            .attr("aria-label", t.label)
            .on(div()
                .id((self.id.clone(), "strip"))
                .role(Role::List)
                .aria_label(t.label))
            .observed();
        for (at, node) in self.nodes.into_iter().enumerate() {
            let mut item = el(&STYLES, "item").tag("li").on(div()
                .id((self.id.clone(), format!("node-{at}")))
                .role(Role::ListItem));
            if at > 0 {
                item = item.child(el(&STYLES, "edge").tag("i").attr("aria-hidden", "true"));
            }
            let mut shown = el(&STYLES, node_class(node.state)).tag("span");
            if let Some(mark) = graph_mark(node.state) {
                shown = shown.child(mark);
            }
            item = item.child(
                shown
                    .text(node.label)
                    .element(VisuallyHidden::new(format!(", {}", state_word(node.state)))),
            );
            strip = strip.child(item.observed());
        }
        strip
    }
}

/// Who changed the graph: the lead, with its reason, or one of the project's rules.
#[derive(Clone, Debug, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "one is held while it is made, then used"
)]
pub enum GraphCause {
    Lead { lead: ModelInfo, why: SharedString },
    Rule { rule: SharedString },
}

impl GraphCause {
    /// As a story's data says it: `{ by: 'lead', lead, why }` or `{ by: 'rule', rule }`.
    pub fn of(by: AllowedBy, lead: Option<ModelInfo>, why: &str, rule: &str) -> GraphCause {
        match by {
            AllowedBy::Lead => GraphCause::Lead {
                lead: lead.unwrap_or_default(),
                why: why.to_owned().into(),
            },
            AllowedBy::Rule => GraphCause::Rule {
                rule: rule.to_owned().into(),
            },
        }
    }
}

type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// How long Undo is offered, and how it counts down: pure, so it is held without a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Countdown {
    pub left: u32,
    /// The line has been on screen.
    pub seen: bool,
    pub undone: bool,
    /// The pointer or the focus is in the row.
    pub held: bool,
}

impl Countdown {
    /// Whether a second goes by now: seen, not undone, not held, and some left.
    pub fn ticking(&self) -> bool {
        self.seen && !self.undone && !self.held && self.left > 0
    }

    /// A second goes by.
    pub fn tick(&mut self) {
        if self.ticking() {
            self.left -= 1;
        }
    }

    /// Whether Undo is offered: it can be, it has time, and it was not taken.
    pub fn offered(&self, can: bool, settled: bool) -> bool {
        can && !settled && self.left > 0 && !self.undone
    }
}

/// A graph change that applied without asking: one line, which opens to what changed and why; Undo for a few
/// seconds, counted from when you first see it. The count holds while you point at the line, so it never runs out
/// under your hand.
#[derive(IntoElement)]
pub struct GraphChanged {
    id: ElementId,
    rev: u32,
    summary: SharedString,
    nodes: Vec<GraphNode>,
    ops: Vec<SharedString>,
    cause: GraphCause,
    project: SharedString,
    settled: bool,
    undo_for: u32,
    on_undo: Option<Then>,
    open: Option<bool>,
    default_open: bool,
    on_open_change: Option<OnOpenChange>,
}

impl GraphChanged {
    /// `rev` is the graph's revision after the change; `summary` the change, in a line.
    pub fn new(
        id: impl Into<ElementId>,
        rev: u32,
        summary: impl Into<SharedString>,
        nodes: Vec<GraphNode>,
        ops: Vec<SharedString>,
        cause: GraphCause,
        project: impl Into<SharedString>,
    ) -> GraphChanged {
        GraphChanged {
            id: id.into(),
            rev,
            summary: summary.into(),
            nodes,
            ops,
            cause,
            project: project.into(),
            settled: false,
            undo_for: 10,
            on_undo: None,
            open: None,
            default_open: false,
            on_open_change: None,
        }
    }

    /// Past the time to undo, as the consumer knows it.
    pub fn settled(mut self, settled: bool) -> GraphChanged {
        self.settled = settled;
        self
    }

    /// Seconds the change can be undone for, once seen.
    pub fn undo_for(mut self, seconds: u32) -> GraphChanged {
        self.undo_for = seconds;
        self
    }

    /// Undo the change. Without it, there is no Undo.
    pub fn on_undo(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> GraphChanged {
        self.on_undo = Some(Rc::new(on));
        self
    }

    pub fn open(mut self, open: bool) -> GraphChanged {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> GraphChanged {
        self.default_open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> GraphChanged {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for GraphChanged {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// What a change keeps: its countdown, and whether a tick is already waited for.
struct Kept {
    count: Countdown,
    waiting: bool,
    /// When it was last drawn unseen: the frame that says it shows is drawn a frame before that is heard.
    drawn: Option<Instant>,
}

impl IntoEl for GraphChanged {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.graph_changed;
        let id = self.id;
        let (undo_for, settled) = (self.undo_for, self.settled);
        let kept = window.use_keyed_state((id.clone(), "graph-changed"), cx, move |_, _| Kept {
            count: Countdown {
                left: undo_for,
                seen: false,
                undone: false,
                held: false,
            },
            waiting: false,
            drawn: None,
        });
        // The time to undo starts when the line is first on screen, not when it arrives.
        let watch = on_screen((id.clone(), "row-seen"), window, cx);
        if watch.shows && !settled && !kept.read(cx).count.seen {
            kept.update(cx, |kept, _| kept.count.seen = true);
        }
        let count = {
            let mut count = kept.read(cx).count;
            if settled {
                count.left = 0;
            }
            count
        };
        if count.ticking() && !kept.read(cx).waiting {
            kept.update(cx, |kept, _| kept.waiting = true);
            let heard = kept.update(cx, |kept, _| kept.drawn.take());
            let late = heard.map_or(Duration::ZERO, |drawn| {
                motion::now(cx).saturating_duration_since(drawn)
            });
            let second = Duration::from_secs(1) - late.min(Duration::from_millis(17));
            let kept = kept.downgrade();
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(second).await;
                    cx.update(|window, cx| {
                        if let Some(kept) = kept.upgrade() {
                            kept.update(cx, |kept, _| {
                                kept.waiting = false;
                                kept.count.tick();
                            });
                        }
                        window.refresh();
                    })
                    .ok();
                })
                .detach();
        }
        if !count.seen {
            let now = motion::now(cx);
            kept.update(cx, |kept, _| kept.drawn = Some(now));
        }
        let can_undo = count.offered(self.on_undo.is_some(), false);
        let undone = count.undone;
        let rev = if undone {
            self.rev.saturating_sub(1)
        } else {
            self.rev
        };

        let row_id: ElementId = (id.clone(), "row").into();
        let mut row = el(&STYLES, "row")
            .on(div().id(row_id.clone()).on_hover({
                let kept = kept.clone();
                move |hovered, window, cx| {
                    kept.update(cx, |kept, _| kept.count.held = *hovered);
                    window.refresh();
                }
            }))
            .finish({
                let watch = watch.clone();
                move |row| watch.watch(1., row).into_any_element()
            })
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Branch).size(11.)),
            )
            .child(
                el(&STYLES, "title")
                    .tag("span")
                    .text(if undone { t.undone } else { t.changed }),
            )
            .child(
                el(&STYLES, "summary")
                    .tag("span")
                    .text(format!("· {}", self.summary)),
            )
            .child(
                el(&STYLES, "rev")
                    .tag("span")
                    .text(format!("· {}", t.rev(f64::from(rev)))),
            )
            .element(step_more((id.clone(), "more"), t.detail))
            .child(el(&STYLES, "line").tag("span").attr("aria-hidden", "true"));
        if can_undo {
            let (on, kept) = (self.on_undo.clone(), kept.clone());
            let share = count.left as f32 / undo_for.max(1) as f32;
            row = row.child(
                el(&STYLES, "undo")
                    .style("--left", format!("{share}"))
                    .element(
                        Button::new((id.clone(), "undo"), t.undo)
                            .size(ButtonSize::Small)
                            .on_click(move |_, window, cx| {
                                kept.update(cx, |kept, _| kept.count.undone = true);
                                if let Some(on) = &on {
                                    on(window, cx);
                                }
                                window.refresh();
                            })
                            .content(
                                El::new().tag("span").text(t.undo).child(
                                    el(&STYLES, "left")
                                        .tag("span")
                                        .attr("aria-hidden", "true")
                                        .text(t.left(f64::from(count.left))),
                                ),
                            ),
                    ),
            );
        }

        let ops_id = id.clone();
        let ops = self.ops.into_iter().enumerate().fold(
            el(&STYLES, "ops")
                .tag("ul")
                .on(div().id((id.clone(), "ops")).role(Role::List))
                .observed(),
            |ops, (at, op)| {
                ops.child(
                    El::new()
                        .tag("li")
                        .on(div()
                            .id((ops_id.clone(), format!("op-{at}")))
                            .role(Role::ListItem))
                        .observed()
                        .text(op),
                )
            },
        );
        let mut why = el(&STYLES, "why").tag("p");
        why = match self.cause {
            GraphCause::Rule { rule } => why.text(t.by_rule(&rule, &self.project)),
            GraphCause::Lead { lead, why: reason } => {
                let model = Model::new((id.clone(), "lead"), lead).short(true);
                t.by_model(model, &reason)
                    .into_iter()
                    .fold((why, true), |(why, _), part| match part {
                        Part::Words(words) => (why.text(words.to_string()), true),
                        Part::Item(model) => (why.inline(model), true),
                    })
                    .0
            }
        };
        let body = el(&STYLES, "body")
            .child(GraphStrip::new((id.clone(), "strip"), self.nodes).into_el(window, cx))
            .child(ops)
            .child(why);

        let (controlled, on) = (self.open, self.on_open_change);
        let default_open = self.default_open;
        el(&STYLES, if undone { "changed undone" } else { "changed" })
            .attr("data-rhythm", Rhythm::Change.name())
            .child(row)
            .element(Fold::new().child(body))
            .on(div().id((id.clone(), "changed")))
            .finish(move |host| {
                let mut disclosure = Disclosure::new(id)
                    .default_open(default_open)
                    .on_open_change(move |next, window, cx| {
                        if let Some(on) = &on {
                            on(next, window, cx);
                        }
                    });
                if let Some(open) = controlled {
                    disclosure = disclosure.open(open);
                }
                disclosure.child(host).into_any_element()
            })
    }
}

type OnAnswer = Rc<dyn Fn(GraphAnswer, &mut Window, &mut App)>;

/// A graph change that needs more than the run was given waits for you, as an ask.
#[derive(IntoElement)]
pub struct GraphProposal {
    id: ElementId,
    by: ModelInfo,
    what: SharedString,
    nodes: Vec<GraphNode>,
    needs: SharedString,
    budget: SharedString,
    answer: Option<Option<GraphAnswer>>,
    default_answer: Option<GraphAnswer>,
    on_answer: Option<OnAnswer>,
    on_undo: Option<OnAnswer>,
}

impl GraphProposal {
    /// `by` proposes `what`; it `needs` something the run was not given and costs `budget`.
    pub fn new(
        id: impl Into<ElementId>,
        by: ModelInfo,
        what: impl Into<SharedString>,
        nodes: Vec<GraphNode>,
        needs: impl Into<SharedString>,
        budget: impl Into<SharedString>,
    ) -> GraphProposal {
        GraphProposal {
            id: id.into(),
            by,
            what: what.into(),
            nodes,
            needs: needs.into(),
            budget: budget.into(),
            answer: None,
            default_answer: None,
            on_answer: None,
            on_undo: None,
        }
    }

    /// The answer, when the consumer holds it: none for not yet answered.
    pub fn answer(mut self, answer: Option<GraphAnswer>) -> GraphProposal {
        self.answer = Some(answer);
        self
    }

    /// Start already answered, when the component holds the answer.
    pub fn default_answer(mut self, answer: Option<GraphAnswer>) -> GraphProposal {
        self.default_answer = answer;
        self
    }

    pub fn on_answer(
        mut self,
        on: impl Fn(GraphAnswer, &mut Window, &mut App) + 'static,
    ) -> GraphProposal {
        self.on_answer = Some(Rc::new(on));
        self
    }

    /// Take the answer back. Without it there is no Undo.
    pub fn on_undo(
        mut self,
        on: impl Fn(GraphAnswer, &mut Window, &mut App) + 'static,
    ) -> GraphProposal {
        self.on_undo = Some(Rc::new(on));
        self
    }
}

impl IntoEl for GraphProposal {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        El::new().element(self)
    }
}

/// What a proposal keeps: its answer, where nothing outside says, and whether it was answered here.
struct Answered {
    answer: Option<GraphAnswer>,
    here: bool,
}

impl RenderOnce for GraphProposal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.thread.graph_proposal;
        let id = self.id.clone();
        let default_answer = self.default_answer;
        let kept =
            window.use_keyed_state((id.clone(), "graph-proposal"), cx, move |_, _| Answered {
                answer: default_answer,
                here: false,
            });
        let controlled = self.answer.is_some();
        let answer = match self.answer {
            Some(answer) => answer,
            None => kept.read(cx).answer,
        };
        if let Some(answer) = answer {
            let said = match answer {
                GraphAnswer::Apply => t.said.apply,
                GraphAnswer::Keep => t.said.keep,
            };
            let mut line = AskAnswered::new(id, said)
                .denied(answer == GraphAnswer::Keep)
                .undo(t.undo)
                .focus_on_mount(kept.read(cx).here);
            if let Some(on_undo) = self.on_undo {
                line = line.on_undo(move |window, cx| {
                    kept.update(cx, |kept, _| {
                        kept.here = false;
                        if !controlled {
                            kept.answer = None;
                        }
                    });
                    on_undo(answer, window, cx);
                    window.refresh();
                });
            }
            return line
                .child(AskNote::new(format!("· {}", self.what)))
                .into_any_element();
        }
        let give = |answer: GraphAnswer| {
            let (kept, on) = (kept.clone(), self.on_answer.clone());
            move |_: &_, window: &mut Window, cx: &mut App| {
                if let Some(on) = &on {
                    on(answer, window, cx);
                }
                kept.update(cx, |kept, _| {
                    kept.here = true;
                    if !controlled {
                        kept.answer = Some(answer);
                    }
                });
                window.refresh();
            }
        };
        let who = {
            let model = Model::new((id.clone(), "by"), self.by).short(true);
            t.proposes(model).into_iter().fold(
                div().flex().items_center().gap(px(5.)),
                |who, part| match part {
                    Part::Words(words) => who.child(SharedString::from(words.trim().to_owned())),
                    Part::Item(model) => who.child(model),
                },
            )
        };
        let strip: AnyElement = {
            let strip = GraphStrip::new((id.clone(), "strip"), self.nodes);
            el(&STYLES, "proposal").element(strip).into_any_element()
        };
        AskCard::new(id.clone(), IconName::Branch, t.kicker)
            .who(who)
            .what(self.what)
            .child(strip)
            .child(
                KeyValues::new([
                    (SharedString::from(t.needs), self.needs.into_any_element()),
                    (SharedString::from(t.budget), self.budget.into_any_element()),
                ])
                .key_width(64.),
            )
            .child(
                AskFoot::new()
                    .child(
                        Button::new((id.clone(), "apply"), t.apply)
                            .variant(ButtonVariant::Signal)
                            .on_click(give(GraphAnswer::Apply)),
                    )
                    .child(
                        Button::new((id, "keep"), t.keep)
                            .variant(ButtonVariant::Quiet)
                            .on_click(give(GraphAnswer::Keep)),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(left: u32) -> Countdown {
        Countdown {
            left,
            seen: true,
            undone: false,
            held: false,
        }
    }

    #[test]
    fn it_counts_down_a_second_at_a_time_once_seen() {
        let mut one = count(2);
        one.tick();
        assert_eq!(one.left, 1);
        one.tick();
        one.tick();
        assert_eq!(one.left, 0);
        assert!(!one.ticking());
    }

    #[test]
    fn it_holds_while_unseen_held_or_undone() {
        for held in [
            Countdown {
                seen: false,
                ..count(5)
            },
            Countdown {
                held: true,
                ..count(5)
            },
            Countdown {
                undone: true,
                ..count(5)
            },
        ] {
            let mut held = held;
            held.tick();
            assert_eq!(held.left, 5);
        }
    }

    #[test]
    fn undo_is_offered_while_there_is_time_and_it_was_not_taken() {
        assert!(count(3).offered(true, false));
        assert!(!count(3).offered(false, false));
        assert!(!count(3).offered(true, true));
        assert!(!count(0).offered(true, false));
        assert!(
            !Countdown {
                undone: true,
                ..count(3)
            }
            .offered(true, false)
        );
    }
}

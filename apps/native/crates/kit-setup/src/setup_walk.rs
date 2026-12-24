//! `setup/SetupWalk`: what a walk that sets something up is made of. The board ([`SetupBoard`]): what is here and
//! what is being added, joined by a line drawn as the connection stands, pencilled until it's found. The fields the
//! person gives ([`SetupField`], [`SetupMethod`]). And its steps as they go ([`SetupSteps`]), with what one asks or
//! where it stopped under it ([`SetupCommand`], [`SetupFailed`], [`SetupHostKey`]).
//!
//! The board's line is painted beside its `El`, as the relay's are ([`crate::relay`]): the engine doesn't draw an
//! `<svg>`'s lines. What travels along the line stands still, as an
//! infinite animation does where it starts.

use std::cell::Cell;
use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    foundations::{Icon, IconName},
    motion::page_turn::PageTurn,
    observe::{Observe as _, still_copy},
    primitives::{
        AskCard, Code, CopyButton, Field, Problem, ProblemSize, Segmented, SegmentedOption,
        Spinner, SpinnerSize,
    },
    theme::colour,
};
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, canvas,
    div, fill, point, prelude::FluentBuilder as _, px, size,
};
use serde::Deserialize;

use crate::relay::stroke;

static STYLES: Module = Module::new("setup/SetupWalk/SetupWalk.module.css");

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// How a connection being set up stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SetupStage {
    Intro,
    Setup,
    Empty,
    #[default]
    Draft,
    Checking,
    Refused,
    Found,
    Connecting,
    Connected,
}

impl SetupStage {
    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            SetupStage::Intro => "intro",
            SetupStage::Setup => "setup",
            SetupStage::Empty => "empty",
            SetupStage::Draft => "draft",
            SetupStage::Checking => "checking",
            SetupStage::Refused => "refused",
            SetupStage::Found => "found",
            SetupStage::Connecting => "connecting",
            SetupStage::Connected => "connected",
        }
    }
}

/// What is here already: the board's first card.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SetupBoardHere {
    pub icon: IconName,
    pub name: SharedString,
    #[serde(default, rename = "where")]
    pub place: Option<SharedString>,
}

/// What is being added: the board's second card.
pub struct SetupBoardThere {
    pub icon: IconName,
    /// Its name, or what stands in for one not given yet (`unnamed`, drawn faint).
    pub name: SharedString,
    pub unnamed: bool,
    /// Where it is, in mono; none for no line. `nowhere`: what stands in for it, drawn faint.
    pub place: Option<SharedString>,
    pub nowhere: bool,
    /// Found: inked in, no longer in pencil.
    pub found: bool,
    /// Beside its name: how it stands, once it's connected.
    pub aside: Option<AnyElement>,
    /// Under its name, always: what it will hold.
    pub under: Option<AnyElement>,
    /// What finding it shows, unfolding under its name while `revealed`.
    pub reveal: Option<AnyElement>,
    pub revealed: bool,
}

impl SetupBoardThere {
    pub fn new(icon: IconName, name: impl Into<SharedString>) -> SetupBoardThere {
        SetupBoardThere {
            icon,
            name: name.into(),
            unnamed: false,
            place: None,
            nowhere: false,
            found: false,
            aside: None,
            under: None,
            reveal: None,
            revealed: false,
        }
    }
}

/// What is here and what is being added, joined by a line drawn as the connection stands.
#[derive(IntoElement)]
pub struct SetupBoard {
    id: ElementId,
    stage: SetupStage,
    /// How it's made, over the line: ssh, https.
    how: SharedString,
    here: SetupBoardHere,
    there: SetupBoardThere,
    turning: Option<(PageTurn, Box<SetupBoard>)>,
}

/// How much shows of a board drawn over another as one page turns into the next: its two cards, and the line between them.
#[derive(Clone, Copy)]
struct Shows {
    here: f32,
    there: f32,
    wire: f32,
    /// How tall the second card is on its way, once both boards' have been laid out.
    tall: Option<f32>,
}

/// How tall the second card was and is to be, as each board lays its own out in the first frame of a turn, where
/// neither is given a height and the new one isn't seen yet.
#[derive(Default)]
struct Heights {
    /// How far the turn they are of was, as last drawn: less again is another.
    elapsed: std::time::Duration,
    was: Rc<Cell<Option<f32>>>,
    is: Rc<Cell<Option<f32>>>,
}

impl SetupBoard {
    pub fn new(
        id: impl Into<ElementId>,
        stage: SetupStage,
        how: impl Into<SharedString>,
        here: SetupBoardHere,
        there: SetupBoardThere,
    ) -> SetupBoard {
        SetupBoard {
            id: id.into(),
            stage,
            how: how.into(),
            here,
            there,
            turning: None,
        }
    }

    /// The board `was` another on the page before: its cards cross over, solid throughout, and its line goes before
    /// this one's comes.
    pub fn turning(mut self, turning: Option<(PageTurn, SetupBoard)>) -> SetupBoard {
        self.turning = turning.map(|(turn, was)| (turn, Box::new(was)));
        self
    }
}

/// The line between the two cards: the web's `<svg class={s.line}>`, and what stands at its middle.
fn wire(id: &ElementId, stage: SetupStage, how: SharedString, cx: &App) -> El {
    let theme = cx.theme().tokens;
    let broken = stage == SetupStage::Refused;
    let (ink, solid) = match stage {
        SetupStage::Checking => (colour(theme.live), false),
        SetupStage::Found => (colour(theme.t_3), true),
        // `color-mix(in srgb, var(--live) 40%, transparent)`.
        SetupStage::Connecting | SetupStage::Intro => (colour(theme.live).opacity(0.4), true),
        SetupStage::Connected => (colour(theme.live), true),
        SetupStage::Refused => (colour(theme.danger), true),
        _ => (colour(theme.t_4), false),
    };
    let comet = matches!(stage, SetupStage::Connecting | SetupStage::Intro);
    let live = colour(theme.live);
    el(&STYLES, "wire")
        .attr("data-part", "wire")
        .attr("aria-hidden", "true")
        .child(el(&STYLES, "how").tag("span").text(how))
        .child(
            el(&STYLES, "line").tag("svg").element(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        if broken {
                            stroke(bounds, (0., 0.4), ink, solid, window);
                            stroke(bounds, (0.6, 1.), ink, solid, window);
                        } else {
                            stroke(bounds, (0., 1.), ink, solid, window);
                        }
                        if comet {
                            // `.comet` where its `travel` starts: its round end's half at the line's start.
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(bounds.origin.x, bounds.origin.y + px(5.)),
                                    size(px(1.), px(2.)),
                                ),
                                live,
                            ));
                        }
                    },
                )
                .size_full(),
            ),
        )
        .child(el(&STYLES, "node").tag("span").map(|node| match stage {
            SetupStage::Checking => {
                node.element(Spinner::new(sub(id, "checking")).size(SpinnerSize::Small))
            }
            SetupStage::Refused => node.glyph(Icon::new(IconName::Close).size(11.)),
            SetupStage::Connected => node.glyph(Icon::new(IconName::Check).size(12.)),
            _ => node,
        }))
}

impl RenderOnce for SetupBoard {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let heights =
            window.use_keyed_state(sub(&self.id, "heights"), cx, |_, _| Heights::default());
        let Some((turn, was)) = self.turning.take() else {
            heights.update(cx, |heights, _| *heights = Heights::default());
            return self.drawn(None, cx).into_any_element();
        };
        let (from, to) = heights.update(cx, |heights, _| {
            if turn.elapsed() < heights.elapsed {
                *heights = Heights::default();
            }
            heights.elapsed = turn.elapsed();
            (heights.was.clone(), heights.is.clone())
        });
        let tall = (from.get().zip(to.get())).map(|(from, to)| turn.moves(from, to));
        let words = turn.words();
        let old = Shows {
            here: 1.,
            // Under a card in pencil, which has no paper to cover it, it goes as that comes.
            there: match self.there.found {
                true => 1.,
                false => 1. - turn.over(),
            },
            wire: words.0,
            tall,
        };
        let new = Shows {
            here: turn.over(),
            there: turn.over(),
            wire: words.1,
            tall,
        };
        // The paper both stand on, then what was on it, then what is.
        let ground = el(&STYLES, "board").style("height", "100%");
        let was = div().id("was").child(was.drawn(Some((old, from)), cx));
        div()
            .relative()
            .child(div().absolute().inset_0().child(ground))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .child(still_copy(was.into_any_element())),
            )
            .child(self.drawn(Some((new, to)), cx))
            .into_any_element()
    }
}

impl SetupBoard {
    /// The board; with `shows`, without its paper, so what is under it is seen through what hasn't come yet.
    /// Where the second card has no height given it, what it is laid out at is kept in `shows`' cell.
    fn drawn(self, shows: Option<(Shows, Rc<Cell<Option<f32>>>)>, cx: &App) -> El {
        let (shows, laid) = shows.unzip();
        let (here, there) = (self.here, self.there);
        let faded = |part: El, shows: Option<f32>| match shows {
            Some(shows) => part.style("opacity", shows.to_string()),
            None => part,
        };
        el(&STYLES, "board")
            .attr("data-stage", self.stage.as_str())
            .id(self.id.clone())
            .when(shows.is_some(), |board| {
                board
                    .style("background", "none")
                    .style("box-shadow", "none")
            })
            .child(
                faded(el(&STYLES, "card"), shows.map(|shows| shows.here))
                    .attr("data-part", "here")
                    .child(
                        el(&STYLES, "glyph")
                            .tag("span")
                            .glyph(Icon::new(here.icon).size(15.)),
                    )
                    .child(
                        el(&STYLES, "words")
                            .tag("span")
                            .child(el(&STYLES, "name").tag("span").text(here.name))
                            .when_some(here.place, |words, place| {
                                words.child(el(&STYLES, "where").tag("span").text(place))
                            }),
                    ),
            )
            .child(faded(
                wire(&self.id, self.stage, self.how, cx),
                shows.map(|shows| shows.wire),
            ))
            .child(
                faded(el(&STYLES, "card"), shows.map(|shows| shows.there))
                    .attr("data-part", "there")
                    .when_some(shows.and_then(|shows| shows.tall), |card, tall| {
                        card.style("height", format!("{tall}px"))
                            .style("overflow", "hidden")
                    })
                    .when_some(
                        laid.filter(|_| shows.is_some_and(|shows| shows.tall.is_none())),
                        |card, laid| {
                            card.element(
                                canvas(
                                    move |bounds, _, _| {
                                        laid.set(Some(f32::from(bounds.size.height)));
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .size_full(),
                            )
                        },
                    )
                    // Found, it has no outline (`outline-style` is `none` but for the pencilled card), which the
                    // engine draws all the same once the refused stage gives it a colour: said here as it is.
                    .when(there.found, |card| {
                        card.attr("data-found", "true").style("outline", "none")
                    })
                    .child(
                        el(&STYLES, "head")
                            .child(
                                el(&STYLES, "glyph")
                                    .tag("span")
                                    .glyph(Icon::new(there.icon).size(15.)),
                            )
                            .child(
                                el(&STYLES, "words")
                                    .tag("span")
                                    .child(
                                        el(&STYLES, "name")
                                            .tag("span")
                                            .when(there.unnamed, |name| {
                                                name.attr("data-empty", "true")
                                            })
                                            .text(there.name),
                                    )
                                    .when_some(there.place, |words, place| {
                                        words.child(
                                            el(&STYLES, "where")
                                                .tag("span")
                                                .when(there.nowhere, |place| {
                                                    place.attr("data-empty", "true")
                                                })
                                                .text(place),
                                        )
                                    }),
                            )
                            .when_some(there.aside, |head, aside| head.element(aside)),
                    )
                    .when_some(there.under, |card, under| card.element(under))
                    .when_some(there.reveal, |card, reveal| {
                        card.child(
                            el(&STYLES, "reveal")
                                .when(there.revealed, |reveal| reveal.attr("data-on", "true"))
                                .child(el(&STYLES, "revealInner").element(reveal)),
                        )
                    }),
            )
    }
}

/// A field of a walk: its label over it, and under it what to give, or what's wrong with what was given.
#[derive(IntoElement)]
pub struct SetupField {
    id: ElementId,
    label: SharedString,
    help: Option<SharedString>,
    problem: Option<SharedString>,
    mono: bool,
    field: Field,
}

impl SetupField {
    /// `field` is the field itself, as the consumer makes it (its value, its placeholder, what it says of a change).
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        field: Field,
    ) -> SetupField {
        SetupField {
            id: id.into(),
            label: label.into(),
            help: None,
            problem: None,
            mono: false,
            field,
        }
    }

    /// Under it: what to give.
    pub fn help(mut self, help: impl Into<SharedString>) -> SetupField {
        self.help = Some(help.into());
        self
    }

    /// Under it in its place: what's wrong with what was given.
    pub fn problem(mut self, problem: impl Into<SharedString>) -> SetupField {
        self.problem = Some(problem.into());
        self
    }

    /// An address or a command, set as code.
    pub fn mono(mut self, mono: bool) -> SetupField {
        self.mono = mono;
        self
    }
}

impl RenderOnce for SetupField {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let wrong = self.problem.is_some();
        let said = self.problem.clone().or(self.help.clone());
        let mut field = self.field.aria_label(self.label.to_string()).invalid(wrong);
        if let Some(said) = &said {
            field = field.description(said.clone());
        }
        el(&STYLES, "field")
            .child(el(&STYLES, "label").tag("label").text(self.label))
            .child(el(&STYLES, if self.mono { "mono" } else { "" }).styling(field))
            .map(|part| match (self.problem, self.help) {
                (Some(problem), _) => part.element(
                    Problem::new(sub(&self.id, "under"), problem).size(ProblemSize::Small),
                ),
                (None, Some(help)) => part.child(el(&STYLES, "help").tag("p").text(help)),
                (None, None) => part,
            })
    }
}

/// How the thing is added, where there is more than one way: a segmented control across the walk.
#[derive(IntoElement)]
pub struct SetupMethod {
    segmented: Segmented,
}

impl SetupMethod {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        options: Vec<SegmentedOption>,
        value: Option<SharedString>,
    ) -> SetupMethod {
        SetupMethod {
            segmented: Segmented::new(id, options, value).label(label),
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> SetupMethod {
        self.segmented = self.segmented.on_change(on);
        self
    }
}

impl RenderOnce for SetupMethod {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        el(&STYLES, "method")
            .style("display", "inline-flex")
            .holding()
            .styling(self.segmented)
    }
}

/// How a step stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SetupStepState {
    #[default]
    Later,
    Now,
    Done,
    Failed,
}

impl SetupStepState {
    fn as_str(self) -> &'static str {
        match self {
            SetupStepState::Later => "later",
            SetupStepState::Now => "now",
            SetupStepState::Done => "done",
            SetupStepState::Failed => "failed",
        }
    }
}

/// Something coming, how far: 0 to 1; `paused` while it can't go on.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct SetupProgress {
    pub fraction: f32,
    #[serde(default)]
    pub paused: bool,
}

/// A step of a walk.
pub struct SetupStep {
    pub label: AnyElement,
    pub state: SetupStepState,
    /// It waits on the person: a lock in its tick, not a spinner.
    pub asks: bool,
    /// What it did, or what it's doing, in a line under it.
    pub detail: Option<AnyElement>,
    pub progress: Option<SetupProgress>,
    /// Under it: what it asks, or where it stopped and what to do.
    pub children: Option<AnyElement>,
}

impl SetupStep {
    pub fn new(label: impl IntoElement, state: SetupStepState) -> SetupStep {
        SetupStep {
            label: label.into_any_element(),
            state,
            asks: false,
            detail: None,
            progress: None,
            children: None,
        }
    }
}

/// A walk's steps as they go.
#[derive(IntoElement)]
pub struct SetupSteps {
    id: ElementId,
    /// What the steps set up, for whoever reads it out: Setting up build-box.
    label: SharedString,
    steps: Vec<SetupStep>,
    numbered: bool,
}

impl SetupSteps {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        steps: Vec<SetupStep>,
    ) -> SetupSteps {
        SetupSteps {
            id: id.into(),
            label: label.into(),
            steps,
            numbered: false,
        }
    }

    /// Steps for the person to take: each ticked with its number, and none dimmed as to come.
    pub fn numbered(mut self, numbered: bool) -> SetupSteps {
        self.numbered = numbered;
        self
    }
}

impl RenderOnce for SetupSteps {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (id, numbered) = (self.id, self.numbered);
        let rows = self.steps.into_iter().enumerate().map(|(index, step)| {
            let tick = el(&STYLES, "tick")
                .tag("span")
                .map(|tick| match step.state {
                    SetupStepState::Done => tick.glyph(Icon::new(IconName::Check).size(10.)),
                    SetupStepState::Failed => tick.glyph(Icon::new(IconName::Close).size(10.)),
                    SetupStepState::Now if step.asks => {
                        tick.glyph(Icon::new(IconName::Lock).size(10.))
                    }
                    SetupStepState::Now => tick.element(
                        Spinner::new(sub(&id, format!("now-{index}"))).size(SpinnerSize::Small),
                    ),
                    SetupStepState::Later if numbered => tick.text((index + 1).to_string()),
                    SetupStepState::Later => tick,
                });
            el(&STYLES, "")
                .tag("li")
                .attr("data-state", step.state.as_str())
                .on(div()
                    .id(sub(&id, format!("step-{index}")))
                    .role(Role::ListItem))
                .observed()
                .child(tick)
                .child(
                    el(&STYLES, "stepWords")
                        .tag("span")
                        .child(el(&STYLES, "stepLabel").tag("span").element(step.label))
                        .when_some(step.detail, |words, detail| {
                            words.child(el(&STYLES, "stepDetail").tag("span").element(detail))
                        })
                        .when_some(step.progress, |words, progress| {
                            words.child(
                                el(&STYLES, "bar")
                                    .tag("span")
                                    .when(progress.paused, |bar| bar.attr("data-paused", "true"))
                                    // `transform: scaleX(fraction)` from its left: the engine scales no single
                                    // axis, so the bar is as wide as it would be drawn.
                                    .child(
                                        El::new().tag("span").style("right", "auto").style(
                                            "width",
                                            format!("{}%", progress.fraction * 100.),
                                        ),
                                    ),
                            )
                        })
                        .when_some(step.children, |words, children| words.element(children)),
                )
        });
        el(&STYLES, "steps")
            .tag("ol")
            .when(numbered, |steps| steps.attr("data-numbered", "true"))
            .on(div().id(id.clone()).role(Role::List).aria_label(self.label))
            .finish(move |host| {
                host.aria(Aria {
                    live: (!numbered).then_some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .children(rows)
    }
}

/// The web's `CopyButton` is its button and then a `<span aria-live="polite">`, where it says what it copied: empty
/// until then, yet a flex item of its row, which a `gap` stands off. The kit's `CopyButton` draws the button alone,
/// so the row that holds one puts the span after it.
fn said_copied() -> El {
    El::new().tag("span")
}

/// A command for the person to run, with a way to copy it.
#[derive(IntoElement)]
pub struct SetupCommand {
    id: ElementId,
    command: SharedString,
}

impl SetupCommand {
    pub fn new(id: impl Into<ElementId>, command: impl Into<SharedString>) -> SetupCommand {
        SetupCommand {
            id: id.into(),
            command: command.into(),
        }
    }
}

/// A command as a `<code>` that says nothing of white space shows it: it collapses; what is copied keeps its own.
pub(crate) fn as_code_shows(command: &str) -> String {
    command.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl RenderOnce for SetupCommand {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let shown = as_code_shows(&self.command);
        el(&STYLES, "command")
            .tag("span")
            .child(Code::el(shown).class(&STYLES, "commandText"))
            .element(CopyButton::new(sub(&self.id, "copy"), self.command).ghost(true))
            .child(said_copied())
    }
}

/// Where a step stopped: what went wrong, what to do, and a command to try.
#[derive(IntoElement)]
pub struct SetupFailed {
    id: ElementId,
    title: SharedString,
    body: Option<SharedString>,
    command: Option<SharedString>,
}

impl SetupFailed {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> SetupFailed {
        SetupFailed {
            id: id.into(),
            title: title.into(),
            body: None,
            command: None,
        }
    }

    pub fn body(mut self, body: impl Into<SharedString>) -> SetupFailed {
        self.body = Some(body.into());
        self
    }

    pub fn command(mut self, command: impl Into<SharedString>) -> SetupFailed {
        self.command = Some(command.into());
        self
    }
}

impl RenderOnce for SetupFailed {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = self.id;
        el(&STYLES, "failed")
            .tag("span")
            .element(Problem::new(sub(&id, "problem"), self.title).size(ProblemSize::Small))
            .when_some(self.body, |failed, body| {
                failed.child(el(&STYLES, "note").tag("span").text(body))
            })
            .when_some(self.command, |failed, command| {
                failed.element(SetupCommand::new(sub(&id, "command"), command))
            })
    }
}

/// A machine's key, the first time: the person's to trust.
#[derive(IntoElement)]
pub struct SetupHostKey {
    id: ElementId,
    kicker: SharedString,
    what: SharedString,
    fingerprint: SharedString,
    /// Where the machine prints it, to compare: its words flow and wrap in the note, a command among them.
    note: Option<El>,
}

impl SetupHostKey {
    pub fn new(
        id: impl Into<ElementId>,
        kicker: impl Into<SharedString>,
        what: impl Into<SharedString>,
        fingerprint: impl Into<SharedString>,
    ) -> SetupHostKey {
        SetupHostKey {
            id: id.into(),
            kicker: kicker.into(),
            what: what.into(),
            fingerprint: fingerprint.into(),
            note: None,
        }
    }

    pub fn note(mut self, note: El) -> SetupHostKey {
        self.note = Some(note);
        self
    }
}

impl RenderOnce for SetupHostKey {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = self.id;
        let card = AskCard::new(id.clone(), IconName::Lock, self.kicker)
            .what(self.what)
            .child(
                el(&STYLES, "fingerprint")
                    .tag("span")
                    .child(El::new().tag("code").text(self.fingerprint.clone()))
                    .element(CopyButton::new(sub(&id, "copy"), self.fingerprint).ghost(true))
                    .child(said_copied()),
            )
            .when_some(self.note, |card, note| {
                // The card's own line, which the note's words stand on: a span among a block's children.
                card.child(El::new().child(el(&STYLES, "note").tag("span").child(note)))
            });
        el(&STYLES, "ask").holding().styling(card)
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::{observe, primitives::Code};
    use gpui_kit::{div, px};

    use super::*;
    use crate::harness::{app, frame, open};

    #[test]
    fn a_keys_note_wraps_inside_its_card() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let note = El::new()
                .tag("span")
                .text("On the server, ")
                .inline(Code::new().child("ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub"))
                .text(" prints it. Your provider’s console shows it too.");
            div()
                .w(px(420.))
                .flex()
                .flex_col()
                .child(
                    SetupHostKey::new("key", "First time", "Is this its key?", "SHA256:x")
                        .note(note),
                )
                .child("Look it over")
                .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let lines = cx.update(|window, _| observe::painted_text(window));
        let after = lines
            .iter()
            .find(|line| line.text.contains("Look it over"))
            .expect("what follows");
        let last = lines
            .iter()
            .find(|line| line.text.contains("shows it too"))
            .expect("the note");
        assert!(
            last.bounds.bottom() <= after.bounds.top(),
            "{last:?} runs over {after:?}"
        );
    }
}

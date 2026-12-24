//! `board/BoardCard`: a task on the board, of any kind, with next to nothing to press: the whole card opens the task,
//! where a permission is answered and the lead is told what's next (only its next steps, in the strip at its foot, may
//! be buttons of their own). Its top says where it stands in a word, in the lane's colour (cobalt while it runs, violet
//! when it needs you), then its kind's word, then how long. Then its title, and, where the word isn't enough, why, or
//! what went wrong, as a problem. Under them, at most, its steps, one card in the card (the pull request, the branch,
//! what it handed back) and one fact. A task an automation's run started says which, quietly, at its foot, as one
//! another task's lead started says that task. Last, what it offers to do: a strip its width.
//!
//! Its cut lines have the web's `title`, the whole of them on hover.

use std::rc::Rc;

use althar_kit::{
    code::command_glance::command_glance,
    css::{El, Module, el},
    foundations::{
        Icon, IconName,
        vocabulary::{TaskKind, TaskStatus},
    },
    observe::ObservePart as _,
    primitives::{
        LinkButton, LiveDot, MergeFeel, MergeFeelStage, NextSteps, Problem, ProblemSize, StepTrack,
        TaskGlyph, TrackItem, VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    BOARD, Open, Shape,
    card::{Moves, moving_card},
    card_title,
};

static STYLES: Module = Module::new("board/BoardCard/BoardCard.module.css");

/// The small glyphs' size, as their `<Icon size={11}>` say it.
const SMALL: f32 = 11.;

/// A change's mark at the card's foot, in the colour of what it means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeMarkTone {
    /// Ready and waiting on the person.
    Signal,
    /// Its checks running.
    Live,
    /// Failing.
    Danger,
    /// Merged.
    Ok,
    /// Not shipped: a draft, or closed.
    #[default]
    Still,
}

/// One of a card's several changes, by its mark.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BoardChangeMark {
    /// The change's name, said to a screen reader and on hover.
    pub name: SharedString,
    /// Where it stands, in words: Lane heights: checks failing.
    pub says: SharedString,
    pub tone: ChangeMarkTone,
}

/// The worker a card's task runs on, where it isn't the workspace.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BoardRunsOn {
    pub name: SharedString,
    #[serde(default)]
    pub offline: bool,
}

/// What a story's JSON gives a card beside its slots and handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BoardCardProps {
    /// Where it stands: running, in cobalt; needing you, in violet; or still.
    pub status: Option<TaskStatus>,
    /// Where it stands, in a word or two, as the caller says it: Implement, Ready to accept, Permission.
    pub word: SharedString,
    /// What it makes: a change or a review says so; a plain task says nothing.
    pub kind: Option<TaskKind>,
    /// It works in the person's own checkout, Local, said with its kind's word.
    pub local: bool,
    /// It is an artifact's own chat: said with the artifact's glyph, in its kind's place.
    pub artifact: bool,
    /// How long, or since when: 9m.
    pub at: Option<SharedString>,
    pub title: SharedString,
    /// Under the title, where the word isn't enough to say why it needs you.
    pub why: Option<SharedString>,
    /// `why` on one line, cut at its end where the card is narrow: a permission's.
    pub why_one_line: bool,
    /// A command it asks to run, said after `why` on the same one line, short: its first command.
    pub command: Option<SharedString>,
    /// The command whole, said where the pointer rests on the line; without it, `command`.
    pub command_whole: Option<SharedString>,
    /// What went wrong, where something did: said as a problem, in place of `why`.
    pub problem: Option<SharedString>,
    /// Its steps, where it has some worth seeing.
    pub track: Vec<TrackItem>,
    /// The automation whose run it is, by its name.
    pub from: Option<SharedString>,
    /// The task whose lead started it, by its title.
    pub started_by: Option<SharedString>,
    /// The branch its work goes into, where it isn't the default.
    pub toward: Option<SharedString>,
    /// How many changes it holds, where it holds several.
    pub changes: Option<u32>,
    /// A mark for each of its several changes, beside the count.
    pub marks: Vec<BoardChangeMark>,
    /// The worker its task runs on, where it isn't the workspace.
    pub runs_on: Option<BoardRunsOn>,
    /// Where its merge stands, where its strip is Merge.
    pub merge: Option<MergeFeelStage>,
    /// Open beside the board.
    pub current: bool,
}

/// A task on the board.
#[derive(IntoElement)]
pub struct BoardCard {
    /// Its task's key among the board's cards (`data-move`).
    moves: Option<SharedString>,
    id: ElementId,
    props: BoardCardProps,
    object: Option<AnyElement>,
    foot: Option<AnyElement>,
    next: Vec<AnyElement>,
    corner: Option<AnyElement>,
    on_open: Option<Open>,
    on_open_started_by: Option<Open>,
    kind_words: Option<SharedString>,
    style: StyleRefinement,
}

impl BoardCard {
    pub fn new(id: impl Into<ElementId>, props: BoardCardProps) -> BoardCard {
        BoardCard {
            id: id.into(),
            moves: None,
            props,
            object: None,
            foot: None,
            next: Vec::new(),
            corner: None,
            on_open: None,
            on_open_started_by: None,
            kind_words: None,
            style: StyleRefinement::default(),
        }
    }

    /// The card in the card: what this kind makes, at a glance.
    pub fn object(mut self, object: impl IntoElement) -> BoardCard {
        self.object = Some(object.into_any_element());
        self
    }

    /// One fact, at its foot.
    pub fn foot(mut self, foot: impl IntoElement) -> BoardCard {
        self.foot = Some(foot.into_any_element());
        self
    }

    /// What it offers to do without opening it: one next step, or two, the violet one last.
    pub fn next(mut self, next: impl IntoIterator<Item = AnyElement>) -> BoardCard {
        self.next = next.into_iter().collect();
        self
    }

    /// What can be done to it without opening it, in its top corner, shown as the card is hovered or has the focus.
    pub fn corner(mut self, corner: impl IntoElement) -> BoardCard {
        self.corner = Some(corner.into_any_element());
        self
    }

    /// Its task's key among the board's cards, as the web's `data-move`.
    pub fn moves(mut self, key: impl Into<SharedString>) -> BoardCard {
        self.moves = Some(key.into());
        self
    }

    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> BoardCard {
        self.on_open = Some(Rc::new(open));
        self
    }

    /// The window's own words for what it makes (`text.kind`): Prüfung.
    pub fn kind_words(mut self, words: impl Into<SharedString>) -> BoardCard {
        self.kind_words = Some(words.into());
        self
    }

    /// Opens the task whose lead started it: its title in that line is then a link.
    pub fn on_open_started_by(
        mut self,
        open: impl Fn(&mut Window, &mut App) + 'static,
    ) -> BoardCard {
        self.on_open_started_by = Some(Rc::new(open));
        self
    }
}

impl Styled for BoardCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A command in a line: its first command, marked where more follows.
fn first_of(command: &str) -> String {
    let glance = command_glance(command);
    let first = glance.lines.first().cloned().unwrap_or_default();
    match (glance.lines.len() > 1 || glance.summary.is_some()) && !first.ends_with('…') {
        true => format!("{first} …"),
        false => first,
    }
}

/// Its status's class in its module.
fn status_class(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Running => "running",
        TaskStatus::Yours => "you",
        TaskStatus::Done => "done",
        TaskStatus::Paused => "paused",
        TaskStatus::Queued => "queued",
        TaskStatus::Stopped => "stopped",
    }
}

/// The word's glyph: a live dot while it runs; none when it needs you (the violet says it), else the still state's own.
fn glyph(id: &ElementId, status: TaskStatus) -> Option<AnyElement> {
    let id = (id.clone(), "glyph");
    match status {
        TaskStatus::Running => Some(LiveDot::new(id).into_any_element()),
        TaskStatus::Yours => None,
        _ => Some(TaskGlyph::new(id, status).into_any_element()),
    }
}

/// Where a task came from, when another task's lead started it: a quiet line, with that task's title as a link where it
/// opens it. On a card's foot, and under a plan up next.
pub fn started_by(id: &ElementId, task: SharedString, on_open: Option<Open>) -> El {
    let text = &words().kit.board.board_card;
    let line = el(&STYLES, "from")
        .tag("p")
        .attr("title", text.started_by(&task))
        .glyph(Icon::new(IconName::Corner).size(SMALL))
        .child(
            el(&STYLES, "fromLead")
                .tag("span")
                .text(format!("{} ", text.started_by_lead)),
        );
    match on_open {
        None => line.child(el(&STYLES, "fromTask").tag("span").text(task)),
        Some(open) => line.child(el(&STYLES, "fromTask").styling(
            LinkButton::new((id.clone(), "started-by"), task).on_click(move |_, window, cx| {
                crate::own_press(cx);
                open(window, cx)
            }),
        )),
    }
}

/// The worker a card's task runs on, in its tag: said whole to a screen reader, its name alone on screen.
fn runs_on(id: ElementId, runs_on: BoardRunsOn) -> El {
    let text = &words().kit.board.board_card;
    let said = match runs_on.offline {
        true => text.runs_on_offline(&runs_on.name),
        false => text.runs_on(&runs_on.name),
    };
    el(
        &STYLES,
        if runs_on.offline {
            "runsOn runsOnOffline"
        } else {
            "runsOn"
        },
    )
    .tag("p")
    .attr("title", said.clone())
    // Shown as the card is hovered or has the focus: a part that moves, named as the web's capture names it.
    .id(id.clone())
    .on(div().id(id))
    .finish(|tag| tag.part("runsOn").into_any_element())
    .glyph(
        Icon::new(if runs_on.offline {
            IconName::Offline
        } else {
            IconName::Worker
        })
        .size(SMALL),
    )
    .child(el(&STYLES, "runsOnName").tag("span").text(runs_on.name))
    .when(runs_on.offline, |tag| {
        tag.child(
            el(&STYLES, "runsOnState")
                .tag("span")
                .text(format!("· {}", text.offline)),
        )
    })
    .inline(VisuallyHidden::new(said))
}

impl RenderOnce for BoardCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.board_card;
        let id = self.id;
        let props = self.props;
        let status = props.status.unwrap_or(TaskStatus::Running);
        let own: SharedString = match (self.kind_words, props.kind) {
            (_, None) => "".into(),
            (Some(words), _) => words,
            (None, Some(TaskKind::Review)) => text.kind.review.into(),
            (None, Some(TaskKind::Change)) => text.kind.change.into(),
            (None, Some(TaskKind::Plain)) => text.kind.plain.into(),
        };
        let named: SharedString = match props.local {
            true => text.local(&own).into(),
            false => own,
        };
        let moves = self.moves.clone().map(|key| {
            let (gone, card) = (ElementId::from((id.clone(), "gone")), props.clone());
            Moves {
                key,
                behind: None,
                copy: Some(Rc::new(move |_, _| {
                    BoardCard::new(gone.clone(), card.clone()).into_any_element()
                })),
            }
        });
        let shell = moving_card(&id, Shape::Card, props.current, self.on_open.clone(), moves)
            .class(&STYLES, "card")
            .maybe_class(&STYLES, status_class(status))
            .when_some(self.moves, |card, key| card.attr("data-move", key))
            .refine(&self.style);
        let top = el(&BOARD, "top")
            .class(&STYLES, "top")
            .child(
                el(&STYLES, "word")
                    .tag("span")
                    .when_some(glyph(&id, status), |word, glyph| word.element(glyph))
                    .child(el(&STYLES, "cut").tag("span").text(props.word.clone())),
            )
            .map(|top| match props.artifact {
                true => top.child(
                    el(&STYLES, "kind cut artifact")
                        .tag("span")
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(IconName::Boards).size(SMALL)),
                        )
                        .child(el(&STYLES, "cut").tag("span").text(text.artifact)),
                ),
                false if !named.is_empty() => {
                    top.child(el(&STYLES, "kind cut").tag("span").text(named))
                }
                false => top,
            })
            .when_some(props.at.filter(|at| !at.is_empty()), |top, at| {
                top.child(el(&BOARD, "at").tag("span").text(at))
            });
        let title = card_title(&id, props.title.clone(), self.on_open.clone(), window, cx)
            .class(&STYLES, "title");
        let said = match (
            props.problem.filter(|p| !p.is_empty()),
            props.command.filter(|c| !c.is_empty()),
            props.why.filter(|w| !w.is_empty()),
        ) {
            (Some(problem), _, _) => Some(
                El::new().element(
                    Problem::new(
                        (id.clone(), "problem"),
                        el(&STYLES, "clamp")
                            .tag("span")
                            .attr("title", problem.clone())
                            .text(problem),
                    )
                    .size(ProblemSize::Small),
                ),
            ),
            (None, Some(command), why) => Some(
                el(&STYLES, "asks")
                    .tag("p")
                    .attr(
                        "title",
                        props.command_whole.unwrap_or_else(|| command.clone()),
                    )
                    .text(format!("{} ", why.unwrap_or_default()))
                    .child(El::new().tag("code").text(first_of(&command))),
            ),
            (None, None, Some(why)) => Some(
                el(&STYLES, if props.why_one_line { "asks" } else { "why" })
                    .tag("p")
                    .attr("title", why.clone())
                    .text(why),
            ),
            (None, None, None) => None,
        };
        let changes = props.changes.filter(|changes| *changes > 1).map(|changes| {
            let marks = props.marks.iter().enumerate().map(|(at, mark)| {
                let tone = match mark.tone {
                    ChangeMarkTone::Signal => "mark mark-signal",
                    ChangeMarkTone::Live => "mark mark-live",
                    ChangeMarkTone::Danger => "mark mark-danger",
                    ChangeMarkTone::Ok => "mark mark-ok",
                    ChangeMarkTone::Still => "mark",
                };
                el(&STYLES, tone)
                    .tag("span")
                    .attr("title", mark.says.clone())
                    .on(div()
                        .id((id.clone(), SharedString::from(format!("mark-{at}"))))
                        .role(Role::ListItem))
                    .observed()
                    .attr("role", "listitem")
                    .attr("title", mark.says.clone())
                    .inline(VisuallyHidden::new(mark.says.clone()))
            });
            el(&STYLES, "changes")
                .tag("p")
                .when(!props.marks.is_empty(), |line| {
                    line.child(
                        el(&STYLES, "marks")
                            .tag("span")
                            .on(div().id((id.clone(), "marks")).role(Role::List))
                            .observed()
                            .children(marks.collect::<Vec<_>>()),
                    )
                })
                .child(
                    el(&STYLES, "count")
                        .tag("span")
                        .text(text.changes(changes as f64)),
                )
        });
        let toward = props
            .toward
            .filter(|toward| !toward.is_empty())
            .map(|toward| {
                el(&STYLES, "toward")
                    .tag("p")
                    .attr("title", text.toward(&toward))
                    .child(El::new().tag("span").text("→"))
                    .inline(VisuallyHidden::new(text.toward(&toward)))
                    .child(El::new().tag("code").text(toward))
            });
        let from = props.from.filter(|from| !from.is_empty()).map(|from| {
            el(&STYLES, "from")
                .tag("p")
                .attr("title", text.from(&from))
                .glyph(Icon::new(IconName::Automation).size(SMALL))
                .child(el(&STYLES, "fromTask").tag("span").text(text.from(&from)))
        });
        shell
            .when_some(props.runs_on, |shell, on| {
                shell.child(runs_on((id.clone(), "runs-on").into(), on))
            })
            .child(top)
            .child(title)
            .when_some(said, |shell, said| shell.child(said))
            .when(!props.track.is_empty(), |shell| {
                shell.child(
                    el(&STYLES, "track").element(
                        StepTrack::new((id.clone(), "track"), props.track.clone())
                            .labels(true)
                            .status(status),
                    ),
                )
            })
            .when_some(self.object, |shell, object| {
                shell.child(el(&STYLES, "object").element(object))
            })
            .when_some(self.foot, |shell, foot| {
                shell.child(el(&BOARD, "foot").element(foot))
            })
            .when_some(changes, |shell, changes| shell.child(changes))
            .when_some(toward, |shell, toward| shell.child(toward))
            .when_some(from, |shell, from| shell.child(from))
            .when_some(
                props.started_by.filter(|task| !task.is_empty()),
                |shell, task| shell.child(started_by(&id, task, self.on_open_started_by.clone())),
            )
            .when(!self.next.is_empty(), |shell| {
                shell.child(
                    el(&BOARD, "strip")
                        .holding()
                        .styling(NextSteps::new().children(self.next)),
                )
            })
            .when_some(self.corner, |shell, corner| {
                shell.child(el(&STYLES, "corner").element(corner))
            })
            .when(props.merge.is_some(), |shell| {
                shell.element(MergeFeel::new((id.clone(), "merge"), props.merge).ring_card(true))
            })
    }
}

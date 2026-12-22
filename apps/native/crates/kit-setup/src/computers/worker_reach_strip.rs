//! `setup/Computers/WorkerReachStrip`: a worker that can't reach its workspace, said where the person meets it: at the
//! head of the worker's view in Computers, and where adding one ends. A worker calls its workspace, never the other
//! way round, so what it found is the worker's own word: what it can't reach, why where it can tell (another network,
//! no Tailscale), and the likelier fix first with the line that does it, then the other. What it tried, each of the
//! workspace's addresses with what came back, folds away under it. Drawn as the workers' update strip is, flat on the
//! sheet; red where it can't reach, quiet where it only hasn't been heard from yet.

use crate::setup_walk::as_code_shows;
use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    foundations::{Icon, IconName},
    primitives::{
        Button, ButtonSize, ButtonVariant, Caret, Code, CopyButton, Disclosure, DisclosureTrigger,
        Fold, LinkButton, OpenWith, Opening, Spinner, SpinnerSize,
    },
};
use althar_words::{types::WorkerReachText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

pub(super) static STYLES: Module = Module::new("setup/Computers/Computers.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// One of the workspace's addresses as the worker tried it: what it is (Wi-Fi, Tailscale, its name), and what came back.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerReachTried {
    pub address: String,
    pub via: String,
    pub said: String,
    pub answered: bool,
}

/// A way to fix it: what to do, a line on it, and the command that does it, to copy.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerReachWay {
    pub title: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
}

/// It can't reach (red), or it hasn't been heard from yet (quiet).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkerReachTone {
    #[default]
    Failed,
    Waiting,
}

/// Why a worker isn't connected to its workspace, and what to do, as the window words it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerReachView {
    /// hermes-box can't reach This Mac.
    pub title: String,
    /// Why, where it can say: It's on another network, 10.0.4.x, without Tailscale.
    pub line: Option<String>,
    /// The likelier first.
    pub ways: Vec<WorkerReachWay>,
    /// Each address it tried; none where it couldn't be asked.
    pub tried: Vec<WorkerReachTried>,
    pub tone: Option<WorkerReachTone>,
    /// Its check runs again now.
    pub checking: bool,
    /// When it last checked, or why it couldn't: Checked at 11:32.
    pub note: Option<String>,
}

/// The web's `CopyButton` is its button and then an empty `<span aria-live="polite">`, a flex item of its row.
fn said_copied() -> El {
    El::new().tag("span")
}

/// The line that does a way, to copy.
pub(super) fn line_to_run(id: &ElementId, value: &str) -> El {
    el(&STYLES, "lineToRun")
        .tag("span")
        .child(
            el(&STYLES, "lineToRunText")
                .tag("code")
                .styling(Code::new().child(as_code_shows(value))),
        )
        .element(CopyButton::new(sub(id, "copy"), value.to_string()).ghost(true))
        .child(said_copied())
}

/// The link that opens a fold: its words, then a caret.
pub(super) fn fold_trigger(id: ElementId, words: SharedString) -> OpenWith {
    OpenWith(Box::new(move |opening: Opening| {
        let mut link = LinkButton::new(id, words)
            .track_focus(&opening.focus)
            .trailing(Caret::new());
        if let Some(expanded) = opening.expanded {
            link = link.expanded(expanded);
        }
        (
            el(&STYLES, "byHandTrigger")
                .styling(link)
                .into_any_element(),
            true,
        )
    }))
}

/// Each address it tried, what it is, and what came back: answered in green, the rest in the danger colour.
#[derive(IntoElement)]
pub struct WorkerReachList {
    id: ElementId,
    tried: Vec<WorkerReachTried>,
}

impl WorkerReachList {
    pub fn new(id: impl Into<ElementId>, tried: Vec<WorkerReachTried>) -> WorkerReachList {
        WorkerReachList {
            id: id.into(),
            tried,
        }
    }
}

impl RenderOnce for WorkerReachList {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = self.id;
        let rows = self.tried.into_iter().map(|one| {
            let mark = if one.answered {
                IconName::Check
            } else {
                IconName::Close
            };
            el(&STYLES, "")
                .tag("li")
                .attr("data-answered", if one.answered { "true" } else { "false" })
                .on(div()
                    .id(sub(&id, format!("row-{}", one.address)))
                    .role(Role::ListItem))
                .observed()
                .child(
                    el(&STYLES, "triedMark")
                        .tag("span")
                        .element(Icon::new(mark).size(11.)),
                )
                .child(el(&STYLES, "triedAddress").tag("span").text(one.address))
                .child(el(&STYLES, "triedVia").tag("span").text(one.via))
                .child(el(&STYLES, "triedSaid").tag("span").text(one.said))
        });
        el(&STYLES, "tried")
            .tag("ul")
            .on(div().id(id.clone()).role(Role::List))
            .observed()
            .children(rows)
    }
}

/// A worker that can't reach its workspace, and what to do.
#[derive(IntoElement)]
pub struct WorkerReachStrip {
    id: ElementId,
    reach: WorkerReachView,
    /// Asks the worker again whether it reaches its workspace; without it, no Check again.
    on_check: Option<Then>,
    text: WorkerReachText,
}

impl WorkerReachStrip {
    pub fn new(id: impl Into<ElementId>, reach: WorkerReachView) -> WorkerReachStrip {
        WorkerReachStrip {
            id: id.into(),
            reach,
            on_check: None,
            text: words().kit.setup.worker_reach,
        }
    }

    pub fn on_check(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> WorkerReachStrip {
        self.on_check = Some(Rc::new(on));
        self
    }

    /// Its words, where a consumer says them its own way.
    pub fn text(mut self, text: WorkerReachText) -> WorkerReachStrip {
        self.text = text;
        self
    }
}

impl RenderOnce for WorkerReachStrip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (id, reach, t) = (self.id, self.reach, self.text);
        let waiting = reach.tone == Some(WorkerReachTone::Waiting);
        let checking = reach.checking;
        let tile = if checking {
            el(&STYLES, "reachTile")
                .tag("span")
                .element(Spinner::new(sub(&id, "checking")).size(SpinnerSize::Small))
        } else {
            el(&STYLES, "reachTile").tag("span").element(
                Icon::new(if waiting {
                    IconName::Clock
                } else {
                    IconName::Unlinked
                })
                .size(16.),
            )
        };
        let head = el(&STYLES, "reachHead")
            .attr("data-tone", if waiting { "waiting" } else { "failed" })
            .child(tile)
            .child(
                el(&STYLES, "updateText")
                    .tag("span")
                    .child(
                        el(&STYLES, "updateTitle")
                            .tag("span")
                            .text(reach.title.clone()),
                    )
                    .when_some(reach.line.clone(), |text, line| {
                        text.child(el(&STYLES, "reachLine").tag("span").text(line))
                    }),
            )
            .when_some(self.on_check, |head, on_check| {
                head.child(
                    el(&STYLES, "updateEnd").tag("span").element(
                        Button::new(
                            sub(&id, "check"),
                            if checking { t.checking } else { t.check_again },
                        )
                        .variant(ButtonVariant::Signal)
                        .size(ButtonSize::Small)
                        .disabled(checking)
                        .on_click(move |_, window, cx| on_check(window, cx)),
                    ),
                )
            });
        let body = (!reach.ways.is_empty() || !reach.tried.is_empty() || reach.note.is_some())
            .then(|| {
                let ways = (!reach.ways.is_empty()).then(|| {
                    let rows = reach.ways.iter().enumerate().map(|(index, way)| {
                        let row = sub(&id, format!("way-{index}"));
                        el(&STYLES, "")
                            .tag("li")
                            .on(div().id(row.clone()).role(Role::ListItem))
                            .observed()
                            .child(el(&STYLES, "wayTitle").tag("span").text(way.title.clone()))
                            .when_some(way.body.clone(), |li, body| {
                                li.child(el(&STYLES, "addressHint").tag("span").text(body))
                            })
                            .when_some(way.command.as_deref(), |li, command| {
                                li.child(line_to_run(&sub(&row, "line"), command))
                            })
                    });
                    el(&STYLES, "ways")
                        .tag("ol")
                        .on(div().id(sub(&id, "ways")).role(Role::List))
                        .observed()
                        .children(rows)
                });
                let tried = (!reach.tried.is_empty()).then(|| {
                    let fold = sub(&id, "tried");
                    el(&STYLES, "reachFold").styling(
                        Disclosure::new(fold.clone())
                            .child(DisclosureTrigger::new(fold_trigger(
                                sub(&fold, "trigger"),
                                t.tried.into(),
                            )))
                            .child(Fold::new().bleed(false).child(
                                el(&STYLES, "reachFoldBody").child(El::new().element(
                                    WorkerReachList::new(sub(&fold, "list"), reach.tried.clone()),
                                )),
                            )),
                    )
                });
                el(&STYLES, "reachBody")
                    .when_some(ways, |body, ways| body.child(ways))
                    .when_some(tried, |body, tried| body.child(tried))
                    .when_some(reach.note.clone(), |body, note| {
                        body.child(el(&STYLES, "checkNote").tag("span").text(note))
                    })
            });
        el(&STYLES, "reach")
            .tag("section")
            .on(div()
                .id(id.clone())
                .role(Role::Region)
                .aria_label(reach.title.clone()))
            .observed()
            .child(head)
            .when_some(body, |strip, body| strip.child(body))
    }
}

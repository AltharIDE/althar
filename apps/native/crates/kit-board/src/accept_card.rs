//! `board/AcceptCard`: finished work, waiting for you to accept it: the one step no rule takes for you. The card is
//! the change in brief: where each pull request goes, how big it is, and whether the checks passed; or, for work with
//! no pull request, its branch and how big it is. Merging stays yours. Accepting is your call, so the kind and the way
//! in are violet; the change itself is ink.
//!
//! The strip at its foot says the way in and is hidden from a screen reader: the whole card opens the task.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    foundations::{CodeHost, Icon, IconName},
    primitives::{NextStep, NextSteps},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{BOARD, Open, Shape, card, card_title, chips::*};

static STYLES: Module = Module::new("board/AcceptCard/AcceptCard.module.css");

/// One pull request of the change.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestBrief {
    /// The repository, without its owner: kestrel-api.
    pub repo: SharedString,
    pub number: u32,
    /// Its lines added and deleted, where the host counts them.
    pub add: Option<u32>,
    pub del: Option<u32>,
}

/// Work with no pull request: its branch, and how big its change is.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchBrief {
    pub name: SharedString,
    pub add: u32,
    pub del: u32,
}

/// The words a caller says in its own (`text`): the kind's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AcceptCardWords {
    pub kind: Option<SharedString>,
}

/// What a story's JSON gives an accept card beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AcceptCardProps {
    pub task: SharedString,
    pub title: SharedString,
    /// One per repository it changes.
    pub prs: Vec<PullRequestBrief>,
    /// Where the pull requests live; its mark shows beside each.
    pub host: Option<CodeHost>,
    /// Its branch, for work with no pull request.
    pub branch: Option<BranchBrief>,
    /// How many checks it passed: all of them, or it would not be ready.
    pub checks: Option<u32>,
    /// When it became ready: 9m ago.
    pub at: Option<SharedString>,
    /// Why it needs you before it can be accepted: a line under the title.
    pub note: Option<SharedString>,
    pub current: bool,
    pub text: AcceptCardWords,
}

/// Finished work, waiting to be accepted.
#[derive(IntoElement)]
pub struct AcceptCard {
    id: ElementId,
    props: AcceptCardProps,
    number: Option<Rc<dyn Fn(f64) -> String>>,
    on_open: Option<Open>,
    style: StyleRefinement,
}

impl AcceptCard {
    pub fn new(id: impl Into<ElementId>, props: AcceptCardProps) -> AcceptCard {
        AcceptCard {
            id: id.into(),
            props,
            number: None,
            on_open: None,
            style: StyleRefinement::default(),
        }
    }

    /// The window's own words for a pull request's number (`text.number`).
    pub fn number_words(mut self, number: impl Fn(f64) -> String + 'static) -> AcceptCard {
        self.number = Some(Rc::new(number));
        self
    }

    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> AcceptCard {
        self.on_open = Some(Rc::new(open));
        self
    }
}

impl Styled for AcceptCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for AcceptCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.accept_card;
        let id = self.id;
        let props = self.props;
        let kind = props
            .text
            .kind
            .clone()
            .unwrap_or_else(|| SharedString::from(text.kind));
        let shell = card(&id, Shape::Card, props.current, self.on_open.clone())
            .class(&STYLES, "accept")
            .refine(&self.style);
        let title = card_title(&id, props.title.clone(), self.on_open.clone(), window, cx)
            .class(&STYLES, "title");
        let top = el(&BOARD, "top")
            .child(el(&STYLES, "kind").tag("span").text(kind))
            .child(el(&BOARD, "ref").tag("span").text(text.task(&props.task)))
            .when_some(props.at.filter(|at| !at.is_empty()), |top, at| {
                top.child(el(&BOARD, "at").tag("span").text(at))
            });
        let host = props.host;
        let number = self.number;
        let prs = props.prs.iter().enumerate().map(|(at, pr)| {
            let mut chip = PullChip::new(PullChipProps {
                host: host.clone(),
                repo: Some(pr.repo.clone()),
                number: pr.number,
                // A host that doesn't count lines shows no size, rather than half of one.
                add: pr.add.zip(pr.del).map(|(add, _)| add),
                del: pr.add.zip(pr.del).map(|(_, del)| del),
                by: None,
            });
            if let Some(number) = number.clone() {
                chip = chip.number_words(move |n| number(n));
            }
            El::new()
                .tag("li")
                .on(div()
                    .id((id.clone(), SharedString::from(format!("pr-{at}"))))
                    .role(Role::ListItem))
                .observed()
                .element(chip)
        });
        let branch = props.branch.map(|branch| {
            El::new()
                .tag("li")
                .on(div().id((id.clone(), "branch")).role(Role::ListItem))
                .observed()
                .element(BranchChip::new(BranchChipProps {
                    name: branch.name,
                    add: Some(branch.add),
                    del: Some(branch.del),
                }))
        });
        let checks = props.checks.map(|checks| {
            el(&BOARD, "foot").child(
                el(&STYLES, "checks")
                    .tag("span")
                    .when(checks > 0, |line| {
                        line.element(Icon::new(IconName::Check).size(11.))
                    })
                    .text(text.checks(checks as f64)),
            )
        });
        shell
            .child(top)
            .child(title)
            .when_some(props.note.filter(|n| !n.is_empty()), |card, note| {
                card.child(el(&STYLES, "note").tag("p").text(note))
            })
            .child(
                el(&STYLES, "prs")
                    .tag("ul")
                    .on(div().id((id.clone(), "prs")).role(Role::List))
                    .observed()
                    .children(prs.collect::<Vec<_>>())
                    .children(branch),
            )
            .when_some(checks, |card, checks| card.child(checks))
            .child(
                el(&BOARD, "strip").styling(
                    NextSteps::new()
                        .child(NextStep::new((id.clone(), "review"), text.review).signal(true)),
                ),
            )
    }
}

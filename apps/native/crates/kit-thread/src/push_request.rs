//! `thread/PushRequest`: the lead asking the person to push its new commits to the task's pull request, in the thread:
//! the commits that would go up, oldest first, and Push, which pushes them and nothing newer. Nothing goes up until the
//! person presses it. Where the branch changed since the lead asked, it says so, and shows what is on the branch now,
//! or why that can't go up and what would let it, with no Push. Once pushed, asked again, or its pull request closed,
//! it stays as a record, quiet, with no Push.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    foundations::{Icon, IconName},
    primitives::{Button, ButtonSize, ButtonVariant, LinkButton, Problem, ProblemSize},
};
use althar_words::{types::PushRequestText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/PushRequest/PushRequest.module.css");

/// Where a push the lead asked the person for stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PushState {
    /// Waiting for the person to push.
    #[default]
    Open,
    Pushed,
    /// The lead asked again, with more, further down.
    Replaced,
    /// Its pull request was merged or closed first.
    Closed,
}

/// Why what is on the branch now can't go up, where it changed since the lead asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PushBlocked {
    /// The branch no longer has what the pull request has: a push would need forcing.
    Rewritten,
    /// The pull request has commits the branch doesn't, pushed from elsewhere.
    Behind,
    /// Althar can't tell what the pull request has.
    Unknown,
}

/// A commit that would go up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PushRequestCommit {
    /// Its short id: 4e1c0a2.
    pub sha: SharedString,
    pub subject: SharedString,
}

/// What a story's JSON gives a push request.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PushRequestProps {
    /// Where the commits go, as the person reads it: PR #106, or web#3 in a task of several repositories.
    pub r#where: SharedString,
    /// Who asks: the lead's name. Without it, the card doesn't say.
    pub by: Option<SharedString>,
    /// The commits that would go up, oldest first: the first few, where there are many.
    pub commits: Vec<PushRequestCommit>,
    /// How many would go up in all, where more than are listed.
    pub count: Option<usize>,
    pub state: PushState,
    /// The branch changed since the lead asked: the commits are what is on it now.
    pub moved: bool,
    /// What is on the branch now can't go up, and why.
    pub blocked: Option<PushBlocked>,
    /// When it was asked, or settled: 2m ago.
    pub at: Option<SharedString>,
    /// The push is under way.
    pub pushing: bool,
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// The lead's ask to push its commits.
#[derive(IntoElement)]
pub struct PushRequest {
    id: ElementId,
    props: PushRequestProps,
    on_push: Option<Then>,
    on_open: Option<Then>,
    text: PushRequestText,
}

impl PushRequest {
    pub fn new(id: impl Into<ElementId>, props: PushRequestProps) -> PushRequest {
        PushRequest {
            id: id.into(),
            props,
            on_push: None,
            on_open: None,
            text: words().kit.thread.push_request,
        }
    }

    /// Push what it shows. Without it, no Push.
    pub fn on_push(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PushRequest {
        self.on_push = Some(Rc::new(on));
        self
    }

    /// Open the pull request on its host. Without it, its name is plain text.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> PushRequest {
        self.on_open = Some(Rc::new(on));
        self
    }
}

/// How many would go up in all.
fn total(props: &PushRequestProps) -> usize {
    let stopped = props.state == PushState::Open && props.blocked.is_some();
    if stopped {
        0
    } else {
        props.count.unwrap_or(0).max(props.commits.len())
    }
}

impl RenderOnce for PushRequest {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let PushRequest {
            id,
            props,
            on_push,
            on_open,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let wher = props.r#where.to_string();
        let open = props.state == PushState::Open;
        let blocked = if open { props.blocked } else { None };
        let stopped = blocked.is_some();
        let total = total(&props);
        let listed = props.commits.len();
        let kicker = match props.state {
            PushState::Open => match &props.by {
                Some(by) => t.asks(by),
                None => t.asked.to_owned(),
            },
            PushState::Pushed => t.pushed.to_owned(),
            PushState::Replaced => t.replaced.to_owned(),
            PushState::Closed => t.closed.to_owned(),
        };
        let name = match &on_open {
            Some(on) => {
                let on = on.clone();
                el(&STYLES, "where").tag("button").styling(
                    LinkButton::new(child("open"), wher.clone())
                        .aria_label(t.open_label(&wher))
                        .on_click(move |_, window, cx| on(window, cx)),
                )
            }
            None => el(&STYLES, "where").tag("span").text(wher.clone()),
        };
        let glyph = if props.state == PushState::Pushed {
            IconName::Check
        } else {
            IconName::Up
        };
        let mut kicker_line = el(&STYLES, "kicker")
            .tag("span")
            .child(
                el(&STYLES, "glyph")
                    .tag("svg")
                    .styling(Icon::new(glyph).size(11.)),
            )
            .child(
                El::new()
                    .tag("span")
                    .text(format!("{kicker} · "))
                    .child(name),
            );
        if let Some(at) = props.at.clone() {
            kicker_line = kicker_line.child(el(&STYLES, "at").tag("span").text(at));
        }
        let mut head = el(&STYLES, "head").child(kicker_line);
        if open && props.moved && !stopped && listed > 0 {
            head = head.child(el(&STYLES, "moved").tag("p").text(t.moved));
        }
        if let Some(why) = blocked {
            let why = match why {
                PushBlocked::Rewritten => t.blocked.rewritten(&wher),
                PushBlocked::Behind => t.blocked.behind(&wher),
                PushBlocked::Unknown => t.blocked.unknown(&wher),
            };
            // `.blocked { margin-top: 6px }`, on the problem itself: a wrapper would take its flex row.
            head = head.element(
                Problem::new(child("blocked"), why)
                    .size(ProblemSize::Small)
                    .mt(px(6.)),
            );
        }
        let mut card = el(&STYLES, if open { "card" } else { "card settled" })
            .tag("article")
            .on(div()
                .id(id.clone())
                .role(Role::Article)
                .aria_label(t.label(&wher)))
            .observed()
            .child(head);
        if listed > 0 {
            let mut commits = el(&STYLES, "commits")
                .tag("ol")
                .on(div().id(child("commits")).role(Role::List))
                .observed();
            for commit in &props.commits {
                commits = commits.child(
                    el(&STYLES, "commit")
                        .tag("li")
                        .on(div()
                            .id(child(&format!("commit-{}", commit.sha)))
                            .role(Role::ListItem))
                        .observed()
                        .child(el(&STYLES, "sha").tag("code").text(commit.sha.clone()))
                        .child(
                            el(&STYLES, "subject")
                                .tag("span")
                                .text(commit.subject.clone()),
                        ),
                );
            }
            if total > listed {
                commits = commits.child(
                    el(&STYLES, "more")
                        .tag("li")
                        .on(div().id(child("more")).role(Role::ListItem))
                        .observed()
                        .text(t.more((total - listed) as f64)),
                );
            }
            card = card.child(commits);
        } else if open && !stopped {
            card = card.child(el(&STYLES, "note").tag("p").text(t.nothing_new(&wher)));
        }
        match on_push {
            Some(on) if open && total > 0 => card.child(
                el(&STYLES, "foot").element(
                    Button::new(child("push"), t.push(total as f64))
                        .variant(ButtonVariant::Signal)
                        .size(ButtonSize::Small)
                        .busy(props.pushing)
                        .aria_label(t.push_label(total as f64, &wher))
                        .on_click(move |_, window, cx| on(window, cx)),
                ),
            ),
            _ => match props.state {
                PushState::Replaced => {
                    card.child(el(&STYLES, "note").tag("p").text(t.replaced_note))
                }
                PushState::Closed => {
                    card.child(el(&STYLES, "note").tag("p").text(t.closed_note(&wher)))
                }
                _ => card,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(sha: &str) -> PushRequestCommit {
        PushRequestCommit {
            sha: sha.to_owned().into(),
            subject: "Subject".into(),
        }
    }

    #[test]
    fn counts_what_would_go_up() {
        let mut props = PushRequestProps {
            commits: vec![commit("a"), commit("b")],
            ..PushRequestProps::default()
        };
        assert_eq!(total(&props), 2);
        props.count = Some(14);
        assert_eq!(total(&props), 14);
        props.count = Some(1);
        assert_eq!(total(&props), 2);
    }

    #[test]
    fn a_blocked_open_one_has_nothing_to_push() {
        let props = PushRequestProps {
            commits: vec![commit("a")],
            blocked: Some(PushBlocked::Behind),
            ..PushRequestProps::default()
        };
        assert_eq!(total(&props), 0);
    }

    #[test]
    fn reads_story_props() {
        let props: PushRequestProps = serde_json::from_str(
            r#"{ "where": "PR #106", "state": "pushed", "blocked": "rewritten", "commits": [{ "sha": "4e1c0a2", "subject": "x" }] }"#,
        )
        .unwrap();
        assert_eq!(props.state, PushState::Pushed);
        assert_eq!(props.blocked, Some(PushBlocked::Rewritten));
        assert_eq!(props.commits.len(), 1);
    }
}

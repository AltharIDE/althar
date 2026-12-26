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
                // Its class is the link's own, under its hover: laid over it, it would keep its ink from it.
                El::new().tag("button").styling(
                    LinkButton::new(child("open"), wher.clone())
                        .class(&STYLES, "where")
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

    /// The web's cases, read and pressed as a person does, in GPUI's test window.
    mod window {
        use std::cell::Cell;

        use super::*;
        use crate::harness::{after, app, attr, find, node, open, page, press, text_of, with_role};
        use gpui_kit::{AnyElement, ParentElement as _, VisualTestContext};

        const WHERE: &str = "PR #106";

        fn commits() -> Vec<PushRequestCommit> {
            vec![
                PushRequestCommit {
                    sha: "4e1c0a2".into(),
                    subject: "Read Retry-After as seconds or a date".into(),
                },
                PushRequestCommit {
                    sha: "9b37f1d".into(),
                    subject: "Name the retry option".into(),
                },
            ]
        }

        fn props(commits: Vec<PushRequestCommit>) -> PushRequestProps {
            PushRequestProps {
                r#where: WHERE.into(),
                commits,
                ..PushRequestProps::default()
            }
        }

        /// A push request of `props` 600 px wide, each push counted in `pushes` where it has one to call.
        fn shown(
            props: PushRequestProps,
            pushes: Option<&Rc<Cell<usize>>>,
        ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
            let pushes = pushes.cloned();
            move |_, _| {
                let request = PushRequest::new("push", props.clone());
                div()
                    .w(px(600.))
                    .child(match pushes.clone() {
                        Some(pushes) => request.on_push(move |_, _| pushes.set(pushes.get() + 1)),
                        None => request,
                    })
                    .into_any_element()
            }
        }

        fn no_button(cx: &mut VisualTestContext) -> bool {
            with_role(Role::Button, cx).is_empty()
        }

        /// The card names where it pushes and who asks, lists the commits in order, and its button pushes.
        #[test]
        fn lists_what_would_go_up_oldest_first_and_pushes_it_once_pressed() {
            let t = words().kit.thread.push_request;
            let pushes = Rc::new(Cell::new(0));
            let mut app = app();
            let cx = open(
                &mut app,
                shown(
                    PushRequestProps {
                        by: Some("Opus 5".into()),
                        ..props(commits())
                    },
                    Some(&pushes),
                ),
            );
            let card = node(Role::Article, &t.label(WHERE), cx);
            assert!(text_of(&card, cx).contains(&t.asks("Opus 5")));
            let items: Vec<String> = with_role(Role::ListItem, cx)
                .iter()
                .map(|item| text_of(item, cx))
                .collect();
            assert_eq!(
                items,
                [
                    "4e1c0a2Read Retry-After as seconds or a date",
                    "9b37f1dName the retry option"
                ]
            );
            press(Role::Button, &t.push_label(2., WHERE), cx);
            assert_eq!(pushes.get(), 1);
        }

        /// Where it pushes darkens under the pointer where it opens, as the kit's link does, over its class's ink.
        #[test]
        fn where_it_opens_darkens_under_the_pointer() {
            let mut app = app();
            let cx = open(&mut app, |_, _| {
                (div().w(px(600.)))
                    .child(PushRequest::new("push", props(commits())).on_open(|_, _| {}))
                    .into_any_element()
            });
            let t = words().kit.thread.push_request;
            let link = node(Role::Button, &t.open_label(WHERE), cx);
            let ink = |cx: &mut VisualTestContext| {
                page(cx);
                cx.update(|window, _| {
                    (althar_kit::observe::painted_text(window).into_iter())
                        .find(|line| line.text == WHERE)
                        .map(|line| line.color)
                })
                .expect("where it pushes")
            };
            let rest = ink(cx);
            cx.simulate_mouse_move(link.bounds.center(), None, gpui_kit::Modifiers::none());
            after(std::time::Duration::from_secs(1), cx);
            after(std::time::Duration::from_secs(1), cx);
            let over = ink(cx);
            assert!(over.l < rest.l, "{over:?} {rest:?}");
        }

        /// Its button and its list's last line count the commits it doesn't list.
        #[test]
        fn counts_every_commit_that_would_go_up_where_it_lists_only_the_first_few() {
            let t = words().kit.thread.push_request;
            let pushes = Rc::new(Cell::new(0));
            let mut app = app();
            let cx = open(
                &mut app,
                shown(
                    PushRequestProps {
                        count: Some(14),
                        ..props(commits())
                    },
                    Some(&pushes),
                ),
            );
            assert!(page(cx).contains(&t.more(12.)));
            let button = node(Role::Button, &t.push_label(14., WHERE), cx);
            assert!(text_of(&button, cx).contains(&t.push(14.)));
        }

        /// A branch that moved says so over what is on it now, which can still be pushed.
        #[test]
        fn says_the_branch_moved_and_offers_what_is_on_it_now() {
            let t = words().kit.thread.push_request;
            let pushes = Rc::new(Cell::new(0));
            let mut app = app();
            let cx = open(
                &mut app,
                shown(
                    PushRequestProps {
                        moved: true,
                        ..props(commits().split_off(1))
                    },
                    Some(&pushes),
                ),
            );
            assert!(page(cx).contains(t.moved));
            assert!(find(Role::Button, &t.push_label(1., WHERE), cx).is_some());
        }

        /// A branch with nothing new says so, and has no button.
        #[test]
        fn offers_nothing_to_push_where_the_branch_has_nothing_new() {
            let t = words().kit.thread.push_request;
            let pushes = Rc::new(Cell::new(0));
            let mut app = app();
            let cx = open(
                &mut app,
                shown(
                    PushRequestProps {
                        count: Some(0),
                        moved: true,
                        ..props(Vec::new())
                    },
                    Some(&pushes),
                ),
            );
            assert!(page(cx).contains(&t.nothing_new(WHERE)));
            assert!(no_button(cx));
        }

        /// Each reason the branch can't go up is said in its own words, never as nothing new or as moved.
        #[test]
        fn says_why_what_is_on_the_branch_cant_go_up_and_what_would_let_it_with_no_push() {
            let t = words().kit.thread.push_request;
            let pushes = Rc::new(Cell::new(0));
            let mut app = app();
            let cx = open(
                &mut app,
                shown(
                    PushRequestProps {
                        count: Some(0),
                        moved: true,
                        blocked: Some(PushBlocked::Rewritten),
                        ..props(Vec::new())
                    },
                    Some(&pushes),
                ),
            );
            let read = page(cx);
            assert!(read.contains(&t.blocked.rewritten(WHERE)), "{read}");
            // Not that nothing is new, nor the branch shown as it is now: neither is so.
            assert!(!read.contains(&t.nothing_new(WHERE)));
            assert!(!read.contains(t.moved));
            assert!(no_button(cx));
            let cx = open(
                &mut app,
                shown(
                    PushRequestProps {
                        moved: true,
                        blocked: Some(PushBlocked::Behind),
                        ..props(commits())
                    },
                    Some(&pushes),
                ),
            );
            assert!(page(cx).contains(&t.blocked.behind(WHERE)));
            assert!(no_button(cx));
            let cx = open(
                &mut app,
                shown(
                    PushRequestProps {
                        moved: true,
                        blocked: Some(PushBlocked::Unknown),
                        ..props(Vec::new())
                    },
                    Some(&pushes),
                ),
            );
            assert!(page(cx).contains(&t.blocked.unknown(WHERE)));
        }

        /// A push under way shows on its button; a card given nothing to call has none.
        #[test]
        fn is_busy_while_it_pushes_and_has_no_push_without_one_to_call() {
            let t = words().kit.thread.push_request;
            let pushes = Rc::new(Cell::new(0));
            let mut app = app();
            let cx = open(
                &mut app,
                shown(
                    PushRequestProps {
                        pushing: true,
                        ..props(commits())
                    },
                    Some(&pushes),
                ),
            );
            let button = node(Role::Button, &t.push_label(2., WHERE), cx);
            assert_eq!(attr(&button, "aria-busy").as_deref(), Some("true"));
            let cx = open(&mut app, shown(props(commits()), None));
            assert!(no_button(cx));
        }

        /// Pushed, replaced or closed, it says which and keeps its commits, with nothing to press.
        #[test]
        fn stays_as_a_record_once_settled_with_no_push() {
            let t = words().kit.thread.push_request;
            let pushes = Rc::new(Cell::new(0));
            let settled = |state| PushRequestProps {
                state,
                ..props(commits())
            };
            let mut app = app();
            let cx = open(&mut app, shown(settled(PushState::Pushed), Some(&pushes)));
            let card = with_role(Role::Article, cx).remove(0);
            assert!(text_of(&card, cx).contains(&format!("{} · {WHERE}", t.pushed)));
            assert!(no_button(cx));
            let cx = open(&mut app, shown(settled(PushState::Replaced), Some(&pushes)));
            assert!(page(cx).contains(t.replaced_note));
            let cx = open(&mut app, shown(settled(PushState::Closed), Some(&pushes)));
            assert!(page(cx).contains(&t.closed_note(WHERE)));
            assert!(no_button(cx));
        }
    }
}

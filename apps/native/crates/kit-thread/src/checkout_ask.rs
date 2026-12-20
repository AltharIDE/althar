//! `thread/CheckoutAsk`: what Althar asks before a Local task takes the person's checkout (ADR-091). It has changes
//! that aren't committed, which nothing switches under, stashes or resets; or it is on a branch of the person's own,
//! which it goes back to once the task is settled. Each way on is a button: wait until the changes are committed,
//! check out the task's branch, start the task from the person's branch, or start it in a worktree instead.
//!
//! Only files git tracks are changes, listed by name. Files it doesn't track never hold a task back (DEV-322): where
//! the checkout has some, a line under the list counts them, by the folders most are in, and says they stay as they
//! are. In the middle of a merge or a rebase, it waits for that to finish, never asking for a commit of what didn't
//! change.
//!
//! Answered once, the rest wait for the runtime, which moves on and takes the card with the call: every way on is
//! disabled, and the one pressed is busy.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    foundations::IconName,
    primitives::{AskCard, AskFoot, Button, ButtonVariant, FileChips, HandedFile, LinkButton},
    text::{Line, Typed as _},
    theme::colour,
};
use althar_words::{args::KitThreadCheckoutAskUntrackedUntracked, words};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement, Refineable, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use serde::{Deserialize, Serialize};

/// A way on from the checkout's holdup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckoutAnswer {
    Wait,
    Worktree,
    Switch,
    FromBranch,
}

/// What holds the checkout: changes not committed, or a branch of the person's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Holdup {
    #[default]
    Changes,
    Branch,
}

/// A step of git's the checkout is in the middle of: `am`, patches being applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum CheckoutMidway {
    #[serde(rename = "merge")]
    Merge,
    #[serde(rename = "rebase")]
    Rebase,
    #[serde(rename = "cherry-pick")]
    CherryPick,
    #[serde(rename = "revert")]
    Revert,
    #[serde(rename = "am")]
    Am,
}

impl CheckoutMidway {
    /// Its name, as the words take it.
    pub fn name(self) -> &'static str {
        match self {
            CheckoutMidway::Merge => "merge",
            CheckoutMidway::Rebase => "rebase",
            CheckoutMidway::CherryPick => "cherry-pick",
            CheckoutMidway::Revert => "revert",
            CheckoutMidway::Am => "am",
        }
    }
}

/// The files git doesn't track in the checkout: how many, and the top-level folders most of them are in, the most
/// first.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CheckoutUntracked {
    pub count: u32,
    #[serde(default)]
    pub folders: Vec<String>,
}

/// What a story's JSON gives it, beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CheckoutAskProps {
    pub repository: SharedString,
    pub holdup: Holdup,
    /// For changes not committed: which files git tracks.
    pub files: Vec<SharedString>,
    /// For changes: the files git doesn't track there, which stay as they are; none where it has none.
    pub untracked: Option<CheckoutUntracked>,
    /// For changes: a step of git's under way, which counts as them.
    pub midway: Option<CheckoutMidway>,
    /// The branch the checkout is on; none where it is detached.
    pub branch: Option<SharedString>,
}

type OnAnswer = Rc<dyn Fn(CheckoutAnswer, &mut Window, &mut App)>;

/// What Althar asks before a Local task takes the person's checkout.
#[derive(IntoElement)]
pub struct CheckoutAsk {
    id: ElementId,
    props: CheckoutAskProps,
    on_answer: Option<OnAnswer>,
    style: StyleRefinement,
}

impl CheckoutAsk {
    pub fn new(id: impl Into<ElementId>, props: CheckoutAskProps) -> CheckoutAsk {
        CheckoutAsk {
            id: id.into(),
            props,
            on_answer: None,
            style: StyleRefinement::default(),
        }
    }

    /// A way on, chosen: called once, as the rest then wait for the runtime.
    pub fn on_answer(
        mut self,
        on: impl Fn(CheckoutAnswer, &mut Window, &mut App) + 'static,
    ) -> CheckoutAsk {
        self.on_answer = Some(Rc::new(on));
        self
    }
}

impl Styled for CheckoutAsk {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What was said, kept across frames.
#[derive(Default)]
struct Said(Option<CheckoutAnswer>);

impl RenderOnce for CheckoutAsk {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.thread.checkout_ask;
        let theme = cx.theme().tokens;
        let id = self.id;
        let props = self.props;
        let said_state = window.use_keyed_state((id.clone(), "said"), cx, |_, _| Said::default());
        let said = said_state.read(cx).0;
        let changes = props.holdup == Holdup::Changes;
        let branch = props.branch.as_deref();
        let what = match (changes, props.midway) {
            (false, _) => t.branch(&props.repository, branch.unwrap_or("")),
            (true, None) => t.changes(&props.repository, branch),
            (true, Some(midway)) => t.midway(&props.repository, midway.name(), branch),
        };
        // Answered once: the runtime moves on, and the card goes with the call.
        let answer = {
            let on_answer = self.on_answer.clone();
            let said_state = said_state.clone();
            move |choice: CheckoutAnswer| {
                let on_answer = on_answer.clone();
                let said_state = said_state.clone();
                move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                    if said_state.read(cx).0.is_some() {
                        return;
                    }
                    said_state.update(cx, |said, cx| {
                        said.0 = Some(choice);
                        cx.notify();
                    });
                    if let Some(on) = &on_answer {
                        on(choice, window, cx);
                    }
                }
            }
        };
        let way = |key: &'static str, label: &str, choice: CheckoutAnswer| {
            Button::new((id.clone(), key), SharedString::from(label.to_owned()))
                .disabled(said.is_some())
                .busy(said == Some(choice))
                .on_click(answer(choice))
        };
        let first = match changes {
            true => way(
                "wait",
                if props.midway.is_none() {
                    t.wait
                } else {
                    t.wait_finished
                },
                CheckoutAnswer::Wait,
            ),
            false => way("switch", t.switch, CheckoutAnswer::Switch),
        }
        .variant(ButtonVariant::Signal);
        let from_branch = match (props.holdup, branch) {
            (Holdup::Branch, Some(branch)) => Some(
                LinkButton::new((id.clone(), "from-branch"), t.from_branch(branch))
                    .disabled(said.is_some())
                    .on_click(answer(CheckoutAnswer::FromBranch)),
            ),
            _ => None,
        };
        let untracked = props
            .untracked
            .as_ref()
            .filter(|untracked| changes && untracked.count > 0)
            .map(|untracked| {
                let folders: Vec<&str> = untracked.folders.iter().map(String::as_str).collect();
                div()
                    .mt(px(8.))
                    .text_size(px(12.))
                    .line_height(Line::Times(1.45))
                    .text_color(colour(theme.t_3))
                    .child(t.untracked(&KitThreadCheckoutAskUntrackedUntracked {
                        count: f64::from(untracked.count),
                        folders: &folders,
                    }))
            });
        let files = (changes && !props.files.is_empty()).then(|| {
            FileChips::new(
                (id.clone(), "files"),
                props
                    .files
                    .iter()
                    .map(|path| HandedFile {
                        path: path.clone(),
                        add: None,
                    })
                    .collect(),
            )
        });
        let mut card = AskCard::new(id.clone(), IconName::Folder, t.kicker)
            .who(t.who)
            .what(what)
            .children(files)
            .children(untracked)
            .child(
                AskFoot::new()
                    .child(first)
                    .child(way("worktree", t.worktree, CheckoutAnswer::Worktree))
                    .children(from_branch),
            );
        card.style().refine(&self.style);
        card
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{IntoElement as _, VisualTestContext, accesskit};

    use super::*;
    use crate::test_window::{app, click, nodes, open};

    fn props(holdup: Holdup) -> CheckoutAskProps {
        CheckoutAskProps {
            repository: "kestrel-ios".into(),
            holdup,
            files: vec!["Kestrel/Views/LoginView.swift".into()],
            untracked: None,
            midway: None,
            branch: Some("feature/onboarding".into()),
        }
    }

    fn button(name: &str, cx: &mut VisualTestContext) -> Option<althar_kit::observe::Node> {
        nodes(cx).into_iter().find(|node| {
            node.node.role() == accesskit::Role::Button && node.node.label() == Some(name)
        })
    }

    /// In the middle of a rebase with nothing tracked changed: it waits for the rebase, never for a commit.
    #[test]
    fn midway_waits_for_the_step_never_a_commit() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let mut props = props(Holdup::Changes);
            props.files.clear();
            props.midway = Some(CheckoutMidway::Rebase);
            CheckoutAsk::new("ask", props).into_any_element()
        });
        let t = &words().kit.thread.checkout_ask;
        assert!(button(t.wait_finished, cx).is_some());
        assert!(button(t.wait, cx).is_none());
    }

    /// Answered once: the rest wait for the runtime.
    #[test]
    fn answered_once() {
        let mut app = app();
        let said: Rc<RefCell<Vec<CheckoutAnswer>>> = Rc::default();
        let kept = said.clone();
        let cx = open(&mut app, move |_, _| {
            let kept = kept.clone();
            CheckoutAsk::new("ask", props(Holdup::Changes))
                .on_answer(move |answer, _, _| kept.borrow_mut().push(answer))
                .into_any_element()
        });
        let t = &words().kit.thread.checkout_ask;
        let wait = button(t.wait, cx).expect("wait");
        click(wait.bounds.center(), cx);
        assert_eq!(*said.borrow(), vec![CheckoutAnswer::Wait]);
        let worktree = button(t.worktree, cx).expect("worktree");
        click(worktree.bounds.center(), cx);
        assert_eq!(*said.borrow(), vec![CheckoutAnswer::Wait]);
    }

    /// On a branch of the person's own: the task can start from it.
    #[test]
    fn a_branch_offers_to_start_from_it() {
        let mut app = app();
        let said: Rc<RefCell<Vec<CheckoutAnswer>>> = Rc::default();
        let kept = said.clone();
        let cx = open(&mut app, move |_, _| {
            let kept = kept.clone();
            CheckoutAsk::new("ask", props(Holdup::Branch))
                .on_answer(move |answer, _, _| kept.borrow_mut().push(answer))
                .into_any_element()
        });
        let name = words().kit.thread.checkout_ask.from_branch("feature/onboarding");
        let from = button(&name, cx).expect("start from the branch");
        click(from.bounds.center(), cx);
        assert_eq!(*said.borrow(), vec![CheckoutAnswer::FromBranch]);
    }
}

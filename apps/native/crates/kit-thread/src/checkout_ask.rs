//! `thread/CheckoutAsk`: what Althar asks before a Local task takes the person's checkout (ADR-091): it has changes
//! that aren't committed, which nothing switches under, stashes or resets; or it is on a branch of the person's own,
//! which it goes back to once the task is settled. Each way on in a button: wait until the changes are committed, check
//! out the task's branch, start the task from the person's branch, or start it in a worktree instead.
//!
//! Only files git tracks are changes, listed by name. Files it doesn't track never hold a task back (DEV-322): where
//! the checkout has some, a line under the list counts them, by the folders most are in, and says they stay as they
//! are. In the middle of a merge or a rebase, it waits for that to finish, never asking for a commit of what didn't
//! change.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    foundations::IconName,
    primitives::{AskCard, AskFoot, Button, ButtonVariant, FileChips, HandedFile, LinkButton},
};
use althar_words::{
    types::{CheckoutAskText, KitThreadCheckoutAskUntrackedUntracked},
    words,
};
use gpui_kit::{App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/CheckoutAsk/CheckoutAsk.module.css");

/// What the person answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckoutAnswer {
    Wait,
    Worktree,
    Switch,
    FromBranch,
}

impl CheckoutAnswer {
    /// Its name on the wire: `wait`, `worktree`, `switch`, `from_branch`.
    pub fn as_str(self) -> &'static str {
        match self {
            CheckoutAnswer::Wait => "wait",
            CheckoutAnswer::Worktree => "worktree",
            CheckoutAnswer::Switch => "switch",
            CheckoutAnswer::FromBranch => "from_branch",
        }
    }
}

/// What holds the task back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckoutHoldup {
    #[default]
    Changes,
    Branch,
}

/// The files git doesn't track in the checkout: how many, and the top-level folders most of them are in, the most first.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CheckoutUntracked {
    pub count: f64,
    pub folders: Vec<String>,
}

/// What a story's JSON gives a checkout ask.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CheckoutAskProps {
    pub repository: SharedString,
    pub holdup: CheckoutHoldup,
    /// For changes not committed: which files git tracks.
    pub files: Vec<SharedString>,
    /// For changes: the files git doesn't track there, which stay as they are; none where it has none.
    pub untracked: Option<CheckoutUntracked>,
    /// For changes: a step of git's under way (`merge`, `rebase`, `cherry-pick`, `revert`, `am`), which counts as them.
    pub midway: Option<SharedString>,
    /// The branch the checkout is on; none where it is detached.
    pub branch: Option<SharedString>,
}

type Answer = Rc<dyn Fn(CheckoutAnswer, &mut Window, &mut App)>;

/// The ask before a task takes the checkout.
#[derive(IntoElement)]
pub struct CheckoutAsk {
    id: ElementId,
    props: CheckoutAskProps,
    on_answer: Option<Answer>,
    text: CheckoutAskText,
}

impl CheckoutAsk {
    pub fn new(id: impl Into<ElementId>, props: CheckoutAskProps) -> CheckoutAsk {
        CheckoutAsk {
            id: id.into(),
            props,
            on_answer: None,
            text: words().kit.thread.checkout_ask,
        }
    }

    /// Told once: the runtime moves on, and the card goes with the call.
    pub fn on_answer(
        mut self,
        on: impl Fn(CheckoutAnswer, &mut Window, &mut App) + 'static,
    ) -> CheckoutAsk {
        self.on_answer = Some(Rc::new(on));
        self
    }
}

/// The count of untracked files worth a line.
fn has_untracked(untracked: &CheckoutUntracked) -> bool {
    untracked.count > 0.
}

/// Answered once: a second press, before the runtime moves on, says nothing.
fn first_answer(said: &mut Option<CheckoutAnswer>, choice: CheckoutAnswer) -> bool {
    if said.is_some() {
        return false;
    }
    *said = Some(choice);
    true
}

impl RenderOnce for CheckoutAsk {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let CheckoutAsk {
            id,
            props,
            on_answer,
            text: t,
        } = self;
        let child = |what: &str| {
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.to_owned().into())
        };
        let said = window.use_keyed_state(child("said"), cx, |_, _| None::<CheckoutAnswer>);
        let answered = *said.read(cx);
        let changes = props.holdup == CheckoutHoldup::Changes;
        let branch = props.branch.as_deref();
        let repository = props.repository.as_ref();
        let what = if !changes {
            t.branch(repository, branch.unwrap_or(""))
        } else {
            match &props.midway {
                None => t.changes(repository, branch),
                Some(step) => t.midway(repository, step, branch),
            }
        };
        let button = |name: CheckoutAnswer, label: String, variant: ButtonVariant| {
            let said = said.clone();
            let on = on_answer.clone();
            Button::new(child(name.as_str()), label)
                .variant(variant)
                .disabled(answered.is_some())
                .busy(answered == Some(name))
                .on_click(move |_, window, cx| {
                    let first = said.update(cx, |said, cx| {
                        let first = first_answer(said, name);
                        cx.notify();
                        first
                    });
                    if let (true, Some(on)) = (first, &on) {
                        on(name, window, cx);
                    }
                })
        };
        let mut foot = AskFoot::new();
        if changes {
            let label = if props.midway.is_none() {
                t.wait
            } else {
                t.wait_finished
            };
            foot = foot.child(button(
                CheckoutAnswer::Wait,
                label.to_owned(),
                ButtonVariant::Signal,
            ));
        } else {
            foot = foot.child(button(
                CheckoutAnswer::Switch,
                t.switch.to_owned(),
                ButtonVariant::Signal,
            ));
        }
        foot = foot.child(button(
            CheckoutAnswer::Worktree,
            t.worktree.to_owned(),
            ButtonVariant::Default,
        ));
        if let (CheckoutHoldup::Branch, Some(branch)) = (props.holdup, branch) {
            let said = said.clone();
            let on = on_answer.clone();
            foot = foot.child(
                LinkButton::new(
                    child(CheckoutAnswer::FromBranch.as_str()),
                    t.from_branch(branch),
                )
                .disabled(answered.is_some())
                .on_click(move |_, window, cx| {
                    let first = said.update(cx, |said, cx| {
                        let first = first_answer(said, CheckoutAnswer::FromBranch);
                        cx.notify();
                        first
                    });
                    if let (true, Some(on)) = (first, &on) {
                        on(CheckoutAnswer::FromBranch, window, cx);
                    }
                }),
            );
        }
        let mut card = AskCard::new(id.clone(), IconName::Folder, t.kicker)
            .who(t.who)
            .what(what);
        if changes && !props.files.is_empty() {
            let files = props
                .files
                .iter()
                .map(|path| HandedFile {
                    path: path.clone(),
                    add: None,
                })
                .collect();
            card = card.child(FileChips::new(child("files"), files));
        }
        if changes
            && let Some(untracked) = props
                .untracked
                .as_ref()
                .filter(|untracked| has_untracked(untracked))
        {
            {
                let folders: Vec<&str> = untracked.folders.iter().map(String::as_str).collect();
                let line = t.untracked(&KitThreadCheckoutAskUntrackedUntracked {
                    count: untracked.count,
                    folders: &folders,
                });
                card = card.child(el(&STYLES, "untracked").tag("p").text(line));
            }
        }
        card.child(foot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_once() {
        let mut said = None;
        assert!(first_answer(&mut said, CheckoutAnswer::Wait));
        assert!(!first_answer(&mut said, CheckoutAnswer::Worktree));
        assert_eq!(said, Some(CheckoutAnswer::Wait));
    }

    #[test]
    fn names_answers_as_the_wire_does() {
        assert_eq!(CheckoutAnswer::FromBranch.as_str(), "from_branch");
        assert_eq!(CheckoutAnswer::Switch.as_str(), "switch");
    }

    #[test]
    fn untracked_files_are_counted_only_where_there_are_some() {
        assert!(!has_untracked(&CheckoutUntracked::default()));
        assert!(has_untracked(&CheckoutUntracked {
            count: 412.,
            folders: vec!["dist".to_owned()],
        }));
    }

    #[test]
    fn reads_story_props() {
        let props: CheckoutAskProps = serde_json::from_str(
            r#"{ "repository": "kestrel-ios", "holdup": "branch", "files": [], "branch": "main", "untracked": { "count": 1, "folders": [] } }"#,
        )
        .unwrap();
        assert_eq!(props.holdup, CheckoutHoldup::Branch);
        assert_eq!(props.branch.as_deref(), Some("main"));
        assert!(props.midway.is_none());
    }
}

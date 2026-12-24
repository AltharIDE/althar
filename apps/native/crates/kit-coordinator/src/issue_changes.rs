//! `coordinator/IssueChanges`: the changes the coordinator proposes to issues in the person's tracker, on a card they
//! apply or discard; applied or discarded, one line saying so.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::{Rhythm, focus_quietly, safe_href},
    foundations::{Brand, BrandMark},
    primitives::{Button, ButtonVariant, LinkButton, Problem, ProblemSize, after_frame},
};
use althar_words::{args::IssueChange as ChangeWords, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("coordinator/IssueChanges/IssueChanges.module.css");

/// One thing changed on an issue.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueChange {
    pub field: SharedString,
    #[serde(default)]
    pub to: Option<SharedString>,
    #[serde(default)]
    pub add: Option<Vec<SharedString>>,
    #[serde(default)]
    pub remove: Option<Vec<SharedString>>,
}

/// One issue and what changes on it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueChangesIssue {
    pub mark: Brand,
    pub source: SharedString,
    pub key: SharedString,
    pub href: SharedString,
    pub title: SharedString,
    #[serde(default)]
    pub from: Option<SharedString>,
    #[serde(default)]
    pub became: Option<SharedString>,
    pub changes: Vec<IssueChange>,
    #[serde(default)]
    pub applied: Option<bool>,
    #[serde(default)]
    pub error: Option<SharedString>,
}

/// Where the changes stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IssueChangesState {
    Pending,
    Applying,
    Failed,
    Applied,
    Discarded,
}

/// What a story's JSON gives it beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueChangesProps {
    pub issues: Vec<IssueChangesIssue>,
    #[serde(default)]
    pub note: Option<SharedString>,
    #[serde(default)]
    pub note_href: Option<SharedString>,
    #[serde(default)]
    pub task: Option<SharedString>,
    pub state: IssueChangesState,
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// The changes.
#[derive(IntoElement)]
pub struct IssueChanges {
    id: ElementId,
    props: IssueChangesProps,
    on_apply: Option<Then>,
    on_discard: Option<Then>,
    on_always_at_once: Option<Then>,
    on_always_ask: Option<Then>,
}

impl IssueChanges {
    pub fn new(id: impl Into<ElementId>, props: IssueChangesProps) -> IssueChanges {
        IssueChanges {
            id: id.into(),
            props,
            on_apply: None,
            on_discard: None,
            on_always_at_once: None,
            on_always_ask: None,
        }
    }

    pub fn on_apply(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> IssueChanges {
        self.on_apply = Some(Rc::new(on));
        self
    }

    pub fn on_discard(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> IssueChanges {
        self.on_discard = Some(Rc::new(on));
        self
    }

    pub fn on_always_at_once(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> IssueChanges {
        self.on_always_at_once = Some(Rc::new(on));
        self
    }

    pub fn on_always_ask(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> IssueChanges {
        self.on_always_ask = Some(Rc::new(on));
        self
    }
}

/// A change as its words read it.
fn read<T>(change: &IssueChange, read: impl FnOnce(&ChangeWords<'_>) -> T) -> T {
    let add: Option<Vec<&str>> = change
        .add
        .as_ref()
        .map(|list| list.iter().map(SharedString::as_ref).collect());
    let remove: Option<Vec<&str>> = change
        .remove
        .as_ref()
        .map(|list| list.iter().map(SharedString::as_ref).collect());
    read(&ChangeWords {
        field: &change.field,
        to: change.to.as_deref(),
        add: add.as_deref(),
        remove: remove.as_deref(),
    })
}

/// A link that opens a new tab, its words saying so.
fn link(id: ElementId, classes: &'static str, url: String, words_of: SharedString) -> El {
    let new_tab = words().kit.coordinator.issue_changes.new_tab;
    let name = format!("{words_of} {new_tab}");
    el(&STYLES, classes)
        .tag("a")
        .attr("href", url.clone())
        .attr("target", "_blank")
        .on(div()
            .id(id)
            .role(Role::Link)
            .tab_index(0)
            .aria_label(name)
            .on_click(move |_, _, cx| althar_kit::links::open(&url, cx)))
        .observed()
        // Its words alone, so it stands in its line; its name says it opens a tab.
        .text(words_of)
}

/// The issue's key: a link to it where its address is safe.
fn key_of(id: &ElementId, at: usize, issue: &IssueChangesIssue) -> El {
    match safe_href(Some(&issue.href)) {
        Some(url) => link(
            (id.clone(), SharedString::from(format!("key-{at}"))).into(),
            "key",
            url,
            issue.key.clone(),
        ),
        None => el(&STYLES, "key").tag("span").text(issue.key.clone()),
    }
}

/// Why it changed, linked where it says where.
fn why(id: &ElementId, note: SharedString, href: Option<&SharedString>) -> El {
    match safe_href(href.map(SharedString::as_ref)) {
        Some(url) => link((id.clone(), "why").into(), "pr", url, note),
        None => El::new().tag("span").text(note),
    }
}

impl RenderOnce for IssueChanges {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.coordinator.issue_changes;
        let id = self.id.clone();
        let props = self.props;
        let state = props.state;
        let settled = matches!(
            state,
            IssueChangesState::Applied | IssueChangesState::Discarded
        );
        // Settled while focus had nowhere to be (a button of its own went), it takes it.
        // Pressed here: the button that had focus goes with the card.
        let pressed = window.use_keyed_state((id.clone(), "pressed"), cx, |_, _| false);
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |window, cx| {
            (
                !settled,
                althar_kit::control::focus_handle(&(id.clone(), "line").into(), window, cx),
            )
        });
        let (was_open, focus) = kept.read(cx).clone();
        if was_open && settled && (*pressed.read(cx) || window.focused(cx).is_none()) {
            let focus = focus.clone();
            after_frame(window, cx, move |window, cx| {
                focus_quietly(&focus, None, window, cx)
            });
        }
        if was_open == settled {
            kept.update(cx, |kept, _| kept.0 = !settled);
        }
        if settled {
            return line(&id, &props, focus, self.on_always_ask);
        }
        let applying = state == IssueChangesState::Applying;
        let failed = state == IssueChangesState::Failed;
        let mut sources: Vec<&str> = Vec::new();
        for issue in &props.issues {
            if !sources.contains(&&*issue.source) {
                sources.push(&issue.source);
            }
        }
        let kicker = text.kicker(&sources);
        let head = el(&STYLES, "head")
            .tag("p")
            .when_some(props.issues.first(), |head, issue| {
                head.child(
                    el(&STYLES, "mark")
                        .tag("svg")
                        .styling(BrandMark::new(issue.mark).size(11.)),
                )
            })
            .child(El::new().tag("span").text(kicker.clone()))
            .when(props.task.is_some() || props.note.is_some(), |head| {
                head.child(
                    el(&STYLES, "why")
                        .tag("span")
                        .when_some(props.task.clone(), |line, task| {
                            line.child(el(&STYLES, "task").tag("span").text(task))
                        })
                        .when_some(props.note.clone(), |line, note| {
                            line.child(why(&id, note, props.note_href.as_ref()))
                        }),
                )
            });
        let issues = el(&STYLES, "issues")
            .tag("ul")
            .on(div().id((id.clone(), "issues")).role(Role::List))
            .observed()
            .children(
                props
                    .issues
                    .iter()
                    .enumerate()
                    .map(|(at, issue)| issue_of(&id, at, issue, failed)),
            );
        let has_foot = self.on_apply.is_some()
            || self.on_discard.is_some()
            || self.on_always_at_once.is_some()
            || applying
            || failed;
        let foot = has_foot.then(|| {
            let note = el(&STYLES, "note")
                .tag("span")
                .live((id.clone(), "note"))
                .when(failed, |note| note.class(&STYLES, "noteFailed"))
                .when(applying, |note| note.text(text.applying))
                .when(!applying && failed, |note| note.text(text.failed))
                .when_some(
                    self.on_always_at_once
                        .clone()
                        .filter(|_| !applying && !failed),
                    |note, on| {
                        note.inline(
                            LinkButton::new((id.clone(), "always"), text.always_at_once)
                                .on_click(move |_, window, cx| on(window, cx)),
                        )
                    },
                );
            el(&STYLES, "foot")
                .child(note)
                .when_some(self.on_discard.clone().filter(|_| !applying), |foot, on| {
                    let pressed = pressed.clone();
                    foot.element(
                        Button::new((id.clone(), "discard"), text.discard)
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, window, cx| {
                                pressed.update(cx, |pressed, _| *pressed = true);
                                on(window, cx)
                            }),
                    )
                })
                .when_some(self.on_apply.clone(), |foot, on| {
                    let pressed = pressed.clone();
                    foot.element(
                        Button::new(
                            (id.clone(), "apply"),
                            if failed { text.apply_again } else { text.apply },
                        )
                        .variant(ButtonVariant::Signal)
                        .busy(applying)
                        .on_click(move |_, window, cx| {
                            pressed.update(cx, |pressed, _| *pressed = true);
                            on(window, cx)
                        }),
                    )
                })
        });
        el(&STYLES, "card")
            .tag("article")
            .attr("data-rhythm", Rhythm::Card.name())
            .on(div()
                .id(id.clone())
                .role(Role::Article)
                .aria_label(SharedString::from(kicker)))
            .observed()
            .child(head)
            .child(issues)
            .when_some(foot, |card, foot| card.child(foot))
            .into_any_element()
    }
}

fn issue_of(id: &ElementId, at: usize, issue: &IssueChangesIssue, failed: bool) -> El {
    let text = &words().kit.coordinator.issue_changes;
    let comment = issue
        .changes
        .iter()
        .find(|change| &*change.field == "comment");
    let rest: Vec<&IssueChange> = issue
        .changes
        .iter()
        .filter(|change| &*change.field != "comment")
        .collect();
    let which = el(&STYLES, "which")
        .tag("p")
        .child(
            el(&STYLES, "issueTitle")
                .tag("span")
                .text(issue.title.clone()),
        )
        .child(key_of(id, at, issue));
    let changes = (!rest.is_empty()).then(|| {
        el(&STYLES, "changes")
            .tag("p")
            .children(rest.into_iter().map(|change| {
                let (what, to) = read(change, |words_of| text.parts(words_of));
                let moved = issue.from.as_ref().filter(|from| {
                    !from.is_empty() && matches!(&*change.field, "status" | "close")
                });
                let what_of = |words_of: String| el(&STYLES, "what").tag("span").text(words_of);
                let to_of = |words_of: SharedString| el(&STYLES, "to").tag("span").text(words_of);
                let span = el(&STYLES, "change").tag("span");
                match (moved, to) {
                    (Some(from), to) => {
                        let target: SharedString = if &*change.field == "close" {
                            issue
                                .became
                                .clone()
                                .unwrap_or_else(|| text.closed_to.into())
                        } else {
                            to.unwrap_or_default().into()
                        };
                        span.child(what_of(from.to_string()))
                            .text(" ")
                            .child(el(&STYLES, "arrow").tag("span").text("→"))
                            .text(" ")
                            .child(to_of(target))
                    }
                    (None, None) => span.child(to_of(what.into())),
                    (None, Some(to)) => span.child(what_of(what)).text(" ").child(to_of(to.into())),
                }
            }))
    });
    el(&STYLES, "issue")
        .tag("li")
        .on(div()
            .id((id.clone(), SharedString::from(format!("issue-{at}"))))
            .role(Role::ListItem))
        .observed()
        .child(which)
        .when_some(changes, |li, changes| li.child(changes))
        .when_some(
            comment.and_then(|comment| comment.to.clone()),
            |li, said| li.child(el(&STYLES, "comment").tag("p").text(said)),
        )
        .when(failed && issue.applied == Some(true), |li| {
            li.child(el(&STYLES, "done").tag("p").text(text.applied_one))
        })
        .when_some(
            issue
                .error
                .clone()
                .filter(|_| failed && issue.applied == Some(false)),
            |li, error| {
                li.element(
                    Problem::new(
                        (id.clone(), SharedString::from(format!("error-{at}"))),
                        error,
                    )
                    .size(ProblemSize::Small),
                )
            },
        )
}

/// Applied or discarded: one line saying what was done.
fn line(
    id: &ElementId,
    props: &IssueChangesProps,
    focus: gpui_kit::FocusHandle,
    on_always_ask: Option<Then>,
) -> gpui_kit::AnyElement {
    let text = &words().kit.coordinator.issue_changes;
    let state = props.state;
    let discarded = state == IssueChangesState::Discarded;
    let first = props.issues.first();
    let only = first
        .filter(|first| first.changes.len() == 1 && props.issues.len() == 1)
        .and_then(|first| first.changes.first());
    let only_field = only.map(|change| &*change.field);
    let moves = props.issues.iter().all(|issue| {
        issue.from.as_ref().is_some_and(|from| !from.is_empty())
            && issue
                .changes
                .iter()
                .all(|change| matches!(&*change.field, "status" | "close"))
    });
    let said = if discarded {
        Some(text.discarded)
    } else if only_field == Some("comment") {
        Some(text.commented)
    } else if only_field == Some("link") {
        Some(text.linked)
    } else if moves {
        None
    } else {
        Some(text.changed)
    };
    let comment = only
        .filter(|_| !discarded && only_field == Some("comment"))
        .and_then(|change| change.to.clone());
    let what = el(&STYLES, "lineWhat")
        .tag("span")
        .when(discarded, |what| what.class(&STYLES, "struck"))
        .children(props.issues.iter().enumerate().map(|(at, issue)| {
            let said = (!matches!(only_field, Some("comment" | "link"))).then(|| {
                let each: Vec<String> = issue
                    .changes
                    .iter()
                    .map(|change| {
                        read(change, |words_of| {
                            text.change(words_of, issue.from.as_deref(), issue.became.as_deref())
                        })
                    })
                    .collect();
                let each: Vec<&str> = each.iter().map(String::as_str).collect();
                format!(" {}", text.changes(&each))
            });
            el(&STYLES, "lineIssue")
                .tag("span")
                .when(at > 0, |line| {
                    line.child(el(&STYLES, "sep").tag("span").text(" · "))
                })
                .child(key_of(id, at, issue))
                .when_some(said, |line, said| line.text(said))
        }))
        .when_some(props.note.clone().filter(|_| !discarded), |what, note| {
            what.child(
                el(&STYLES, "lineIssue")
                    .tag("span")
                    .child(el(&STYLES, "sep").tag("span").text(" · "))
                    .child(why(id, note, props.note_href.as_ref())),
            )
        });
    let head = el(&STYLES, "lineHead")
        .tag("span")
        .when_some(first, |head, issue| {
            head.child(
                el(&STYLES, "lineMark")
                    .tag("svg")
                    .styling(BrandMark::new(issue.mark).size(12.)),
            )
        })
        .when_some(said, |head, said| {
            head.child(el(&STYLES, "said").tag("span").text(said))
        })
        .child(what)
        .when_some(on_always_ask.filter(|_| !discarded), |head, on| {
            head.element(
                LinkButton::new((id.clone(), "ask"), text.always_ask)
                    .class(&STYLES, "lineAsk")
                    .on_click(move |_, window, cx| on(window, cx)),
            )
        });
    el(&STYLES, "line")
        .tag("article")
        .when(comment.is_some(), |line| line.class(&STYLES, "lineComment"))
        .attr("data-rhythm", Rhythm::Fold.name())
        .on(div().id(id.clone()).role(Role::Article).track_focus(&focus))
        .observed()
        .child(head)
        .when_some(comment, |line, comment| {
            line.child(el(&STYLES, "lineQuote").tag("span").text(comment))
        })
        .into_any_element()
}

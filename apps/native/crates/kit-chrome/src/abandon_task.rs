//! `chrome/AbandonTask`: abandoning a task, asked first. The one thing said is that its branch and worktree stay (a
//! plain task's worktree alone: it has no branch yet). A pull request it has open is offered to close on its host, on
//! as the dialog opens, with its branch there to delete too, off: only what the person leaves on is done, as they
//! press. A merged task abandons only the commits after its pull request: that stays merged, and its lead carries on
//! when the person writes to it. It is the one step; nothing happens until it is pressed, and Cancel, first, has focus
//! as it opens. Abandoned, but a pull request it was to close still open (the host said no), it says so, and offers to
//! close what is left again. A refusal that pressing again can't change (`final`) leaves Close alone, so the dialog
//! offers no step that can only fail again.

use std::rc::Rc;

use althar_kit::css::Module;
use althar_kit::primitives::{Button, ButtonVariant, CheckItem, CheckList, Dialog, Problem};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Window,
};
use serde::Deserialize;

use crate::sheet::{self, Then, bulleted};

static STYLES: Module = Module::new("chrome/AbandonTask/AbandonTask.module.css");

/// `width={460}`.
const WIDTH: f32 = 460.;

/// An open pull request of the task: an id of the caller's, its name in the host's words, and its host.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AbandonChange {
    pub id: SharedString,
    pub name: SharedString,
    pub host: SharedString,
}

/// What the person left on: the pull requests to close, and those whose branch goes too, by id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbandonChoices {
    pub close: Vec<SharedString>,
    pub delete_branch: Vec<SharedString>,
}

/// Its change merged: its last pull request, by name, and how many commits after it are left out.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Merged {
    pub name: SharedString,
    pub commits: u32,
}

/// What a story's JSON gives it, beside its handlers. `held`'s `onShip` is [`AbandonTask::held`]'s handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AbandonTaskProps {
    /// Where its worktree is, as the person would find it; `None` where it has none.
    pub worktree: Option<SharedString>,
    /// Its branch; `None` where it has none yet.
    pub branch: Option<SharedString>,
    /// Its open pull requests, each offered to close on its host.
    pub changes: Vec<AbandonChange>,
    /// Abandoned already, with these pull requests still open: only closing them is offered.
    pub abandoned: bool,
    pub merged: Option<Merged>,
    pub busy: bool,
    /// Why it wasn't abandoned, or a pull request wasn't closed, in plain words.
    pub error: Option<SharedString>,
    /// The error is for good: pressing again can't change it, so only Close, or Leave it open, is offered.
    #[serde(rename = "final")]
    pub final_: bool,
}

/// Commits that wait for Ship: how many, and shipping them.
struct Held {
    commits: u32,
    on_ship: Option<Then>,
}

type OnAbandon = Rc<dyn Fn(&AbandonChoices, &mut Window, &mut App)>;

/// `AbandonTask::new("abandon", props).on_abandon(…).on_close(…)`.
#[derive(IntoElement)]
pub struct AbandonTask {
    id: ElementId,
    props: AbandonTaskProps,
    held: Option<Held>,
    on_abandon: Option<OnAbandon>,
    on_close: Option<Then>,
}

/// A choice's id in the list: closing a pull request, or deleting its branch.
fn close_id(id: &str) -> SharedString {
    format!("close:{id}").into()
}

fn branch_id(id: &str) -> SharedString {
    format!("branch:{id}").into()
}

/// What is on once the list says `next`: a branch goes only with its pull request closed, so turning closing off
/// takes it off too.
pub fn kept_on(next: Vec<SharedString>) -> Vec<SharedString> {
    next.iter()
        .filter(|id| match id.strip_prefix("branch:") {
            Some(change) => next.contains(&close_id(change)),
            None => true,
        })
        .cloned()
        .collect()
}

/// The pull requests closed and the branches deleted, as `on` has them.
pub fn choices(changes: &[AbandonChange], on: &[SharedString]) -> AbandonChoices {
    let closing: Vec<&AbandonChange> = changes
        .iter()
        .filter(|change| on.contains(&close_id(&change.id)))
        .collect();
    AbandonChoices {
        close: closing.iter().map(|change| change.id.clone()).collect(),
        delete_branch: closing
            .iter()
            .filter(|change| on.contains(&branch_id(&change.id)))
            .map(|change| change.id.clone())
            .collect(),
    }
}

impl AbandonTask {
    pub fn new(id: impl Into<ElementId>, props: AbandonTaskProps) -> AbandonTask {
        AbandonTask {
            id: id.into(),
            props,
            held: None,
            on_abandon: None,
            on_close: None,
        }
    }

    /// Commits that wait for Ship: shipping them is offered first, beside settling without them.
    pub fn held(
        mut self,
        commits: u32,
        on_ship: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AbandonTask {
        self.held = Some(Held {
            commits,
            on_ship: Some(Rc::new(on_ship)),
        });
        self
    }

    pub fn on_abandon(
        mut self,
        on: impl Fn(&AbandonChoices, &mut Window, &mut App) + 'static,
    ) -> AbandonTask {
        self.on_abandon = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AbandonTask {
        self.on_close = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for AbandonTask {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.abandon_task;
        let id = self.id;
        let props = self.props;
        // Refused for good: nothing here can change it, so Close is the one way left.
        let over = props.error.is_some() && props.final_;
        // Each pull request closed unless the person says not; no branch deleted unless they say.
        let on = window.use_keyed_state((id.clone(), "on"), cx, {
            let ids: Vec<SharedString> = props
                .changes
                .iter()
                .map(|change| close_id(&change.id))
                .collect();
            move |_, _| ids
        });
        let now = on.read(cx).clone();
        let chosen = choices(&props.changes, &now);
        let items: Vec<CheckItem> = props
            .changes
            .iter()
            .flat_map(|change| {
                let mut items = vec![CheckItem {
                    id: close_id(&change.id),
                    label: t.close(&change.name, &change.host).into(),
                }];
                if chosen.close.contains(&change.id) {
                    items.push(CheckItem {
                        id: branch_id(&change.id),
                        label: t.delete_branch(&change.host).into(),
                    });
                }
                items
            })
            .collect();

        let close = {
            let on = self.on_close.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(on) = &on {
                    on(window, cx);
                }
            }
        };
        let actions: Vec<AnyElement> = if over {
            let close = close.clone();
            vec![
                Button::new(
                    (id.clone(), "dismiss"),
                    if props.abandoned {
                        t.leave_open
                    } else {
                        t.dismiss
                    },
                )
                .on_click(move |_, window, cx| close(window, cx))
                .into_any_element(),
            ]
        } else {
            let mut actions = vec![{
                let close = close.clone();
                Button::new(
                    (id.clone(), "cancel"),
                    if props.abandoned {
                        t.leave_open
                    } else {
                        t.cancel
                    },
                )
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| close(window, cx))
                .into_any_element()
            }];
            if !props.abandoned
                && let Some(held) = &self.held
            {
                let ship = held.on_ship.clone();
                actions.push(
                    Button::new((id.clone(), "ship"), t.ship(held.commits.into()))
                        .disabled(props.busy)
                        .on_click(move |_, window, cx| {
                            if let Some(ship) = &ship {
                                ship(window, cx);
                            }
                        })
                        .into_any_element(),
                );
            }
            let (abandon, chosen) = (self.on_abandon.clone(), chosen.clone());
            actions.push(
                Button::new(
                    (id.clone(), "abandon"),
                    if props.abandoned {
                        t.close_again
                    } else {
                        t.abandon
                    },
                )
                .variant(if props.abandoned {
                    ButtonVariant::Default
                } else {
                    ButtonVariant::Danger
                })
                .busy(props.busy)
                .disabled(props.abandoned && chosen.close.is_empty())
                .on_click(move |_, window, cx| {
                    if let Some(abandon) = &abandon {
                        abandon(&chosen, window, cx);
                    }
                })
                .into_any_element(),
            );
            actions
        };

        let mut body = sheet::body(&STYLES);
        if !props.abandoned
            && (props.merged.is_some() || props.worktree.is_some() || self.held.is_some())
        {
            let mut lines = Vec::new();
            if let Some(held) = &self.held {
                lines.push(t.unshipped(held.commits.into()));
            }
            if let (Some(merged), None) = (&props.merged, &self.held) {
                lines.push(t.merged_commits(merged.commits.into()));
            }
            if props.worktree.is_some() {
                lines.push(
                    match props.branch {
                        None => t.kept_worktree,
                        Some(_) => t.kept,
                    }
                    .to_owned(),
                );
            }
            body = body.child(bulleted(
                &STYLES,
                (id.clone(), "list"),
                lines.into_iter().map(SharedString::from),
            ));
        }
        if !props.changes.is_empty() && !over {
            body = body.element(
                CheckList::new((id.clone(), "changes"), items, now)
                    .label(t.changes)
                    .disabled(props.busy)
                    .on_change(move |next, window, cx| {
                        on.update(cx, |on, _| *on = kept_on(next));
                        window.refresh();
                    }),
            );
        }
        if let Some(error) = props.error.clone() {
            body = body.element(Problem::new((id.clone(), "error"), error));
        }

        let mut dialog = Dialog::new(
            id.clone(),
            if props.abandoned {
                t.abandoned_title
            } else {
                t.title
            },
            close,
        )
        .width(WIDTH)
        .actions(actions)
        .child(body);
        if props.abandoned {
            dialog = dialog.description(t.abandoned_description);
        } else if let Some(merged) = &props.merged {
            dialog = dialog.description(t.merged_description(&merged.name));
        }
        dialog
    }
}

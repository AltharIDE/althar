//! The dialogs over a task: moving it, abandoning it, attaching a pull request, undoing a turn.

use althar_contract::{AttachmentKind, TaskAction, ThreadSnapshot};
use althar_kit_chrome::abandon_task::{
    AbandonChange, AbandonTask, AbandonTaskProps, Merged as AbandonMerged,
};
use althar_kit_chrome::attach_pull_request::{
    AttachPullRequest, AttachPullRequestProps, StartFrom,
};
use althar_kit_chrome::task_menu::move_task::MoveTaskDialog;
use althar_kit_thread::undo_turn::{ErrorKind, UndoTurnDialog};
use althar_words::words;
use gpui_kit::{AnyElement, Context, IntoElement, Window};
use jiff::Timestamp;
use std::rc::Rc;

use super::{Abandoning, Attaching, TaskScreen};
use crate::features::task::changes_view::{OpensIn, changes};
use crate::features::task::model::{TaskModel, ToClose, presses};
use crate::features::task::moving;
use crate::features::task::turn_undo::{Asked, RefusedFor};
use crate::shared::code::picture_view::pictures;
use crate::shared::models::catalog::on_worker;
use crate::shared::models::view::{OnChoice, worker_choice};
use crate::shared::words::short_folder;

impl TaskScreen {
    /// What the task changed, over it, while it is open.
    pub(super) fn changes_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) -> Option<AnyElement> {
        let head = self.model.head()?;
        let refused = self.model.turn_undo().review_files();
        let open = self.open_in_change(&head, cx);
        let image = self.model.changes().is_open().then(|| {
            let model = &self.model;
            let at = &head.thread_id;
            pictures(
                "change-pictures",
                model.workspace(),
                model.scope(),
                at,
                window,
                cx,
            )
        });
        let opens_in = OpensIn {
            actions: open.0,
            open: open.1,
            own_app: self.opened.own_app(),
        };
        let now = Timestamp::now();
        changes(&head, &self.model, &refused, now, opens_in, image)
            .map(IntoElement::into_any_element)
    }

    /// Moves the task to a place, or asks first which model its lead takes there where its own isn't offered.
    pub(super) fn move_or_ask(&mut self, place: &str, cx: &mut Context<TaskScreen>) {
        let Some(head) = self.model.head() else {
            return;
        };
        let items = self.model.items();
        let Some(lead) = self.model.choice(&head, &items) else {
            return;
        };
        let (models, workers) = (
            self.model.models(),
            self.model.workers(&head.project.id).list(),
        );
        let workers = workers.as_deref().map_or(&[][..], Vec::as_slice);
        if moving::offered(place, &lead, models.as_deref().map(Vec::as_slice), workers) {
            self.model.move_to(place, None);
            return;
        }
        let name = self
            .spots(&head, &items)
            .and_then(|spots| spots.places.into_iter().find(|spot| spot.value == place))
            .map_or_else(|| place.to_owned(), |spot| spot.label);
        self.moving = Some(moving::Asking {
            place: place.to_owned(),
            name,
            model: self
                .model
                .names()
                .model(Some(&lead.agent_id), lead.model.as_deref(), None)
                .name,
            pick: moving::first_there(place, &lead.agent_id, workers),
        });
        cx.notify();
    }

    /// Asks which model its lead takes where its own isn't offered (`MovePick`).
    pub(super) fn move_dialog(&self, cx: &mut Context<TaskScreen>) -> Option<MoveTaskDialog> {
        let asking = self.moving.as_ref()?;
        let head = self.model.head()?;
        let workers = self.model.workers(&head.project.id).list();
        let worker = workers
            .iter()
            .flat_map(|workers| workers.iter())
            .find(|worker| worker.worker_id == asking.place);
        let agents: Vec<_> = self
            .model
            .agents()
            .unwrap_or_default()
            .into_iter()
            .filter(|agent| agent.id == asking.pick.agent_id)
            .collect();
        let models = self.model.models();
        let me = cx.entity().downgrade();
        let (picks, moves) = (me.clone(), me.clone());
        let on_change: OnChoice = Rc::new(move |choice, _, cx| {
            let _ = picks.update(cx, |this, cx| {
                if let Some(asking) = &mut this.moving {
                    asking.pick = choice;
                }
                cx.notify();
            });
        });
        let known = models.as_deref().map_or(&[][..], Vec::as_slice);
        let picker = worker_choice(
            "move-pick",
            words().app.task.move_pick.owner,
            known,
            &agents,
            worker,
            &asking.pick,
            &self.saved,
            on_change.clone(),
        );
        let (known, agents) = match worker {
            Some(worker) => on_worker(known, &agents, worker),
            None => (known.to_vec(), agents),
        };
        let picker = (self.team_models)
            .offer(picker, &known, &agents, &asking.pick, on_change)
            .in_a_row(None);
        Some(
            MoveTaskDialog::new(
                "move-task",
                asking.name.clone(),
                asking.model.clone(),
                picker,
                move |_, cx| {
                    let _ = me.update(cx, |this, cx| {
                        this.moving = None;
                        cx.notify();
                    });
                },
            )
            .can_move(asking.pick.model.is_some())
            .on_move(move |_, cx| {
                let _ = moves.update(cx, |this, cx| {
                    if let Some(asked) = this.moving.take() {
                        let pick = &asked.pick;
                        let lead = (pick.model.as_deref(), pick.effort.as_deref());
                        this.model.move_to(&asked.place, Some(lead));
                    }
                    cx.notify();
                });
            }),
        )
    }

    /// Abandoning it asks first, saying what happens to its worktree and branch, and offering to close its pull requests.
    pub(super) fn abandon_dialog(
        &self,
        head: &ThreadSnapshot,
        cx: &mut Context<TaskScreen>,
    ) -> Option<AbandonTask> {
        let abandoning = self.abandoning.as_ref()?;
        let task = &head.task;
        let open: Vec<_> = task
            .changes
            .iter()
            .filter(|one| one.state.as_str() == "open")
            .collect();
        let merged = task
            .changes
            .iter()
            .rev()
            .find(|one| one.state.as_str() == "merged")
            .filter(|_| task.actions.contains(&TaskAction::LeaveOut));
        let props = AbandonTaskProps {
            worktree: task.worktree.as_deref().map(|at| short_folder(at).into()),
            branch: task.branch.clone().map(Into::into),
            changes: open
                .iter()
                .map(|one| AbandonChange {
                    id: one.url.clone().into(),
                    name: format!("{} {}{}", one.noun, one.prefix, one.number.get()).into(),
                    host: crate::shared::words::product_name(one.product).into(),
                })
                .collect(),
            abandoned: abandoning.abandoned,
            merged: merged.map(|one| AbandonMerged {
                name: format!("{} {}{}", one.short, one.prefix, one.number.get()).into(),
                commits: task
                    .unshipped
                    .as_ref()
                    .map_or(0, |unshipped| unshipped.commits as u32),
            }),
            busy: self.conversation().busy().contains(presses::ABANDON),
            error: self.model.error().map(Into::into),
            final_: false,
        };
        let named: Vec<(String, String)> = open
            .iter()
            .map(|one| {
                (
                    one.url.clone(),
                    format!("{} {}{}", one.short, one.prefix, one.number.get()),
                )
            })
            .collect();
        let me = cx.entity().downgrade();
        let (closes, model) = (me.clone(), self.model.clone());
        let mut dialog = AbandonTask::new("abandon-task", props)
            .on_abandon(move |choices, _, cx| {
                let close: Vec<ToClose> = named
                    .iter()
                    .filter(|(url, _)| choices.close.iter().any(|one| one.as_ref() == url))
                    .map(|(url, name)| ToClose {
                        url: url.clone(),
                        name: name.clone(),
                        delete_branch: choices.delete_branch.iter().any(|one| one.as_ref() == url),
                    })
                    .collect();
                let going = model.abandon(close);
                let _ = me.update(cx, |_, cx| {
                    cx.spawn(async move |this, cx| {
                        let abandoned = going.await;
                        let _ = this.update(cx, |this, cx| {
                            if !abandoned {
                                return;
                            }
                            // One its host wouldn't close stays offered, with why.
                            this.abandoning =
                                this.model.error().map(|_| Abandoning { abandoned: true });
                            cx.notify();
                        });
                    })
                    .detach();
                });
            })
            .on_close(move |_, cx| {
                let _ = closes.update(cx, |this, cx| {
                    this.abandoning = None;
                    cx.notify();
                });
            });
        // Commits that wait for Ship: settling asks first, Ship them or leave them on the branch.
        if let Some(held) = &task.held {
            let (me, model) = (cx.entity().downgrade(), self.model.clone());
            dialog = dialog.held(held.commits.get() as u32, move |_, cx| {
                model.ship();
                let _ = me.update(cx, |this, cx| {
                    this.abandoning = None;
                    cx.notify();
                });
            });
        }
        Some(dialog)
    }

    pub(super) fn attach_dialog(&self, cx: &mut Context<TaskScreen>) -> Option<AttachPullRequest> {
        let Attaching { value, start } = self.attaching.clone()?;
        let me = cx.entity().downgrade();
        let (closes, model) = (me.clone(), self.model.clone());
        // A dialog of its own at each step, so the second starts with its own focus.
        let (step, back) = (start.is_some(), me.clone());
        Some(
            AttachPullRequest::new(
                if step {
                    "attach-pull-request-start"
                } else {
                    "attach-pull-request"
                },
                AttachPullRequestProps {
                    start,
                    default_value: value.into(),
                    busy: self.conversation().busy().contains(presses::ATTACH),
                    error: self.model.error().map(Into::into),
                },
            )
            .on_attach(move |pull_request, start, _, cx| {
                let going = model.attach(pull_request, start);
                let value = pull_request.to_owned();
                let _ = me.update(cx, |_, cx| {
                    cx.spawn(async move |this, cx| {
                        let Some(done) = going.await else { return };
                        let _ = this.update(cx, |this, cx| {
                            this.attaching =
                                (done.kind == AttachmentKind::Start).then(|| Attaching {
                                    value,
                                    start: Some(StartFrom {
                                        name: done.name.into(),
                                        source: done.source.into(),
                                        own: done.own.get() as u32,
                                    }),
                                });
                            cx.notify();
                        });
                    })
                    .detach();
                });
            })
            .on_back(move |_, cx| {
                let _ = back.update(cx, |this, cx| {
                    this.conversation().dismiss_error();
                    if let Some(attaching) = &mut this.attaching {
                        attaching.start = None;
                    }
                    cx.notify();
                });
            })
            .on_close(move |_, cx| {
                let _ = closes.update(cx, |this, cx| {
                    this.attaching = None;
                    cx.notify();
                });
            }),
        )
    }
}

/// Asks before the thread goes back to before a message, saying why where it couldn't.
pub(super) fn undo_dialog(model: &Rc<TaskModel>, asked: Asked) -> UndoTurnDialog {
    let (undoes, closes) = (model.clone(), model.clone());
    let mut dialog = UndoTurnDialog::new(
        "undo-turn",
        asked.prompt,
        move |_, _| undoes.turn_undo().undo(&undoes.items()),
        move |_, _| closes.turn_undo().close(),
    )
    .busy(asked.busy)
    .return_focus({
        // The message it was asked from is gone by then: what it said is in the composer, which takes the keys.
        let model = model.clone();
        move |_, _| {
            (model.composing().drafts).focus_draft(model.draft(), None);
            None
        }
    });
    if let Some(refused) = asked.refused {
        if !refused.files.is_empty() {
            let reviews = model.clone();
            dialog = dialog.on_review_edits(move |_, _| {
                let first = reviews.turn_undo().review_edits();
                reviews.changes().show(first.as_deref());
            });
        }
        dialog = dialog
            .error(refused.message)
            .error_files(refused.files.into_iter().map(Into::into).collect());
        if let Some(why) = refused.why {
            dialog = dialog.error_kind(match why {
                RefusedFor::Edited => ErrorKind::Edited,
                RefusedFor::Staged => ErrorKind::Staged,
            });
        }
    }
    dialog
}

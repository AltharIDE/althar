//! A project room's own presses (`useProject`, beyond its conversation): starting, holding or placing a plan before it
//! starts on its own, stopping a task from waiting, reopening or discarding one, clearing the thread's view or
//! forgetting the conversation, and running the project. The conversation itself is [`ProjectModel`]'s
//! (`shared::conversation`); each press here is made of its `act` as the conversation's own are, in the order they are
//! made in: the line cleared and the press under way before it returns, what failed said over the composer, and the
//! thread's head read again, under way until it is in.
//!
//! A clear, or a forgotten conversation, takes the conversation from the thread at once, keeping the cards that may
//! still be open, until the thread is read rewritten; one that fails puts it back. A discarded task shows discarded from
//! the press, and as it was again where the workspace refuses it, the line saying why.
//!
//! [`ProjectModel`]: super::model::ProjectModel

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::reads::{Again, keys};
use althar_client::{Failed, Press, Workspace, command_id};
use althar_contract::{Call, CoordinatorSnapshot, Lane, calls};
use althar_store::store::Edit;
use althar_store::wire::ObjectKind;
use futures_lite::future::{BoxedLocal, FutureExt};
use jiff::Timestamp;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::model::{Scope, State};
use crate::shared::cards::run_of;
use crate::shared::conversation::Conversation;

/// What a clear, or a forgotten conversation, keeps: the cards that may still be open, as the runtime's rule for what is
/// carried in has it (`chatView.ts`). Whether each still is, the read after it says; the conversation goes at once.
const MAY_STAY: [&str; 7] = [
    "task",
    "issue_draft",
    "issue_changes",
    "question",
    "task_ask",
    "setting",
    "automation",
];

/// Every press of the room is its conversation's `act`, under way by this key.
const ACT: &str = "act";

/// What a clear takes from the thread, gone from the press until the thread is read rewritten: the view's version as it
/// was pressed on, and what goes, by id.
#[derive(Clone, Debug, Default, PartialEq)]
struct Rewriting {
    version: i64,
    gone: HashSet<String>,
}

/// Where a run is, other than the project's own: a branch or a pull request of a repository, fetched by Althar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunRef {
    pub branch: Option<String>,
    pub pull_request: Option<String>,
    pub repository: Option<String>,
}

impl RunRef {
    /// What a run's card asked for, to run it again there.
    fn asked(at: Option<&run_of::RunRef>) -> RunRef {
        match at {
            Some(run_of::RunRef::Branch(branch)) => RunRef {
                branch: Some(branch.clone()),
                ..RunRef::default()
            },
            Some(run_of::RunRef::PullRequest(which)) => RunRef {
                pull_request: Some(which.clone()),
                ..RunRef::default()
            },
            None => RunRef::default(),
        }
    }
}

struct Inner {
    workspace: Rc<Workspace>,
    project_id: String,
    conversation: Conversation<CoordinatorSnapshot>,
    rewriting: State<Option<Rewriting>>,
}

/// A project room's presses, on its conversation. Clones are the same room.
#[derive(Clone)]
pub struct ProjectRoom(Rc<Inner>);

/// A command's payload, with its command's id made by the window.
fn command<C: Call>(mut payload: Value) -> Result<C::Payload, Failed>
where
    C::Payload: DeserializeOwned,
{
    if let Value::Object(fields) = &mut payload {
        fields.insert("commandId".into(), Value::String(command_id()));
    }
    serde_json::from_value(payload).map_err(|_| Failed::not_sent())
}

/// Now, as JavaScript's `toISOString` says it.
fn now_iso() -> String {
    Timestamp::now()
        .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

impl ProjectRoom {
    /// The room of a project of `workspace`, on its coordinator's `conversation` (a clone of the model's: clones are the
    /// same).
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        conversation: Conversation<CoordinatorSnapshot>,
        scope: &Scope,
    ) -> ProjectRoom {
        ProjectRoom(Rc::new(Inner {
            workspace,
            project_id: project_id.to_owned(),
            conversation,
            rewriting: State::new(None, scope),
        }))
    }

    /// A call of the workspace's, as a press's send.
    fn call<C>(&self, payload: Value) -> BoxedLocal<Result<(), Failed>>
    where
        C: Call + 'static,
        C::Payload: DeserializeOwned,
        C::Success: 'static,
    {
        let calls = self.0.workspace.calls().clone();
        async move {
            let payload = command::<C>(payload)?;
            calls.call::<C>(payload).await.map(|_| ())
        }
        .boxed_local()
    }

    /// Runs a call as one of the conversation's presses: whether it went.
    fn act(
        &self,
        call: impl std::future::Future<Output = Result<(), Failed>> + 'static,
    ) -> BoxedLocal<bool> {
        self.0.conversation.act(ACT, call)
    }

    /// The thread read whole again, as a clear or a forgotten conversation rewrote it.
    fn read_whole(&self) {
        self.0.workspace.reads().invalidate(
            &keys::coordinator(&self.0.project_id).key,
            Again::Shown,
            Lane::Immediate,
        );
    }

    /// The items the thread's view no longer holds, by id, while it is read rewritten. Gone once it is.
    pub fn gone(&self) -> HashSet<String> {
        let version = self.0.conversation.head().map(|head| head.view.version);
        self.0.rewriting.update(|rewriting| {
            if rewriting
                .as_ref()
                .is_some_and(|now| version.is_some_and(|version| version != now.version))
            {
                *rewriting = None;
            }
            rewriting
                .as_ref()
                .map(|now| now.gone.clone())
                .unwrap_or_default()
        })
    }

    /// An action that rewrites the thread: done, the thread is read whole again. One that takes the conversation from
    /// the thread (`clears`) takes it at once, keeping what may still be open, until the thread is read rewritten; one
    /// that fails puts it back.
    fn rewrite<C>(&self, extra: Value, clears: bool) -> BoxedLocal<bool>
    where
        C: Call + 'static,
        C::Payload: DeserializeOwned,
        C::Success: 'static,
    {
        let head = self.0.conversation.head();
        if let (true, Some(head)) = (clears, head.as_ref()) {
            let gone: Vec<String> = head
                .items
                .iter()
                .filter_map(|item| serde_json::to_value(item).ok())
                .filter(|item| {
                    !item
                        .get("kind")
                        .and_then(Value::as_str)
                        .is_some_and(|kind| MAY_STAY.contains(&kind))
                })
                .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect();
            self.0.rewriting.update(|rewriting| {
                let now = rewriting.get_or_insert_with(|| Rewriting {
                    version: head.view.version,
                    gone: HashSet::new(),
                });
                now.gone.extend(gone);
            });
        }
        let (room, thread_id) = (self.clone(), self.0.conversation.thread_id());
        self.0.conversation.act(ACT, async move {
            let Some(thread_id) = thread_id else {
                return Ok(());
            };
            let mut payload = json!({ "threadId": thread_id });
            if let (Value::Object(fields), Value::Object(more)) = (&mut payload, extra) {
                fields.extend(more);
            }
            if let Err(failed) = room.call::<C>(payload).await {
                if clears {
                    room.0.rewriting.set(None);
                }
                return Err(failed);
            }
            room.read_whole();
            Ok(())
        })
    }

    /// Clears the thread's view: it starts here, with what is still open carried in. The coordinator keeps the
    /// conversation.
    pub fn clear_view(&self) -> BoxedLocal<bool> {
        self.rewrite::<calls::ClearView>(json!({}), true)
    }

    /// Reads the conversation before a cleared view in the thread's place, or goes back to now.
    pub fn show_earlier(&self, open: bool) -> BoxedLocal<bool> {
        self.rewrite::<calls::ShowEarlier>(json!({ "open": open }), false)
    }

    /// Takes back a cleared view: the whole thread shows again.
    pub fn undo_clear_view(&self) -> BoxedLocal<bool> {
        self.rewrite::<calls::UndoClearView>(json!({}), false)
    }

    /// Ends the coordinator's session and deletes its conversation. It can't be undone.
    pub fn forget_conversation(&self) -> BoxedLocal<bool> {
        self.rewrite::<calls::ForgetConversation>(json!({}), true)
    }

    /// Starts a plan, where it runs: a worker, any free one (`Some(None)` is the home), or, absent, where it was placed
    /// before. Whether the runtime took it.
    pub fn start_plan(&self, plan_id: &str, worker: Option<Option<&str>>) -> BoxedLocal<bool> {
        let mut payload = json!({ "planId": plan_id });
        if let Some(worker) = worker {
            payload["workerId"] = json!(worker);
        }
        self.act(self.call::<calls::StartPlan>(payload))
    }

    /// Something of the coordinator's thread moves by itself: a turn, a run, or what the person sent on its way.
    pub fn moves(&self) -> bool {
        let conversation = &self.0.conversation;
        conversation.pending()
            || conversation.head().is_some_and(|head| {
                head.session.as_ref().is_some_and(|session| {
                    session.turn_running || session.state.as_str() == "starting"
                }) || head.launches.iter().any(|launch| launch.ended.is_none())
            })
    }

    /// Holds a plan: it starts when the person says.
    pub fn hold_plan(&self, plan_id: &str) -> BoxedLocal<bool> {
        self.act(self.call::<calls::HoldPlan>(json!({ "planId": plan_id })))
    }

    /// Where a planned task runs once it starts (a worker, or none for the home): whether that went through.
    pub fn place_plan(
        &self,
        plan_id: &str,
        worker: Option<&str>,
        chosen_at: Option<f64>,
    ) -> BoxedLocal<bool> {
        let mut payload = json!({ "planId": plan_id, "workerId": worker });
        if let Some(chosen_at) = chosen_at {
            payload["chosenAt"] = json!(chosen_at);
        }
        self.act(self.call::<calls::PlacePlan>(payload))
    }

    /// Stops a task waiting for another (tasks wait for their blockers).
    pub fn stop_waiting(&self, task_id: &str, on: &str) -> BoxedLocal<bool> {
        self.act(self.call::<calls::StopWaiting>(json!({ "taskId": task_id, "on": on })))
    }

    /// Reopens a task, as one a plan waits for that was abandoned.
    pub fn reopen_task(&self, task_id: &str) -> BoxedLocal<bool> {
        self.act(self.call::<calls::ReopenTask>(json!({ "taskId": task_id })))
    }

    /// Discards a task, from its card: the card shows it discarded at once, and as it was again where this fails, the
    /// line saying why. Whether it went.
    pub fn discard_task(&self, task_id: &str) -> BoxedLocal<bool> {
        let id = task_id.to_owned();
        let at = now_iso();
        let edit = Edit::new(ObjectKind::Card, id.clone(), move |card| {
            let card = card?;
            if !card.has_task() {
                return Some(card.clone());
            }
            card.with(|json| {
                json.insert("settled".into(), Value::Bool(true));
                if let Some(Value::Object(task)) = json.get_mut("task") {
                    task.insert("phase".into(), Value::String("settled".into()));
                    task.insert("state".into(), Value::String("abandoned".into()));
                    task.insert("settledAt".into(), Value::String(at.clone()));
                }
            })
            .ok()
            .map(Arc::new)
        });
        let press = Press::<calls::AbandonTask>::new(
            move |command_id| {
                command::<calls::AbandonTask>(json!({ "taskId": id, "commandId": command_id }))
                    .unwrap_or_default()
            },
            |_| vec![edit],
        );
        let sent = self.0.workspace.press(press);
        let conversation = self.0.conversation.clone();
        async move {
            match sent.await {
                Ok(()) => true,
                Err(failed) => {
                    conversation.fail(&failed);
                    false
                }
            }
        }
        .boxed_local()
    }

    fn change_plan_call(
        &self,
        plan_id: &str,
        steps: Value,
        end: Option<Value>,
        works_in: Option<Value>,
        toward: Option<Value>,
    ) -> BoxedLocal<Result<(), Failed>> {
        let mut payload = json!({ "planId": plan_id, "steps": steps });
        for (name, value) in [("end", end), ("worksIn", works_in), ("toward", toward)] {
            if let Some(value) = value {
                payload[name] = value;
            }
        }
        self.call::<calls::ChangePlan>(payload)
    }

    /// Changes a plan's steps, and where it ends, works and goes toward, before it starts.
    pub fn change_plan(
        &self,
        plan_id: &str,
        steps: Value,
        end: Option<Value>,
        works_in: Option<Value>,
        toward: Option<Value>,
    ) -> BoxedLocal<bool> {
        self.act(self.change_plan_call(plan_id, steps, end, works_in, toward))
    }

    /// Picks another preset for a plan before it starts, by name: its parts change to match.
    pub fn apply_preset(&self, plan_id: &str, preset: &str) -> BoxedLocal<bool> {
        self.act(self.call::<calls::ApplyPreset>(json!({ "planId": plan_id, "preset": preset })))
    }

    /// Holds the plan, makes a branch the remote doesn't have from the default branch, then points the plan at it
    /// (ADR-093). Held first, so its countdown can't start it toward the old branch while the host makes the new one; where
    /// the host refuses the branch, it stays held, as it was, saying why.
    pub fn change_plan_to_new_branch(
        &self,
        plan_id: &str,
        steps: Value,
        end: Option<Value>,
        repository_id: &str,
        branch: &str,
    ) -> BoxedLocal<bool> {
        let (room, plan_id, repository_id, branch) = (
            self.clone(),
            plan_id.to_owned(),
            repository_id.to_owned(),
            branch.to_owned(),
        );
        self.act(async move {
            room.call::<calls::HoldPlan>(json!({ "planId": plan_id }))
                .await?;
            let calls = room.0.workspace.calls().clone();
            let payload = command::<calls::CreateBranch>(json!({
                "projectId": room.0.project_id, "repositoryId": repository_id, "branch": branch,
            }))?;
            let made = calls.call::<calls::CreateBranch>(payload).await?;
            room.change_plan_call(&plan_id, steps, end, None, Some(json!(made)))
                .await
        })
    }

    /// Stops a command a task's lead left running, which keeps a place the waiting plans wait for.
    pub fn stop_background(&self, thread_id: &str, id: &str) -> BoxedLocal<bool> {
        self.act(self.call::<calls::StopBackground>(json!({ "threadId": thread_id, "id": id })))
    }

    /// Runs one of the project's runnables with no agent, its default without one: a task's worktree, or with none its
    /// default branch. Its card goes in the coordinator's thread. Whether it went: false where the runtime refused it,
    /// saying why in the line.
    pub fn run_project(
        &self,
        task_id: Option<&str>,
        runnable_id: Option<&str>,
        at: &RunRef,
    ) -> BoxedLocal<bool> {
        self.act(self.call::<calls::RunProject>(self.run_payload(task_id, runnable_id, at)))
    }

    /// Runs what a run's card ran again, where it ran.
    pub fn run_again(&self, ran: &run_of::RanAt) -> BoxedLocal<bool> {
        self.run_project(
            ran.task_id.as_deref(),
            ran.runnable_id.as_deref(),
            &RunRef::asked(ran.at.as_ref()),
        )
    }

    fn run_payload(&self, task_id: Option<&str>, runnable_id: Option<&str>, at: &RunRef) -> Value {
        let mut payload = json!({
            "projectId": self.0.project_id, "taskId": task_id, "threadId": self.0.conversation.thread_id(),
        });
        for (name, value) in [
            ("runnableId", runnable_id),
            ("branch", at.branch.as_deref()),
            ("pullRequest", at.pull_request.as_deref()),
            ("repository", at.repository.as_deref()),
        ] {
            if let Some(value) = value {
                payload[name] = json!(value);
            }
        }
        payload
    }

    /// Runs one on a branch or a pull request, fetched by Althar, in a copy of its own, its card in the coordinator's
    /// thread; what went wrong is returned, for its line to say. The head is read again either way.
    pub fn run_ref(&self, runnable_id: &str, at: &RunRef) -> BoxedLocal<Result<(), Failed>> {
        let call = self.call::<calls::RunProject>(self.run_payload(None, Some(runnable_id), at));
        let conversation = self.0.conversation.clone();
        async move {
            let went = call.await;
            conversation.read_head().await;
            went
        }
        .boxed_local()
    }

    /// Stops a run whose card is in the thread.
    pub fn stop_launch(&self, id: &str) {
        self.0.conversation.stop_launch(id);
    }

    /// Clears a run that ended from the thread.
    pub fn clear_launch(&self, id: &str) {
        self.0.conversation.clear_launch(id);
    }
}

//! What a task made, as its Outputs face reads it (the renderer's `features/task/Outputs.tsx`, `outputs/mergeWait.ts` and
//! the outputs' part of `useTask.ts`): its pull requests and its branch, what each waits on, and the presses that take
//! them on: accepting in turn, merging and pushing here, Ship's route, and Merge when checks pass.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

use althar_client::reads::keys;
use althar_client::{Failed, Workspace, refusal_of};
use althar_contract::{
    ChangeSummary, ChangeSummaryState, ChangedFile, ChecksSummaryListItemState,
    ChecksSummaryOutcome, GetThreadPayload, HomeEventStepResultVerdict, MergeNeedKind,
    MergeNeedState, MergeNotePayload, PlanStepKey, ShipFar, ShipRoute, ShipRouteOf, ShipStop,
    ShipUnderWay, TaskEnd, TaskRepositoryHere, ThreadItem, ThreadSnapshot, ThreadSnapshotTask,
    calls,
};
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::{Value, json};

use super::model::{doing, presses};
use crate::data::merges::{
    Merge, MergeStanding, Merges, Pressing, ShownTask, merge_standing_of, shown_change_of,
};
use crate::data::when_green::WhenGreen;
use crate::features::settings::choices::Choices;
use crate::model::{Scope, State};
use crate::shared::conversation::Conversation;
use crate::shared::merges::merge_here::heads_of;
use crate::shared::tasks::{Shipping, commits_to_ship};

/// The commits a task's branch has that its pull request, or none yet, hasn't.
pub fn to_ship(task: &ThreadSnapshotTask) -> f64 {
    commits_to_ship(Shipping {
        end: task.end.as_ref().map(|end| end.as_str()),
        has_changes: !task.changes.is_empty(),
        commits: task.commits.get(),
        unshipped_commits: task.unshipped.as_ref().map(|one| one.commits as f64),
    })
}

/// Whether a task has outputs to show: a pull request, or anything changed or committed on its branch.
pub fn has_outputs(task: &ThreadSnapshotTask) -> bool {
    !task.changes.is_empty()
        || !task.files.is_empty()
        || task.commits.get() > 0.
        || !task.here.is_empty()
        || !task.merged.is_empty()
}

/// A task's pull requests as its outputs show them: in each of its repositories the latest, the open one else the newest,
/// and the earlier ones of its rounds of work before it, newest first. By the change each belongs to, where the task has
/// several in a repository.
pub fn latest_of(changes: &[ChangeSummary]) -> (Vec<&ChangeSummary>, Vec<&ChangeSummary>) {
    let key = |one: &ChangeSummary| {
        one.change
            .as_ref()
            .map(|change| change.id.clone())
            .or_else(|| one.slug.clone())
            .unwrap_or_else(|| one.repository.clone())
    };
    let mut groups: Vec<(String, Vec<&ChangeSummary>)> = Vec::new();
    for one in changes {
        let of = key(one);
        match groups.iter_mut().find(|(was, _)| *was == of) {
            Some((_, group)) => group.push(one),
            None => groups.push((of, vec![one])),
        }
    }
    let latest: Vec<&ChangeSummary> = groups
        .iter()
        .filter_map(|(_, all)| {
            all.iter()
                .find(|one| one.state == ChangeSummaryState::Open)
                .or(all.last())
                .copied()
        })
        .collect();
    let earlier = changes
        .iter()
        .rev()
        .filter(|one| !latest.iter().any(|kept| std::ptr::eq(*kept, *one)))
        .collect();
    (latest, earlier)
}

/// A repository by its name alone: `web` for `kestrel/web`.
pub fn name_of(repository: &str) -> &str {
    repository.rsplit('/').next().unwrap_or(repository)
}

/// A pull request as its change's line names it: the change's name, where the task has several, else its repository.
pub fn label_of(change: &ChangeSummary) -> &str {
    change
        .change
        .as_ref()
        .and_then(|change| change.name.as_deref())
        .unwrap_or_else(|| name_of(&change.repository))
}

/// The files under a repository's folder, in a task of several, where each path starts with its name; all of them in a
/// task of one.
pub fn files_in<'a>(files: &'a [ChangedFile], name: &str, several: bool) -> Vec<&'a ChangedFile> {
    files
        .iter()
        .filter(|file| {
            !several
                || file
                    .path
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .collect()
}

/// Where merging here conflicts, as Althar says it: in a task of several, each repository's part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub name: Option<String>,
    pub branch: String,
    pub files: String,
}

/// Where merging here conflicts ("web: README.md; api: a.ts" in a task of several, the files alone in one), with the
/// branch each merges into.
pub fn conflicts_of(conflict: &str, here: &[TaskRepositoryHere]) -> Vec<Conflict> {
    conflict
        .split("; ")
        .map(|part| {
            let named = part
                .split_once(": ")
                .filter(|(name, _)| !name.is_empty())
                .and_then(|(name, files)| {
                    here.iter()
                        .find(|one| one.name == name)
                        .map(|one| (one, files))
                });
            match named {
                Some((repository, files)) => Conflict {
                    name: Some(repository.name.clone()),
                    branch: repository.branch.clone(),
                    files: files.to_owned(),
                },
                None => Conflict {
                    name: None,
                    branch: here
                        .first()
                        .map_or_else(|| "main".to_owned(), |one| one.branch.clone()),
                    files: part.to_owned(),
                },
            }
        })
        .collect()
}

/// A branch its pull request won't take a plain push of.
#[derive(Clone, Copy, Debug)]
pub struct Parted<'a> {
    pub change: &'a ChangeSummary,
}

/// Its pull requests parted from their branches, as Althar counts it or as a push just found (`refused`).
pub fn parted_of<'a>(open: &[&'a ChangeSummary], refused: Option<&str>) -> Vec<Parted<'a>> {
    open.iter()
        .filter(|one| one.state == ChangeSummaryState::Open && one.local_head.is_some())
        .filter(|one| one.diverged.is_some() || refused == Some(one.url.as_str()))
        .map(|change| Parted { change })
        .collect()
}

/// What Merge when checks pass waits on, counted as the host's checks requirement counts it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaitedChecks {
    /// Each check's name, and where it stands: passed, failed, running or queued.
    pub checks: Vec<(String, &'static str)>,
    pub have: Option<f64>,
    pub need: Option<f64>,
    pub passed: bool,
}

/// What Merge when checks pass waits on: where the host names the required checks, even none, a tick for each name, done
/// once every run of it is; where it doesn't name them, a tick for each run. Nothing counted where it doesn't say.
pub fn waited_checks_of(change: &ChangeSummary) -> WaitedChecks {
    use ChecksSummaryListItemState as Run;
    let passed = change
        .checks
        .as_ref()
        .is_some_and(|checks| checks.outcome == ChecksSummaryOutcome::Passed);
    let need = change
        .needs
        .iter()
        .flatten()
        .find(|need| need.kind == MergeNeedKind::Checks)
        .filter(|need| need.state != MergeNeedState::Unknown);
    let Some((need, count)) = need.and_then(|need| Some((need, need.need.as_ref()?.get()))) else {
        return WaitedChecks {
            passed,
            ..WaitedChecks::default()
        };
    };
    let runs: Vec<(&str, Run)> = change
        .checks
        .iter()
        .flat_map(|checks| checks.list.iter())
        .map(|run| (run.name.as_str(), run.state))
        .collect();
    // Failed if one did, to come while one runs or none has started, else done.
    let tick = |states: Vec<Run>| {
        if states
            .iter()
            .any(|run| matches!(run, Run::Failed | Run::Cancelled))
        {
            "failed"
        } else if states.is_empty() {
            "queued"
        } else if states
            .iter()
            .any(|run| matches!(run, Run::Queued | Run::Running))
        {
            "running"
        } else {
            "passed"
        }
    };
    let checks = match &need.required {
        None => runs
            .iter()
            .map(|(name, state)| ((*name).to_owned(), tick(vec![*state])))
            .collect(),
        Some(required) => required
            .iter()
            .map(|name| {
                let of = runs
                    .iter()
                    .filter(|(run, _)| run == name)
                    .map(|(_, state)| *state)
                    .collect();
                (name.clone(), tick(of))
            })
            .collect(),
    };
    WaitedChecks {
        checks,
        have: Some(need.have.as_ref().map_or(0., |have| have.get())),
        need: Some(count),
        passed,
    }
}

/// What its last review said, and the agents that reviewed it, over all its rounds, each with the model its plan named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reviewed {
    pub failed: bool,
    pub by: Vec<(String, Option<String>)>,
}

pub fn review_of(head: &ThreadSnapshot, items: &[ThreadItem]) -> Option<Reviewed> {
    let reviews: Vec<_> = items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::StepResultItem(item) if item.content.step.as_str() == "review" => {
                Some(&item.content)
            }
            _ => None,
        })
        .collect();
    let last = reviews.last()?;
    let mut by: Vec<(String, Option<String>)> = Vec::new();
    for agent in reviews.iter().filter_map(|review| review.agent_id.as_ref()) {
        if by.iter().any(|(was, _)| was == agent) {
            continue;
        }
        let model = head
            .task
            .steps
            .iter()
            .find(|step| step.key == PlanStepKey::Review && step.agent_id == *agent)
            .and_then(|step| step.model.clone());
        by.push((agent.clone(), model));
    }
    // A review after a merge whose findings the project's rule keeps in the thread asked for nothing.
    let kept = last
        .after_merge
        .as_ref()
        .is_some_and(|after| after.kept == Some(true));
    Some(Reviewed {
        failed: last.verdict == Some(HomeEventStepResultVerdict::ChangesRequested) && !kept,
        by,
    })
}

/// The hosts a new pull request's page is known by.
const PAGE_HOSTS: [(&str, &str); 6] = [
    ("github.com", "GitHub"),
    ("bitbucket.org", "Bitbucket"),
    ("codeberg.org", "Codeberg"),
    ("gitlab.", "GitLab"),
    ("gitea.", "Gitea"),
    ("forgejo.", "Forgejo"),
];

/// The host a new pull request's page is on, by its name: the project's own host where it is that one (`host`: its page and
/// its name), else as its address says.
pub fn host_of_page(url: &str, host: Option<(&str, &str)>) -> Option<String> {
    let name = url
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', ':', '?']).next().unwrap_or(rest))
        .filter(|name| !name.is_empty())?;
    if let Some((_, known)) = host.filter(|(web, _)| web.contains(name)) {
        return Some(known.to_owned());
    }
    PAGE_HOSTS
        .iter()
        .find(|(of, _)| match of.strip_suffix('.') {
            // A host its owner runs: the product's name is one of its own.
            Some(product) => name.split('.').rev().skip(1).any(|label| label == product),
            None => name == *of,
        })
        .map(|(_, known)| (*known).to_owned())
}

/// Its Ship waits at its merge stop to merge each pull request it sent to, its route still going that far.
fn waits_to_merge(ship: Option<&ShipUnderWay>) -> bool {
    ship.is_some_and(|ship| ship.at == ShipStop::Merge && ship.route.far == ShipFar::Merge)
}

/// Its Ship at its merge stop no longer goes as far as merged: called off, nothing more of it to show but its end.
pub fn called_off(ship: Option<&ShipUnderWay>) -> bool {
    ship.is_some_and(|ship| ship.at == ShipStop::Merge && ship.route.far != ShipFar::Merge)
}

fn unqueued(changes: &[ChangeSummary]) -> Vec<&ChangeSummary> {
    changes
        .iter()
        .filter(|one| one.state == ChangeSummaryState::Open && one.queued != Some(true))
        .collect()
}

/// Whether its Ship's merge stop waits on this pull request's checks: those it names, or, from an older workspace, the one
/// it can be; of several, none is guessed at.
fn ship_waits_on(
    ship: Option<&ShipUnderWay>,
    change: &ChangeSummary,
    changes: &[ChangeSummary],
) -> bool {
    if !waits_to_merge(ship) {
        return false;
    }
    match ship.and_then(|ship| ship.waiting.as_ref()) {
        Some(waiting) => waiting.contains(&change.url),
        None => {
            let candidates = unqueued(changes);
            candidates.len() == 1 && candidates[0].url == change.url
        }
    }
}

/// Its own route, where the runtime doesn't say it: its plan's review, if it has one, and as far as its ending goes.
pub fn route_of(task: &ThreadSnapshotTask) -> ShipRouteOf {
    task.ship_route.clone().unwrap_or_else(|| {
        let reviewable = task
            .steps
            .iter()
            .any(|step| step.key == PlanStepKey::Review && !step.skipped);
        ShipRouteOf {
            bent: None,
            reviewable,
            route: ShipRoute {
                far: if task.end == Some(TaskEnd::Ready) {
                    ShipFar::Ready
                } else {
                    ShipFar::Push
                },
                review: reviewable,
                extra: Default::default(),
            },
            extra: Default::default(),
        }
    })
}

/// One pull request to accept, at the head shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accept {
    pub head: String,
    pub url: String,
    pub bypass_queue: bool,
}

#[derive(Clone, Debug, Default)]
struct Pressed {
    /// The pull requests pressed here, Merging at once, until the window's own record of the press takes over.
    merges: Vec<(String, Pressing)>,
    /// Those a press here merges after the one before has landed.
    awaiting: HashSet<String>,
    /// Of those being accepted in turn, the one merging now.
    merging: Option<String>,
    /// The one whose merge was refused.
    refused_merge: Option<String>,
    /// The files merging it here conflicts in.
    conflict: Option<String>,
    /// The pull request a push was refused by for commits on it that aren't here.
    refused: Option<String>,
    choice: Option<ShipRoute>,
    rerouted: Option<ShipRoute>,
}

struct Inner {
    workspace: Rc<Workspace>,
    conversation: Conversation<ThreadSnapshot>,
    thread_id: String,
    merges: Merges,
    green: WhenGreen,
    pressed: State<Pressed>,
    choices: Choices,
    scope: Scope,
}

/// The presses on a task's outputs, and where each stands. Clones are the same.
#[derive(Clone)]
pub struct Outputs(Rc<Inner>);

fn refused_as(failed: &Failed, name: &str, why: &str) -> bool {
    refusal_of(failed.error())
        .is_some_and(|refusal| refusal.name == name && refusal.why.as_deref() == Some(why))
}

impl Outputs {
    pub fn new(
        workspace: Rc<Workspace>,
        thread_id: &str,
        conversation: Conversation<ThreadSnapshot>,
        scope: &Scope,
    ) -> Outputs {
        let green = {
            let changed = scope.clone();
            WhenGreen::new(
                workspace.calls().clone(),
                scope.runtime().clone(),
                move || changed.changed(),
            )
        };
        Outputs(Rc::new(Inner {
            merges: Merges::of(&workspace, scope),
            green,
            pressed: State::new(Pressed::default(), scope),
            thread_id: thread_id.to_owned(),
            choices: Choices::new(workspace.clone(), scope),
            workspace,
            conversation,
            scope: scope.clone(),
        }))
    }

    fn head(&self) -> Option<Rc<ThreadSnapshot>> {
        self.0.conversation.head()
    }

    fn go(&self, press: BoxedLocal<bool>) {
        self.0.scope.detach(async move {
            press.await;
        });
    }

    pub fn conflict(&self) -> Option<String> {
        self.0.pressed.read(|pressed| pressed.conflict.clone())
    }

    pub fn dismiss_conflict(&self) {
        self.0.pressed.update(|pressed| pressed.conflict = None);
    }

    pub fn refused(&self) -> Option<String> {
        self.0.pressed.read(|pressed| pressed.refused.clone())
    }

    /// The pull request whose merge was refused, while the line says why.
    pub fn merge_refused(&self) -> Option<String> {
        self.0
            .conversation
            .error()
            .and_then(|_| self.0.pressed.read(|pressed| pressed.refused_merge.clone()))
    }

    /// The presses under way on them, as they stand: a merge its queue took out again is the person's, no longer busy,
    /// though its press hasn't answered.
    pub fn busy(&self, changes: &[ChangeSummary]) -> BTreeSet<Cow<'static, str>> {
        let mut busy = self.0.conversation.busy();
        let merges = self.0.pressed.read(|pressed| pressed.merging.is_some());
        if merges && self.merging(changes).is_none() {
            busy.remove(doing::ACCEPT);
        }
        busy
    }

    /// Of its pull requests accepted in turn, the one merging now: none where its queue took it out again.
    pub fn merging(&self, changes: &[ChangeSummary]) -> Option<String> {
        self.0
            .pressed
            .read(|pressed| pressed.merging.clone())
            .filter(|url| !self.0.merges.taken_out(changes).contains(url))
    }

    /// Where a pull request's merge stands: merging from the press, in the queue or merged as the runtime reads it; none
    /// where it is the person's to merge.
    pub fn standing(&self, task: &ThreadSnapshotTask, url: &str) -> Option<MergeStanding> {
        let taken_out = self.0.merges.taken_out(&task.changes).contains(url);
        // The window's record first, once it has the press: it says when the press is answered and it goes into its queue.
        let pressing = (!taken_out)
            .then(|| {
                self.0
                    .merges
                    .pressed_merges(&task.changes)
                    .remove(url)
                    .or_else(|| {
                        self.0.pressed.read(|pressed| {
                            pressed
                                .merges
                                .iter()
                                .find(|(of, _)| of == url)
                                .map(|(_, pressing)| *pressing)
                        })
                    })
            })
            .flatten();
        // A merge pressed without its address, on a screen that knew only the task: its shown pull request's.
        let shown = shown_change_of(&task.changes);
        let window = self.0.merges.merging(&[ShownTask {
            task_id: task.id.clone(),
            change: shown.cloned(),
        }]);
        let unaddressed =
            shown.is_some_and(|shown| shown.url == url) && window.unaddressed.contains(&task.id);
        let merging = self
            .0
            .pressed
            .read(|pressed| pressed.merging.as_deref() == Some(url));
        merge_standing_of(
            task.changes.iter().find(|change| change.url == url),
            pressing.is_some() || (!taken_out && (merging || unaddressed)),
            matches!(pressing, Some(Pressing::Bypass)),
            matches!(pressing, Some(Pressing::Queue))
                || (unaddressed && window.queuing.contains(&task.id)),
        )
    }

    /// Whether a pull request merges later in a press under way, after one before it lands: no Merge of its own meanwhile.
    pub fn awaits(&self, task: &ThreadSnapshotTask, url: &str) -> bool {
        let here = self.0.pressed.read(|pressed| {
            (
                pressed.awaiting.contains(url),
                pressed.merging.as_deref() == Some(url)
                    || pressed.merges.iter().any(|(of, _)| of == url),
            )
        });
        (here.0 || self.0.merges.held_merges().contains(url))
            && !here.1
            && !self
                .0
                .merges
                .pressed_merges(&task.changes)
                .contains_key(url)
    }

    /// Merges pull requests in order, each at the head shown, the next once the one before has landed; a refusal leaves the
    /// rest waiting. One already under way, wherever it was pressed, isn't merged again.
    pub fn accept(&self, pressed: Vec<Accept>) {
        let Some(head) = self.head() else {
            return;
        };
        let under = self.0.merges.pressed_merges(&head.task.changes);
        let held = self.0.merges.held_merges();
        let changes: Vec<Accept> = pressed
            .into_iter()
            .filter(|change| !under.contains_key(&change.url) && !held.contains(&change.url))
            .collect();
        let Some((first, later)) = changes.split_first() else {
            return;
        };
        let pressing = if first.bypass_queue {
            Pressing::Bypass
        } else {
            Pressing::Merge
        };
        let urls: Vec<String> = later.iter().map(|change| change.url.clone()).collect();
        self.0.pressed.update(|pressed| {
            pressed.refused_merge = None;
            pressed.merges.push((first.url.clone(), pressing));
            pressed.awaiting.extend(urls.iter().cloned());
        });
        let hold = self.0.merges.hold_merges(&head.task.id, &urls);
        let (outputs, all) = (self.clone(), changes.clone());
        let task_id = head.task.id.clone();
        let running = {
            let outputs = self.clone();
            async move { outputs.accept_in_turn(&task_id, &changes).await }
        };
        let sent = self.0.conversation.act(doing::ACCEPT, running);
        self.0.scope.detach(async move {
            sent.await;
            drop(hold);
            outputs.forget(&all.iter().map(|one| one.url.as_str()).collect::<Vec<_>>());
        });
    }

    async fn accept_in_turn(&self, task_id: &str, changes: &[Accept]) -> Result<(), Failed> {
        let mut went = Ok(());
        for (at, change) in changes.iter().enumerate() {
            // Pressed on its own meanwhile, wherever: not merged twice.
            let already = at > 0
                && self.head().is_some_and(|head| {
                    self.0
                        .merges
                        .pressed_merges(&head.task.changes)
                        .contains_key(&change.url)
                });
            self.0.pressed.update(|pressed| {
                pressed.awaiting.remove(&change.url);
                if !already {
                    pressed.merging = Some(change.url.clone());
                }
            });
            if already {
                continue;
            }
            let sent = self.0.merges.sending(
                self.0.workspace.calls(),
                Merge {
                    task_id: task_id.to_owned(),
                    head: change.head.clone(),
                    url: Some(change.url.clone()),
                    bypass_queue: change.bypass_queue,
                    how: None,
                },
            );
            if let Err(failed) = sent.await {
                self.0
                    .pressed
                    .update(|pressed| pressed.refused_merge = Some(change.url.clone()));
                went = Err(failed);
                break;
            }
            // The next builds on this one, so it merges only once this one has landed. Pressed again, what is left merges
            // from there.
            if at + 1 < changes.len() {
                match self.landed(&change.url).await {
                    Ok(true) => {}
                    Ok(false) => break,
                    // Not known to have landed: the rest wait, and nothing is under way.
                    Err(failed) => {
                        went = Err(failed);
                        break;
                    }
                }
            }
            self.forget(&[change.url.as_str()]);
        }
        self.0.pressed.update(|pressed| pressed.merging = None);
        went
    }

    fn forget(&self, urls: &[&str]) {
        self.0.pressed.update(|pressed| {
            pressed
                .merges
                .retain(|(url, _)| !urls.contains(&url.as_str()));
            pressed.awaiting.retain(|url| !urls.contains(&url.as_str()));
        });
    }

    /// Whether a pull request has merged, as its host reads it now; merged, the head shown says so at once.
    async fn landed(&self, url: &str) -> Result<bool, Failed> {
        let head = self
            .0
            .workspace
            .calls()
            .call::<calls::GetThread>(GetThreadPayload {
                thread_id: self.0.thread_id.clone(),
                limit: Some(0),
                ..GetThreadPayload::default()
            })
            .await?;
        let merged = head
            .task
            .changes
            .iter()
            .any(|change| change.url == url && change.state == ChangeSummaryState::Merged);
        if merged {
            self.0
                .workspace
                .reads()
                .set::<ThreadSnapshot>(&keys::thread(&self.0.thread_id).key, move |_| Some(head));
        }
        Ok(merged)
    }

    /// Runs a call about the task, as a press; `failed` hears a refusal before the line says it.
    fn on_task<C>(
        &self,
        which: &'static str,
        more: Value,
        failed: impl FnOnce(&Outputs, &Failed) + 'static,
    ) where
        C: althar_contract::Call + 'static,
        C::Payload: serde::de::DeserializeOwned,
        C::Success: 'static,
    {
        let Some(head) = self.head() else { return };
        let mut payload = json!({ "taskId": head.task.id });
        if let (Some(fields), Value::Object(more)) = (payload.as_object_mut(), more) {
            fields.extend(more);
        }
        let call = self.0.conversation.call::<C>(payload);
        let outputs = self.clone();
        self.go(self.0.conversation.act(which, async move {
            let sent = call.await;
            if let Err(why) = &sent {
                failed(&outputs, why);
            }
            sent
        }));
    }

    /// Merges the task into its repositories' default branches here, up to the heads it showed. Conflicting is the lead's
    /// to settle: the card offers to ask it.
    pub fn merge_here(&self) {
        let Some(head) = self.head() else { return };
        self.dismiss_conflict();
        let heads: Vec<Value> = heads_of(&head.task.here)
            .into_iter()
            .map(|one| json!({ "repository": one.repository, "head": one.head }))
            .collect();
        self.on_task::<calls::MergeHere>(
            doing::MERGE_HERE,
            json!({ "heads": heads }),
            |outputs, failed| {
                if refused_as(failed, "CantMerge", "conflicts") {
                    let files = failed.error().detail.clone().unwrap_or_default();
                    outputs
                        .0
                        .pressed
                        .update(|pressed| pressed.conflict = Some(files));
                }
            },
        );
    }

    /// Pushes what it merged here to the remotes its default branches follow.
    pub fn push_here(&self) {
        let Some(head) = self.head() else { return };
        // Where the person sees each, so only that is sent: a workspace of the release before doesn't say.
        let heads = head.task.merged.iter().filter_map(|one| {
            Some(json!({ "repository": one.repository, "head": one.tip.as_ref()? }))
        });
        let heads: Vec<Value> = heads.collect();
        let given = match heads.is_empty() {
            true => json!({}),
            false => json!({ "heads": heads }),
        };
        self.on_task::<calls::PushHere>(doing::PUSH_HERE, given, |_, _| {});
    }

    /// Pushes its branch, with the person's own git: each repository with a remote, at the head the person saw.
    pub fn push_branch(&self) {
        let Some(head) = self.head() else { return };
        let heads: Vec<Value> = head
            .task
            .here
            .iter()
            .filter(|one| one.remote.is_some())
            .filter_map(|one| {
                Some(json!({ "repository": one.repository, "head": one.head.as_ref()? }))
            })
            .collect();
        self.on_task::<calls::PushBranch>(doing::PUSH_BRANCH, json!({ "heads": heads }), |_, _| {});
    }

    /// Pushes a pull request's commits. Commits on it the branch doesn't have are the lead's to bring in: the card says so,
    /// and offers to ask it, in place of an error.
    pub fn push(&self, head: &str, url: &str) {
        self.0.pressed.update(|pressed| pressed.refused = None);
        let Some(snapshot) = self.head() else { return };
        let call = self
            .0
            .conversation
            .call::<calls::Push>(json!({ "taskId": snapshot.task.id, "head": head, "url": url }));
        let (outputs, which) = (self.clone(), doing::push(url));
        let url = url.to_owned();
        self.go(self.0.conversation.act(which, async move {
            match call.await {
                Err(failed) if refused_as(&failed, "PushRefused", "behind") => {
                    outputs
                        .0
                        .pressed
                        .update(|pressed| pressed.refused = Some(url));
                    Ok(())
                }
                sent => sent,
            }
        }));
    }

    /// What to tell the lead so its branch takes the pull request's commits in by merging, fetched to it first: none where
    /// that failed, having said why.
    pub fn bring_in(&self, url: &str) -> BoxedLocal<Option<String>> {
        let Some(head) = self.head() else {
            return async { None }.boxed_local();
        };
        let note: Rc<std::cell::RefCell<Option<String>>> = Rc::default();
        let call = self
            .0
            .workspace
            .calls()
            .call::<calls::MergeNote>(MergeNotePayload {
                command_id: althar_client::command_id(),
                task_id: head.task.id.clone(),
                url: Some(url.to_owned()),
                ..MergeNotePayload::default()
            });
        let (outputs, said) = (self.clone(), note.clone());
        let press = self.0.conversation.act(doing::bring_in(url), async move {
            *said.borrow_mut() = Some(call.await?.note);
            outputs.0.pressed.update(|pressed| pressed.refused = None);
            Ok(())
        });
        async move {
            press.await;
            note.borrow_mut().take()
        }
        .boxed_local()
    }

    /// The route the person chose for its next Ship, where they changed it from its own.
    pub fn ship_choice(&self) -> Option<ShipRoute> {
        self.0.pressed.read(|pressed| pressed.choice.clone())
    }

    /// The route the person's Ships go unless they choose another, as their settings keep it: none within where they have
    /// none of their own, and none at all until the settings are read.
    pub fn default_route(&self) -> Option<Option<ShipRoute>> {
        Some(self.0.choices.settings()?.ship_route.clone())
    }

    /// Makes a route the one the person's Ships go.
    pub fn make_default_route(&self, route: ShipRoute) {
        self.0.choices.set_ship_route(Some(route));
    }

    pub fn choose_route(&self, route: Option<ShipRoute>) {
        self.0.pressed.update(|pressed| pressed.choice = route);
    }

    /// Changes the route of its Ship under way, shown at once until a read has it.
    pub fn route_ship(&self, route: &ShipRoute) {
        let Some(head) = self.head() else { return };
        self.0
            .pressed
            .update(|pressed| pressed.rerouted = Some(route.clone()));
        let call = self
            .0
            .conversation
            .call::<calls::RouteShip>(json!({ "taskId": head.task.id, "route": route }));
        let press = self.0.conversation.act(presses::ACT, call);
        let pressed = self.0.pressed.clone();
        self.0.scope.detach(async move {
            press.await;
            pressed.update(|pressed| pressed.rerouted = None);
        });
    }

    /// A task's Ship as it stands here: under way as the runtime says it, else as `pressed`, on its route as just changed.
    pub fn ship(
        &self,
        task: &ThreadSnapshotTask,
        pressed: Option<ShipUnderWay>,
    ) -> Option<ShipUnderWay> {
        let mut under = task.shipping.clone().or(pressed)?;
        if let Some(route) = self.0.pressed.read(|pressed| pressed.rerouted.clone()) {
            under.route = route;
        }
        Some(under)
    }

    /// Whether a pull request waits to merge: the merge line has it, or its Ship waits to merge it.
    pub fn waits_green(
        &self,
        task: &ThreadSnapshotTask,
        ship: Option<&ShipUnderWay>,
        change: &ChangeSummary,
    ) -> bool {
        change.state == ChangeSummaryState::Open
            && (self.0.green.waiting(Some(change)) || ship_waits_on(ship, change, &task.changes))
    }

    /// Why Merge when checks pass came back without merging, or why its press was refused.
    pub fn sent_back(
        &self,
        task: &ThreadSnapshotTask,
        ship: Option<&ShipUnderWay>,
        change: &ChangeSummary,
    ) -> Option<String> {
        (!ship_waits_on(ship, change, &task.changes))
            .then(|| self.0.green.back(Some(change)))
            .flatten()
    }

    /// Its Ship waits to merge, from a workspace that doesn't say on which of several.
    pub fn ship_waits_unnamed(task: &ThreadSnapshotTask, ship: Option<&ShipUnderWay>) -> bool {
        waits_to_merge(ship)
            && ship.is_some_and(|ship| ship.waiting.is_none())
            && unqueued(&task.changes).len() > 1
    }

    pub fn merge_when_green(&self, task_id: &str, change: &ChangeSummary) {
        self.0.green.press(
            task_id,
            &change.url,
            change.head.as_deref().unwrap_or_default(),
        );
    }

    /// Don't merge: lets go of whichever waits, the merge line's or its Ship's, which then stops at ready for each.
    pub fn leave_green(
        &self,
        task: &ThreadSnapshotTask,
        ship: Option<&ShipUnderWay>,
        url: Option<&str>,
    ) {
        let change = url.and_then(|url| task.changes.iter().find(|one| one.url == url));
        if let Some(change) = change
            && self.0.green.waiting(Some(change))
        {
            self.0.green.leave(&task.id, &change.url, &task.changes);
        }
        let ships = change.is_none_or(|change| ship_waits_on(ship, change, &task.changes));
        if let Some(ship) = ship.filter(|ship| ships && waits_to_merge(Some(ship))) {
            self.route_ship(&ShipRoute {
                far: ShipFar::Ready,
                ..ship.route.clone()
            });
        }
    }
}

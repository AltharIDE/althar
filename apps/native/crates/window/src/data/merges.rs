//! Merging a task's pull request, kept by the window rather than by the screen it was pressed on (the renderer's
//! `data/merges.ts`): the board, the home and the task show the task as merging while its host merges it, and why it
//! didn't after, wherever it was pressed. Merged in its task and Back pressed meanwhile, its card on the board says
//! Merging, out of Needs you, and is settled once the runtime says so. Merged, it stays merging until the board reads
//! it so: its host can take a merge and land it a moment later, and the runtime asks again meanwhile, for a minute
//! ([`LANDS_WITHIN`]). Put in its branch's merge queue instead, it is in the merge queue for as long as the runtime
//! reads it so: its host merges it once the queue's checks pass, or the queue takes it out and it is the person's
//! again.
//!
//! The renderer kept each press as a mutation of its query client, read by every screen; here they are [`Merges`], one
//! for the window, which its screens share, with the time read from the scope's clock.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use althar_client::{Calls, Failed, Workspace, command_id};
use althar_contract::{
    BoardTask, ChangeSummary, ChangeSummaryState, MergeNeedKind, MergePayload, MergePayloadHow,
    TaskPhase, calls,
};

use futures_lite::future::{BoxedLocal, FutureExt};

use crate::model::Scope;
use crate::shared::tasks::waiting::Placed;

/// How long a merge that went through shows as merging while its pull request still reads open: the runtime asks its
/// host for that long.
pub const LANDS_WITHIN: u64 = 60_000;

/// How long Merge answers its press on its own before a merge bound for its branch's queue shows in it: its check drawn
/// in, it goes up into the queue. The press plays through at once, as the UI is instant: not when the host has
/// answered, nor when the window next reads the pull request. Refused, it is the person's again, saying why.
pub const QUEUES_AFTER: u64 = 600;

/// The step a task being merged shows it is on, as a step after its plan's.
pub const MERGING_STEP: &str = "merging";

/// The step a task shows while its pull requests wait in their merge queues.
pub const MERGE_QUEUE_STEP: &str = "merge_queue";

/// Where a pull request's merge stands, as every Merge button shows it in its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeStanding {
    Merging,
    Queued,
    Merged,
}

/// Whether every pull request of these still open is in its merge queue: its host merges them, and none is the person's
/// meanwhile (the contract's `inMergeQueue`).
pub fn in_merge_queue(changes: &[&ChangeSummary]) -> bool {
    let open: Vec<_> = changes
        .iter()
        .filter(|change| change.state == ChangeSummaryState::Open)
        .collect();
    !open.is_empty() && open.iter().all(|change| change.queued == Some(true))
}

/// The pull request a task's card shows, out of all of them: the first still open, else the latest (the contract's
/// `shownChangeOf`).
pub fn shown_change_of(changes: &[ChangeSummary]) -> Option<&ChangeSummary> {
    changes
        .iter()
        .find(|change| change.state == ChangeSummaryState::Open)
        .or(changes.last())
}

/// Whether the pull request a task's card shows, out of all of them, is in its merge queue (the contract's
/// `shownQueued`).
pub fn shown_queued(changes: &[ChangeSummary]) -> bool {
    shown_change_of(changes).is_some_and(|shown| in_merge_queue(&[shown]))
}

/// Whether a ready task is in its merge queue: the pull request its card shows is queued, and another of its, in
/// another repository, waits for that one to land. Its host is at work on it, not the person, until it lands or the
/// queue takes it out (the contract's `queuedToMerge`).
pub fn queued_to_merge(task: &BoardTask) -> bool {
    task.phase == TaskPhase::Ready && task.change.as_ref().is_some_and(|c| in_merge_queue(&[c]))
}

/// Whether merging a pull request puts it in its branch's merge queue, as its host last said: there, the queue is how
/// it merges.
pub fn merges_through_queue(change: Option<&ChangeSummary>) -> bool {
    change.is_some_and(|change| {
        change
            .needs
            .iter()
            .flatten()
            .any(|need| need.kind == MergeNeedKind::MergeQueue)
    })
}

/// A merge as the person asked it: a task's pull request at `url`, at the head they saw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Merge {
    pub task_id: String,
    pub head: String,
    pub url: Option<String>,
    pub bypass_queue: bool,
    /// Outputs' Review and merge or Merge now, with commits waiting for Ship: a Ship first for `review` where they wait.
    pub how: Option<MergePayloadHow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Pending,
    Success,
    Error,
}

#[derive(Clone, Debug)]
struct Pressed {
    task_id: String,
    /// The pull request merged, by its address where it was said, or else by its head.
    url: Option<String>,
    head: String,
    bypass: bool,
    /// Whether, gone through, it may still be landing: Review and merge may only have sent its commits up for review.
    lands: bool,
    status: Status,
    at: u64,
    error: Option<String>,
}

/// A pull request's merge under way, wherever in the window it was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressing {
    /// A merge.
    Merge,
    /// A bypass of its queue.
    Bypass,
    /// One going into its queue.
    Queue,
}

/// What a task shows of its merges, as `tasks` read them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Merging {
    /// The tasks shown as merging: pressed and not answered yet, or merged and not yet read back so.
    pub merging: HashSet<String>,
    /// Why each task's last merge failed, where it did, until it is tried again.
    pub failed: HashMap<String, String>,
    /// Of those merging, the tasks whose merge was pressed without its pull request's address: by its head, so its shown
    /// one's.
    pub unaddressed: HashSet<String>,
    /// Of those merging, the tasks going into their branch's merge queue, shown there from just after the press.
    pub queuing: HashSet<String>,
}

/// A task as `useMerging` reads it: its id and the pull request its card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownTask {
    pub task_id: String,
    pub change: Option<ChangeSummary>,
}

impl From<&BoardTask> for ShownTask {
    fn from(task: &BoardTask) -> ShownTask {
        ShownTask {
            task_id: task.task_id.clone(),
            change: task.change.clone(),
        }
    }
}

#[derive(Default)]
struct Held {
    urls: Vec<String>,
}

#[derive(Default)]
struct Inner {
    /// Every merge pressed, in order: the last of each key is what shows.
    pressed: Vec<Pressed>,
    /// The presses whose pull request a read has said is in its merge queue, window-wide: from then on the reads say
    /// where it stands, so one the queue takes out again is out, not shown in it or merging still.
    confirmed: HashSet<String>,
    held: Vec<(u64, Held)>,
    holds: u64,
}

/// What the runtime answered a merge, for whoever waits on it.
#[derive(Default)]
struct Answered {
    said: Option<Result<(), Failed>>,
    waker: Option<std::task::Waker>,
}

/// The window's merges: every press, wherever it was made, and what each screen reads of them.
#[derive(Clone)]
pub struct Merges {
    scope: Scope,
    inner: Rc<RefCell<Inner>>,
}

/// Pull requests held for a press that merges them in turn; let go as it is dropped.
pub struct Hold {
    inner: Rc<RefCell<Inner>>,
    scope: Scope,
    at: Option<u64>,
}

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(at) = self.at.take() {
            self.inner.borrow_mut().held.retain(|(held, _)| *held != at);
            self.scope.changed();
        }
    }
}

fn press_of(one: &Pressed) -> String {
    format!("{} {}", one.task_id, one.at)
}

/// How a screen that shows them is told, while it is there.
type Telling = Weak<dyn Fn()>;

/// A workspace's merges, and the screens that show them.
struct Shared {
    workspace: Weak<Workspace>,
    inner: Rc<RefCell<Inner>>,
    screens: Rc<RefCell<Vec<Telling>>>,
}

thread_local! {
    static SHARED: RefCell<Vec<Shared>> = const { RefCell::new(Vec::new()) };
}

impl Merges {
    /// A workspace's merges, the same for every screen in the window: pressed on one, a merge shows on all of them.
    pub fn of(workspace: &Rc<Workspace>, scope: &Scope) -> Merges {
        SHARED.with(|shared| {
            let mut shared = shared.borrow_mut();
            shared.retain(|one| one.workspace.strong_count() > 0);
            let at = shared
                .iter()
                .position(|one| std::ptr::eq(one.workspace.as_ptr(), Rc::as_ptr(workspace)))
                .unwrap_or_else(|| {
                    shared.push(Shared {
                        workspace: Rc::downgrade(workspace),
                        inner: Rc::default(),
                        screens: Rc::default(),
                    });
                    shared.len() - 1
                });
            let one = &shared[at];
            one.screens.borrow_mut().push(scope.hearing());
            let screens = one.screens.clone();
            Merges {
                scope: Scope::new(scope.runtime().clone(), move || {
                    let telling: Vec<Rc<dyn Fn()>> = {
                        let mut screens = screens.borrow_mut();
                        screens.retain(|screen| screen.strong_count() > 0);
                        screens.iter().filter_map(Weak::upgrade).collect()
                    };
                    telling.iter().for_each(|tell| tell());
                }),
                inner: one.inner.clone(),
            }
        })
    }

    pub fn new(scope: &Scope) -> Merges {
        Merges {
            scope: scope.clone(),
            inner: Rc::default(),
        }
    }

    /// Merges a task's pull request, as every screen in the window sees it go: merging at once, and failed as the runtime
    /// said where it refuses.
    pub fn merge(&self, calls: &Calls, merge: Merge) {
        drop(self.merging_of(calls, merge));
    }

    /// The same, saying once the runtime answered whether it took the merge, and why where it refused, in words.
    pub fn merging_of(&self, calls: &Calls, merge: Merge) -> BoxedLocal<Result<(), String>> {
        let sent = self.sending(calls, merge);
        async move { sent.await.map_err(|failed| failed.words()) }.boxed_local()
    }

    /// The same, with the refusal itself: the merge goes on whether or not what this gives is waited on.
    pub fn sending(&self, calls: &Calls, merge: Merge) -> BoxedLocal<Result<(), Failed>> {
        let answered: Rc<RefCell<Answered>> = Rc::default();
        let at = self.scope.now();
        let index = {
            let mut inner = self.inner.borrow_mut();
            inner.pressed.push(Pressed {
                task_id: merge.task_id.clone(),
                url: merge.url.clone(),
                head: merge.head.clone(),
                bypass: merge.bypass_queue,
                lands: merge.how != Some(MergePayloadHow::Review),
                status: Status::Pending,
                at,
                error: None,
            });
            inner.pressed.len() - 1
        };
        self.scope.changed();
        // Read again as each end comes: its press has answered for itself long enough to go up into its queue.
        self.wake(QUEUES_AFTER);
        let send = calls.call::<calls::Merge>(MergePayload {
            task_id: merge.task_id,
            head: merge.head,
            url: merge.url,
            bypass_queue: merge.bypass_queue.then_some(true),
            how: merge.how,
            command_id: command_id(),
            ..Default::default()
        });
        let (merges, scope, said_to) = (self.clone(), self.scope.clone(), answered.clone());
        scope.detach(async move {
            let answer = send.await;
            let answered_at = merges.scope.now();
            {
                let mut inner = merges.inner.borrow_mut();
                let one = &mut inner.pressed[index];
                let said = match answer {
                    Ok(_) => {
                        one.status = Status::Success;
                        Ok(())
                    }
                    Err(failed) => {
                        one.status = Status::Error;
                        one.error = Some(failed.words());
                        Err(failed)
                    }
                };
                let mut answered = said_to.borrow_mut();
                answered.said = Some(said);
                if let Some(waker) = answered.waker.take() {
                    waker.wake();
                }
            }
            merges.scope.changed();
            // A merge that went through stops showing as merging, though it still reads open, a minute after its press.
            let rest = (at + LANDS_WITHIN).saturating_sub(answered_at);
            merges.wake(rest);
        });
        std::future::poll_fn(move |cx| {
            let mut answered = answered.borrow_mut();
            match answered.said.take() {
                Some(said) => std::task::Poll::Ready(said),
                None => {
                    answered.waker = Some(cx.waker().clone());
                    std::task::Poll::Pending
                }
            }
        })
        .boxed_local()
    }

    /// Tells the screens read again once `ms` have passed.
    fn wake(&self, ms: u64) {
        let scope = self.scope.clone();
        self.scope.detach(async move {
            scope.sleep(ms).await;
            scope.changed();
        });
    }

    /// The last merge pressed for each key.
    fn last(&self, key_of: impl Fn(&Pressed) -> Option<String>) -> Vec<(String, Pressed)> {
        let inner = self.inner.borrow();
        let mut last: Vec<(String, Pressed)> = Vec::new();
        for one in &inner.pressed {
            if let Some(key) = key_of(one) {
                match last.iter().position(|(was, _)| *was == key) {
                    Some(place) => last[place].1 = one.clone(),
                    None => last.push((key, one.clone())),
                }
            }
        }
        last
    }

    /// Whether a read has said `one`'s pull request is in its queue, noting it where `change`, its read now, says so.
    fn confirmed_queued(&self, one: &Pressed, change: Option<&ChangeSummary>) -> bool {
        if one.bypass {
            return false;
        }
        let mut inner = self.inner.borrow_mut();
        if change.is_some_and(|c| c.state == ChangeSummaryState::Open && c.queued == Some(true)) {
            inner.confirmed.insert(press_of(one));
        }
        inner.confirmed.contains(&press_of(one))
    }

    /// Whether a merge under way shows in its branch's merge queue already: one that goes through the queue, as its host
    /// last said, once Merge has answered its press, until a read says it is queued itself, or merged.
    fn queuing(&self, one: &Pressed, change: Option<&ChangeSummary>, now: u64) -> bool {
        !one.bypass
            && one.lands
            && change.is_some_and(|c| c.state == ChangeSummaryState::Open)
            && merges_through_queue(change)
            && one.at + QUEUES_AFTER <= now
            && !self.confirmed_queued(one, change)
    }

    /// The tasks whose last merge was pressed and not answered yet, or went through and may still be landing: those a read
    /// of them says are merging, or were a moment ago.
    pub fn under_way(&self) -> Vec<String> {
        let now = self.scope.now();
        self.last(|one| Some(one.task_id.clone()))
            .into_iter()
            .filter(|(_, one)| match one.status {
                Status::Pending => true,
                Status::Success => one.lands && one.at + LANDS_WITHIN > now,
                Status::Error => false,
            })
            .map(|(task_id, _)| task_id)
            .collect()
    }

    /// The pull requests, by address, whose merge is under way wherever in the window it was pressed: pressed and not
    /// answered, or gone through and not yet read back queued or merged, as `changes` read them. Kept by each pull
    /// request, not by its task, so a task's second pull request is never merged twice, whichever screen is open.
    pub fn pressed_merges(&self, changes: &[ChangeSummary]) -> HashMap<String, Pressing> {
        let now = self.scope.now();
        let read: HashMap<&str, &ChangeSummary> = changes
            .iter()
            .map(|change| (change.url.as_str(), change))
            .collect();
        let mut under = HashMap::new();
        for (url, one) in self.last(|one| one.url.clone()) {
            let change = read.get(url.as_str()).copied();
            // Once read in its queue, the reads say where it stands, though Merge hasn't answered yet: taken out
            // again, it is out.
            if self.confirmed_queued(&one, change) {
                continue;
            }
            // Gone through, it lands while it still reads open.
            let landing = one.status == Status::Success
                && one.lands
                && one.at + LANDS_WITHIN > now
                && change.is_some_and(|c| c.state == ChangeSummaryState::Open);
            if one.status == Status::Pending || landing {
                let how = if one.bypass {
                    Pressing::Bypass
                } else if self.queuing(&one, change, now) {
                    Pressing::Queue
                } else {
                    Pressing::Merge
                };
                under.insert(url, how);
            }
        }
        under
    }

    /// The pull requests, by address, a read has said were in their merge queue since their merge was pressed, and says
    /// now are open and out of it: the queue took them out, so they are the person's to merge again, though the press
    /// may not have answered yet.
    pub fn taken_out(&self, changes: &[ChangeSummary]) -> HashSet<String> {
        let read: HashMap<&str, &ChangeSummary> = changes
            .iter()
            .map(|change| (change.url.as_str(), change))
            .collect();
        self.last(|one| one.url.clone())
            .into_iter()
            .filter(|(url, one)| {
                let change = read.get(url.as_str()).copied();
                change
                    .is_some_and(|c| c.state == ChangeSummaryState::Open && c.queued != Some(true))
                    && self.confirmed_queued(one, change)
            })
            .map(|(url, _)| url)
            .collect()
    }

    /// Holds pull requests for a press that merges them in turn, window-wide, for as long as the press lasts: left and
    /// come back to, the task offers none of them a Merge of its own meanwhile. What it gives lets them go as it drops.
    pub fn hold_merges(&self, _task_id: &str, urls: &[String]) -> Hold {
        let mut inner = self.inner.borrow_mut();
        let at = (!urls.is_empty()).then(|| {
            inner.holds += 1;
            let at = inner.holds;
            inner.held.push((
                at,
                Held {
                    urls: urls.to_vec(),
                },
            ));
            at
        });
        drop(inner);
        self.scope.changed();
        Hold {
            inner: self.inner.clone(),
            scope: self.scope.clone(),
            at,
        }
    }

    /// The pull requests held for a press under way anywhere in the window, by address, until each one's turn comes.
    pub fn held_merges(&self) -> HashSet<String> {
        self.inner
            .borrow()
            .held
            .iter()
            .flat_map(|(_, held)| held.urls.iter().cloned())
            .collect()
    }

    /// Where each task's merges stand, as `tasks` read them, the last pressed for each.
    pub fn merging(&self, tasks: &[ShownTask]) -> Merging {
        let now = self.scope.now();
        // The pull request each task shows, while it is open: another of the task's, once one merged, is the person's to
        // accept.
        let open: HashMap<&str, &ChangeSummary> = tasks
            .iter()
            .filter_map(|task| {
                task.change
                    .as_ref()
                    .filter(|change| change.state == ChangeSummaryState::Open)
                    .map(|change| (task.task_id.as_str(), change))
            })
            .collect();
        let landing = |one: &Pressed| {
            open.get(one.task_id.as_str())
                .is_some_and(|shown| match &one.url {
                    None => shown.head.as_deref() == Some(one.head.as_str()),
                    Some(url) => shown.url == *url,
                })
        };
        let mut out = Merging::default();
        let last = self.last(|one| Some(one.task_id.clone()));
        for (_, one) in &last {
            let shown = open.get(one.task_id.as_str()).copied();
            // Read in its queue, the queue has it: the reads say where it stands from then on, Merge answered or not.
            if landing(one) && self.confirmed_queued(one, shown) {
                continue;
            }
            match one.status {
                Status::Pending => {
                    out.merging.insert(one.task_id.clone());
                }
                Status::Success if one.lands && landing(one) && one.at + LANDS_WITHIN > now => {
                    out.merging.insert(one.task_id.clone());
                }
                Status::Error => {
                    out.failed
                        .insert(one.task_id.clone(), one.error.clone().unwrap_or_default());
                }
                Status::Success => {}
            }
            if out.merging.contains(&one.task_id) && landing(one) && self.queuing(one, shown, now) {
                out.queuing.insert(one.task_id.clone());
            }
        }
        for (_, one) in &last {
            if one.url.is_none() && out.merging.contains(&one.task_id) {
                out.unaddressed.insert(one.task_id.clone());
            }
        }
        out
    }
}

/// Where a pull request's merge stands, as every Merge button shows it in its place: `merging` from the press until the
/// runtime says otherwise, then `queued` while its branch's merge queue holds it, `merged` once it landed; none where it
/// is the person's to merge, as before the press or after a merge that failed, which its place says beside it.
///
/// `bypassing`: the merge under way bypasses its queue: Merging, though it still reads queued, so nothing offers the
/// bypass again. `queuing`: the merge under way goes into its queue, its press answered: in the queue already, before the
/// runtime reads it so.
pub fn merge_standing_of(
    change: Option<&ChangeSummary>,
    merging: bool,
    bypassing: bool,
    queuing: bool,
) -> Option<MergeStanding> {
    let Some(change) = change else {
        return merging.then_some(MergeStanding::Merging);
    };
    match change.state {
        ChangeSummaryState::Merged => return Some(MergeStanding::Merged),
        ChangeSummaryState::Open => {}
        _ => return None,
    }
    if (change.queued == Some(true) || (merging && queuing)) && !(merging && bypassing) {
        return Some(MergeStanding::Queued);
    }
    merging.then_some(MergeStanding::Merging)
}

/// Tasks as the board and the home place them: one ready whose merge is under way, or whose pull request is in its merge
/// queue, is at work, out of Needs you, until it is settled or the queue takes it out. One of `queuing`, going into its
/// queue, is in it from just after the press.
pub fn as_merging<T: Placed>(
    tasks: &[T],
    merging: &HashSet<String>,
    queuing: &HashSet<String>,
) -> Vec<Arc<BoardTask>> {
    tasks
        .iter()
        .map(|placed| {
            let task = placed.card();
            if task.phase == TaskPhase::Ready
                && (queued_to_merge(task) || merging.contains(&task.task_id))
            {
                // Althar's at work on it, or its host, not an agent: nothing waits for a place or a reset.
                let mut at_work = task.clone();
                at_work.phase = TaskPhase::Running;
                at_work.step = Some(
                    if queued_to_merge(task)
                        || (merging.contains(&task.task_id) && queuing.contains(&task.task_id))
                    {
                        MERGE_QUEUE_STEP
                    } else {
                        MERGING_STEP
                    }
                    .to_owned(),
                );
                at_work.queued = None;
                at_work.waits = None;
                at_work.reconnects = None;
                at_work.continues = Some(false);
                at_work.in_line = Some(false);
                Arc::new(at_work)
            } else {
                placed.shared()
            }
        })
        .collect()
}

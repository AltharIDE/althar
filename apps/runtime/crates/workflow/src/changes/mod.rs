//! A task's change on its code host (docs/architecture/06; packages/runtime/src/workflow/changes): the pull request it ends
//! with, and listening to it: how one stands, what its checks and its people say, and what it conflicts with, for its lead to resolve;
//! what the person publishes, pushes or merges comes with those commands, as do a merge's issue and the review owed after it.

mod after_end;
mod after_look;
mod ahead;
pub(crate) mod aside;
mod askable;
mod asking_remotes;
mod attach;
mod attached;
mod bases;
mod branch_moves;
mod branches;
pub mod checks;
mod closing;
mod conflicts;
mod cut_short;
mod describing;
mod destinations;
pub mod follow_up_words;
mod following;
pub(crate) mod guarded;
mod hands;
pub(crate) mod heard;
mod holding;
mod in_line;
pub mod issue_parts;
mod issue_ties;
mod its_branch;
mod joining;
pub mod keeping;
mod kept;
pub mod lead;
pub(crate) mod lead_acts;
mod lead_pushes;
pub(crate) mod lead_reads;
pub mod lead_stopped;
pub(crate) mod lead_tags;
mod leaving_out;
pub(crate) mod left_by;
pub mod local_merge;
mod look;
mod look_here;
mod merged;
pub mod merging;
mod merging_here;
mod next_branch;
mod open_change;
mod opening;
pub mod others;
mod over;
pub mod pace;
mod plan_ending;
mod publishing;
mod push_left;
pub mod pushed;
mod pushing;
mod reaching;
pub mod records;
pub(crate) mod redescribing;
mod reruns;
mod resolving;
mod retargeting;
pub(crate) mod retitling;
mod review_record;
pub mod review_shown;
mod rounds;
pub mod rules_change;
mod said;
mod screenshots;
mod settled;
mod settling;
pub mod ship;
pub(crate) mod shipping;
mod turns;
mod upstream;
mod voices;
mod waiting;

use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use althar_git::Git;
use althar_kit::background::{AfterOpen, Background, KeyedLock, Queue, Scope, contained, startup};
use althar_kit::clock::SharedClock;
use althar_kit::errors::{CommandRefusedWhy, ErrorCode};
use althar_record::{Cause, Ledger};
use althar_rt_place::agents::Agents;
use althar_rt_place::agents::models::offered::AgentModels;
use althar_rt_place::code_hosts::credit_branch::Memory;
use althar_rt_place::code_hosts::recorded_remotes::{RECENT, RecordedRemotes, RemotesOf};
use althar_rt_place::connections::Connections;
use althar_rt_place::going::Going;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::workers::back::WorkBack;
use althar_rt_place::worktrees::local::Local;
use althar_rt_read::Queries;
use althar_rt_store::follow_ups::{EndKind, FollowUps};
use althar_rt_store::{ActError, Instance, Reads};
use futures_util::future::BoxFuture;

use self::after_end::Ends;
pub use self::attach::Attached;
use self::attach::{Asker, Attaches};
use self::conflicts::Looks;
use self::lead::Lead;
use self::look_here::sweeps_every;
use self::merging::After;
use self::open_change::Asks;
pub use self::opening::{IssueLink, issues_of};
pub(crate) use self::over::Unshipped;
use self::plan_ending::step_owes;
pub use self::plan_ending::{Ended, Ending};
pub(crate) use self::redescribing::{Anew, refusal_of};
use self::resolving::Rounds;
pub(crate) use self::retargeting::{MovesToward, Retargeted};
use self::ship::Ships;
use self::ship::kept::KeptShips;
use self::ship::reviewing::Reviews;
use self::turns::{Listening, PaceKept};
use crate::busy::Busy;
use crate::drafts::Drafts;
use crate::failed::Failed;
use crate::outward::Outside;
use crate::pull_requests::follow::{self, Following};
use crate::reviews::after_merge::MergeReviews;

/// How often what Althar listens to is asked about.
const EVERY: Duration = Duration::from_secs(30);

/// The models each agent offers, as they are known now; none, where that can't be read.
pub type Catalog = Arc<dyn Fn() -> BoxFuture<'static, Vec<AgentModels>> + Send + Sync>;

/// What went wrong, in words for the person.
pub type Says = Arc<dyn Fn(Failed) -> String + Send + Sync>;

/// How often a worker that wasn't connected as its work was asked for is looked for.
const COMES_BACK_EVERY: Duration = Duration::from_secs(5);

/// What tasks' changes stand on.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub connections: Connections,
    pub git: Git,
    pub clock: SharedClock,
    pub queries: Queries,
    pub policies: Policies,
    pub follow_ups: FollowUps,
    pub going: Arc<dyn Going>,
    pub lead: Arc<dyn Lead>,
    pub background: Background,
    /// What a merge begun in a folder is finished in.
    pub scope: Scope,
    /// What waits for the first screen.
    pub after_open: AfterOpen,
    /// This launch, for what is done outside Althar.
    pub launch_id: String,
    /// The agents Althar runs, whose credit a commit sent has none of.
    pub agents: Agents,
    /// What names the model that reviewed a change, on its pull request.
    pub models: Catalog,
    /// Where tasks work, whose folders hold what a lead left uncommitted.
    pub local: Arc<Local>,
    /// How a thread says why a step stopped, as the window would.
    pub says: Says,
    /// The places among the agents at work.
    pub busy: Busy,
    /// The Ships kept for after their leads' turns, which a task's stop lets go of.
    pub kept_ships: KeptShips,
    /// Tasks' work on their workers, brought back and pushed from there.
    pub work_back: WorkBack,
}

/// Tasks' changes on their code hosts. Cloning it shares it.
#[derive(Clone)]
pub struct Changes(Arc<Inner>);

struct Inner {
    listening: Listening,
    following: Following,
    wake: Queue<Option<String>>,
    ships: Ships,
    /// The tasks whose branches' remotes are being asked where they are.
    asking: asking_remotes::Asking,
    /// What has a Ship's work read before it goes up, which is made after.
    reviews: OnceLock<Arc<dyn Reviews>>,
}

impl Inner {
    async fn work_comes_back(&self) {
        let listening = &self.listening;
        let back = listening.work_back.comes_back().await;
        let back = back.unwrap_or_else(|error| {
            tracing::warn!(place = "Changes.workComesBack", %error, "Could not tell whose work comes back from its worker");
            Vec::new()
        });
        for task_id in back {
            // A conflict that waited for it is looked at then, rather than at its pull request's next look.
            let bringing = async {
                let back = listening.work_back.from_worker(&task_id, None).await?;
                match back {
                    None => listening.look_back_again(&task_id).await,
                    Some(_) => Ok::<_, Failed>(()),
                }
            };
            let bringing = listening.locks.with_lock(&task_id, bringing);
            if let Some(Err(error)) = contained(Box::pin(bringing)).await {
                tracing::warn!(place = "Changes.workComesBack", %error, "Could not bring a task's work back from its worker");
            }
        }
    }
}

impl Changes {
    pub fn new(parts: Parts) -> Self {
        let every = EVERY.as_millis() as f64;
        let following = Following::new(follow::Parts {
            ledger: parts.ledger.clone(),
            instance: parts.instance.clone(),
            connections: parts.connections.clone(),
            git: parts.git.clone(),
            clock: parts.clock.clone(),
            every,
        });
        let outside = Outside {
            ledger: parts.ledger.clone(),
            launch_id: parts.launch_id,
            system_id: parts.instance.system_id.clone(),
        };
        let remotes = Arc::new(RecordedRemotes::new(
            parts.git.clone(),
            parts.ledger.clone(),
            parts.instance.device_id.clone(),
            parts.clock.clone(),
        ));
        let listening = |itself: &Weak<Inner>| Listening {
            remotes,
            memory: Memory::new(parts.ledger.clone()),
            agents: parts.agents,
            models: parts.models,
            local: parts.local,
            reads: Reads::new(parts.ledger.store().clone()),
            ledger: parts.ledger,
            instance: parts.instance,
            git: parts.git,
            clock: parts.clock,
            queries: parts.queries,
            connections: parts.connections,
            policies: parts.policies,
            follow_ups: parts.follow_ups,
            going: parts.going,
            lead: parts.lead,
            background: parts.background,
            scope: parts.scope,
            after_open: parts.after_open,
            outside,
            says: parts.says,
            every,
            locks: KeyedLock::default(),
            branches: KeyedLock::default(),
            attaching: KeyedLock::default(),
            ends: Ends::default(),
            pace: PaceKept::default(),
            looks: Looks::default(),
            merge_reviews: Arc::default(),
            drafts: Arc::default(),
            busy: parts.busy,
            work_back: parts.work_back,
            rounds: Rounds::default(),
            itself: itself.clone(),
        };
        let kept_ships = parts.kept_ships.clone();
        let changes = Self(Arc::new_cyclic(|itself| Inner {
            listening: listening(itself),
            following,
            wake: Queue::sliding(16),
            ships: Ships::with(kept_ships),
            asking: Default::default(),
            reviews: OnceLock::new(),
        }));
        changes.starts_rounds();
        changes
    }

    /// What reads the work that merged with no review of it. Said again, the first stands.
    pub fn reviewed_after(&self, reviews: MergeReviews) {
        drop(self.0.listening.merge_reviews.set(reviews));
    }

    /// What moves a task's issues on with its pull requests. Said again, the first stands.
    pub fn moves_issues_with(&self, drafts: Drafts) {
        drop(self.0.listening.drafts.set(drafts));
    }

    /// Listens, a turn every half minute, and sooner for a task that asks: which takes none of the rest's time, so tasks
    /// opened one after another never keep the others from being asked about.
    pub fn begin(&self) {
        let inner = self.0.clone();
        let (background, scope) = (&self.0.listening.background, &self.0.listening.scope);
        background.run("Changes.listen", scope, move |turns| async move {
            turns.claim(&inner.wake);
            let every = EVERY.as_millis() as i64;
            let mut due = inner.listening.now() + every;
            loop {
                // Never longer than a turn is, though the clock was set back since the last.
                let left = (due - inner.listening.now()).min(every);
                let left = u64::try_from(left).unwrap_or_default();
                let asked = if left == 0 {
                    None
                } else {
                    match turns
                        .take_within(&inner.wake, Duration::from_millis(left))
                        .await
                    {
                        Ok(asked) => asked.flatten(),
                        Err(_) => return,
                    }
                };
                let all = asked.is_none();
                let listening = async {
                    // A review after a merge that didn't start goes again, before the news of the turn.
                    if let Some(reviews) = inner.listening.merge_reviews.get() {
                        contained(reviews.retries()).await;
                    }
                    inner.listen_once(asked).await;
                };
                turns.round(Box::pin(listening)).await;
                if all {
                    due = inner.listening.now() + every;
                }
            }
        });
        let inner = self.0.clone();
        // A task's work on a worker that wasn't connected comes back by itself once it is, as Try again would bring it: its card then
        // says nothing of it, with nothing the person had to do, after an update's restart or a dropped connection.
        background.run("Changes.workComesBack", scope, move |looping| async move {
            loop {
                looping.sleep(COMES_BACK_EVERY).await;
                looping.round(Box::pin(inner.work_comes_back())).await;
            }
        });
        let inner = self.0.clone();
        background.run("Changes.conflicts", scope, move |turns| async move {
            let moved = &inner.listening.looks.moved;
            turns.claim(moved);
            let every = sweeps_every(inner.listening.every);
            while turns.take_within(moved, every).await.is_ok() {
                turns.round(Box::pin(inner.sweep_conflicts())).await;
            }
        });
    }

    /// At launch, once the first screen is there: a lead an earlier one left resolving a conflict is asked again, or what it did is
    /// settled; a worktree's move onto its next pull request's branch, and a merge here, that a
    /// stop left unrecorded are taken up, then what a turn cut short by the stop committed is held for Ship, as its end would have,
    /// and what a lead left goes up, where its project's rules push it on its own.
    pub fn sweep(&self) {
        let (inner, listening) = (self.0.clone(), &self.0.listening);
        let gate = listening.after_open.clone();
        let sweeping = async move {
            inner.listening.take_rounds_up().await;
            inner.listening.take_all_up().await;
            inner.listening.take_merges_up().await;
            inner.listening.hold_after_restart().await;
            inner.listening.push_now(None).await;
        };
        (listening.background).after_open("Changes.sweep", &listening.scope, gate, sweeping);
        self.read_again();
    }

    /// At launch, once the first screen is there: how the pull requests settled tasks left open stand now, each repository's
    /// remotes as its clone has them, so one added since is known, and the reviews merges are owed, started.
    fn read_again(&self) {
        let listening = &self.0.listening;
        let (background, scope) = (&listening.background, &listening.scope);
        let inner = self.0.clone();
        let settled = async move {
            let listening = &inner.listening;
            startup(
                &listening.clock,
                "settled-pull-requests",
                listening.read_settled(),
            )
            .await;
        };
        let gate = listening.after_open.clone();
        background.after_open("Changes.readSettled", scope, gate, settled);
        let (clock, remotes) = (listening.clock.clone(), listening.remotes.clone());
        let read = async move {
            startup(
                &clock,
                "repository-remotes",
                remotes.refresh(RemotesOf::All, None),
            )
            .await;
        };
        let gate = listening.after_open.clone();
        background.after_open("Changes.remotes", scope, gate, read);
        let (clock, reviews) = (listening.clock.clone(), listening.merge_reviews.clone());
        let retried = async move {
            if let Some(reviews) = reviews.get() {
                startup(&clock, "reviews-after-merge", reviews.retries()).await;
            }
        };
        let gate = listening.after_open.clone();
        background.after_open("Changes.reviewsAfterMerge", scope, gate, retried);
    }

    /// Repositories' remotes read again from their clones, apart: one added while Althar runs is found on the next read, and
    /// what asks for their host never waits on git. Publishing and a run's ending read them first, and wait.
    pub fn look_at_remotes(&self, of: RemotesOf) {
        let listening = &self.0.listening;
        let remotes = listening.remotes.clone();
        let reading = async move { remotes.refresh(of, Some(RECENT)).await };
        (listening.background).fork("Changes.remotes", &listening.scope, reading);
    }

    /// As `look_at_remotes`, waited for, whenever they were last read: one of them was just published.
    pub async fn read_remotes(&self, of: RemotesOf) {
        self.0.listening.remotes.refresh(of, None).await;
    }

    /// What a lead's turn ending, or its session going, is looked at for, as what follows from them, in the order they came.
    pub fn follow_ends(&self) {
        let (inner, listening) = (self.0.clone(), &self.0.listening);
        let of = [EndKind::TurnEnded, EndKind::SessionEnded];
        (listening.follow_ups).after(
            "Changes.afterEnd",
            &of,
            &listening.scope,
            move |end, given| {
                let inner = inner.clone();
                async move {
                    inner.look_after(&end, &given).await;
                    Ok::<_, Failed>(())
                }
            },
        );
    }

    /// At launch: what an earlier one was doing outside Althar when it stopped is uncertain.
    pub async fn reconcile(&self) {
        if let Err(error) = self.0.listening.outside.reconcile().await {
            tracing::warn!(error = %error, "Could not settle what was being done outside Althar as it stopped");
        }
    }

    /// A project's rules push what its leads commit on its own from now: what they left goes up.
    pub fn push_now(&self, project_id: &str) {
        let (inner, project_id) = (self.0.clone(), project_id.to_owned());
        let listening = &self.0.listening;
        let pushing = async move { inner.listening.push_now(Some(&project_id)).await };
        (listening.background).fork("Changes.pushNow", &listening.scope, pushing);
    }

    /// Asks about a task's pull requests now, and often for a while.
    pub fn refresh(&self, task_id: &str) {
        let listening = &self.0.listening;
        listening.pace.news(task_id, listening.now() as f64);
        self.0.wake.offer(Some(task_id.to_owned()));
    }

    /// Looks now for what a task's branches conflict with, as its person's Resolve now, past what kept it from its lead. Its card
    /// stops saying what did before this answers, so a read after it shows the press, not what it pressed; and says what this look
    /// found once it ends.
    pub async fn resolve_now(&self, task_id: String) {
        let (inner, listening) = (self.0.clone(), &self.0.listening);
        listening.looking(&task_id).await;
        let looking = async move { inner.listening.resolve_now(&task_id).await };
        (listening.background).fork("Changes.resolveNow", &listening.scope, looking);
    }

    /// Looks now for what a task's branches conflict with, as its lead is to resolve that on its own from now on.
    pub fn resolves_conflicts(&self, task_id: String) {
        let (inner, listening) = (self.0.clone(), &self.0.listening);
        let looking = async move { inner.listening.conflicts_of_task(&task_id, false).await };
        (listening.background).fork("Changes.resolveNow", &listening.scope, looking);
    }

    /// Looks now for what conflicts in each of a project's open tasks.
    pub fn look_for_conflicts(&self, project_id: String) {
        let (inner, listening) = (self.0.clone(), &self.0.listening);
        let looking = async move { inner.listening.conflicts_in(project_id).await };
        (listening.background).fork("Changes.lookForConflicts", &listening.scope, looking);
    }

    /// Listens to a task's change at `url` no more, as the person says.
    pub async fn stop_listening(
        &self,
        cause: Cause,
        task_id: &str,
        url: &str,
    ) -> Result<(), ActError> {
        self.0.listening.stop(cause, task_id, url).await
    }

    /// Opens the task's pull request, or its next, after its last merged or closed: a draft. Where its plan has a reviewer before
    /// its work ships, it ships instead, its review first (`publishAsked`, packages/runtime/src/workflow/runs/planChanges.ts).
    pub async fn open_change(&self, cause: Cause, task_id: String) -> Result<(), Failed> {
        if self.is_reviewed_first(&task_id, Asks::Person).await? {
            return self.ship_a_draft(cause, task_id).await;
        }
        let opens = |of: Arc<Inner>, task_id| of.opens_change(task_id, Asks::Person);
        self.asked(cause, "Runs.publish", task_id, opens).await
    }

    /// The same as a tool nobody asked does, by itself: only as its work ended, and nothing began since.
    pub async fn open_ended(&self, cause: Cause, task_id: String) -> Result<(), Failed> {
        if self.is_reviewed_first(&task_id, Asks::Itself).await? {
            return self.ship_a_draft(cause, task_id).await;
        }
        let opens = |of: Arc<Inner>, task_id| of.opens_change(task_id, Asks::Itself);
        self.asked(cause, "Runs.publish", task_id, opens).await
    }

    /// And as a run ends with commits past its last.
    pub async fn open_next(&self, task_id: String) -> Result<(), Failed> {
        let opens = |of: Arc<Inner>, task_id| of.opens_change(task_id, Asks::Itself);
        self.in_turn("Runs.publish", task_id, opens).await
    }

    /// Publishes what a run committed as its plan ends, for the run's step that does. What it opened is asked about once the run
    /// says so (`refresh`).
    pub async fn publish_ending(&self, task_id: String, ending: Ending) -> Result<Ended, Failed> {
        self.in_turn(
            "Changes.publishEnding",
            task_id,
            move |of, task_id| async move { of.listening.publish_ending(&task_id, ending).await },
        )
        .await
    }

    /// Keeps what a run was to send whose end stopped before its publishing could.
    pub async fn keep_sends(&self, task_id: &str, run_id: &str) -> Result<(), Failed> {
        self.0.listening.keep_sends(task_id, run_id).await
    }

    /// Holds for Ship what was committed since a run's publishing stopped, as the run ends with no publishing: once it has, no
    /// turn from before counts as the person's, and Althar's own push would take it. Only such a run takes the task's lock, which
    /// what ends another may hold.
    pub async fn hold_past_step(&self, task_id: &str, run_id: String) -> Result<(), Failed> {
        let task = task_id.to_owned();
        let owes = (self.0.listening).read(move |connection| step_owes(connection, &task));
        if !owes.await? {
            return Ok(());
        }
        let holding = move |of: Arc<Inner>, task: String| async move {
            of.listening.hold_past_step(&task, &run_id).await
        };
        self.in_turn("Changes.holdPastStep", task_id.to_owned(), holding)
            .await
    }

    /// Attaches the task to an open pull request it didn't open, by its link or its number: at once where its branch is based on
    /// that one's head, else only as the person says it starts there. One at a time across every task: whether another follows one,
    /// or sends its work there, is read and the attachment written with no other attaching in between.
    pub async fn attach(
        &self,
        cause: Cause,
        task_id: String,
        pull_request: String,
        start: bool,
    ) -> Result<Attached, Failed> {
        let attaching = Self::attaching(pull_request, start, Asker::Person);
        (self.asked(cause, "Changes.attach", task_id, attaching)).await
    }

    /// The same, as the coordinator does it.
    pub async fn attach_as_coordinator(
        &self,
        task_id: String,
        pull_request: String,
        start: bool,
    ) -> Result<Attached, Failed> {
        let attaching = Self::attaching(pull_request, start, Asker::Coordinator);
        (self.in_turn("Changes.attach", task_id, attaching)).await
    }

    fn attaching(
        pull_request: String,
        start: bool,
        by: Asker,
    ) -> impl FnOnce(Arc<Inner>, String) -> BoxFuture<'static, Result<Attached, Failed>> + Send + 'static
    {
        move |of, task_id| {
            Box::pin(async move {
                let (listening, on) = (&of.listening, Attaches::Asked { start, by });
                let attaching = Box::pin(listening.attach(&task_id, &pull_request, on));
                let attached = listening.attaching.with_lock("", attaching).await?;
                if !attached.asks {
                    of.wake.offer(Some(task_id));
                }
                Ok(attached)
            })
        }
    }

    /// Pushes the task's branch to its pull request, up to the commit the person saw: the pull request's address.
    pub async fn push(
        &self,
        cause: Cause,
        task_id: String,
        head: String,
        url: Option<String>,
    ) -> Result<String, Failed> {
        self.asked(
            cause,
            "Changes.push",
            task_id,
            move |of, task_id| async move {
                let pushing = of.listening.push(&task_id, &head, url.as_deref());
                let url = pushing.await?;
                of.wake.offer(Some(task_id));
                Ok(url)
            },
        )
        .await
    }

    /// Replaces what the task's pull request has with its branch here, as the person confirmed.
    pub async fn replace(
        &self,
        cause: Cause,
        task_id: String,
        (head, replaces): (String, String),
        url: Option<String>,
    ) -> Result<(), Failed> {
        self.asked(
            cause,
            "Changes.replace",
            task_id,
            move |of, task_id| async move {
                let replacing = of
                    .listening
                    .replace(&task_id, &head, &replaces, url.as_deref());
                replacing.await?;
                of.wake.offer(Some(task_id));
                Ok(())
            },
        )
        .await
    }

    /// What the lead is told so its branch takes its pull request's commits in.
    pub async fn merge_note(
        &self,
        cause: Cause,
        task_id: String,
        url: Option<String>,
    ) -> Result<String, Failed> {
        self.asked(cause, "Changes.mergeNote", task_id, move |of, task_id| async move {
            of.listening.merge_note(&task_id, url.as_deref()).await
        })
        .await
    }

    /// Brings back what the task's lead did on its worker, for the card's Try again.
    pub async fn push_from_worker(&self, cause: Cause, task_id: String) -> Result<(), Failed> {
        self.asked(
            cause,
            "Changes.pushFromWorker",
            task_id,
            |of, task_id| async move { of.listening.back_first(&task_id).await },
        )
        .await
    }

    /// Pushes the task's branches with no pull request, each up to the commit the person saw, by its repository's slug: each
    /// branch that went, and its remote.
    pub async fn push_branch(
        &self,
        cause: Cause,
        task_id: String,
        heads: Vec<(String, String)>,
    ) -> Result<Vec<(String, String)>, Failed> {
        self.asked(
            cause,
            "Changes.pushBranch",
            task_id,
            move |of, task_id| async move { of.listening.push_branch(&task_id, &heads).await },
        )
        .await
    }

    /// Marks the task's draft ready for review.
    pub async fn mark_ready(
        &self,
        cause: Cause,
        task_id: String,
        url: Option<String>,
    ) -> Result<(), Failed> {
        self.asked(cause, "Changes.markReady", task_id, move |of, task_id| async move {
            of.listening.mark_ready(&task_id, url.as_deref()).await
        })
        .await
    }

    /// Merges the task's pull request at the head the person saw, with those beneath it in its stack; `without_queue`, past its
    /// target's merge queue. One merged is listened to a last time once the task is let go of.
    pub async fn merge(
        &self,
        cause: Cause,
        task_id: String,
        (head, url): (String, Option<String>),
        without_queue: bool,
    ) -> Result<(), Failed> {
        self.asked(
            cause,
            "Changes.merge",
            task_id,
            move |of, task_id| async move {
                let mut after = Vec::new();
                let listening = &of.listening;
                let merging =
                    listening.merge((&task_id, &head), url.as_deref(), without_queue, &mut after);
                let merged = merging.await;
                of.after_merges(after);
                merged
            },
        )
        .await
    }

    /// Merges here the task's repositories with no pull request, each at the head the person saw, by its slug; one merge here at a
    /// time, whichever task's, as they move the same branches.
    pub async fn merge_here(
        &self,
        cause: Cause,
        task_id: String,
        heads: Vec<(String, String)>,
    ) -> Result<(), Failed> {
        let merged = self.merge_here_while(cause, task_id, heads, stands_anyway());
        merged.await.map(drop)
    }

    /// The same, once the word it is done on still stands, asked as it holds its locks: which branches each merged into.
    pub async fn merge_here_while(
        &self,
        cause: Cause,
        task_id: String,
        heads: Vec<(String, String)>,
        stands: Stands,
    ) -> Result<Vec<String>, Failed> {
        self.asked(
            cause,
            "Changes.mergeHere",
            task_id,
            move |of, task_id| async move {
                let listening = &of.listening;
                let merging = async {
                    stands.await?;
                    listening.merge_here(&task_id, &heads).await
                };
                listening.branches.with_lock("", merging).await
            },
        )
        .await
    }

    /// Pushes the default branches the task merged into here to the remotes they follow, as the person would.
    /// `heads`: where the person saw each, by its repository's slug, refused where one has moved since.
    pub async fn push_here(
        &self,
        cause: Cause,
        task_id: String,
        heads: Option<Vec<(String, String)>>,
    ) -> Result<(), Failed> {
        let pushed = self.push_here_while(cause, task_id, heads, stands_anyway());
        pushed.await.map(drop)
    }

    /// The same, once the word it is done on still stands, asked as it holds its locks: each branch pushed, and where to.
    pub async fn push_here_while(
        &self,
        cause: Cause,
        task_id: String,
        heads: Option<Vec<(String, String)>>,
        stands: Stands,
    ) -> Result<Vec<(String, String)>, Failed> {
        self.asked(
            cause,
            "Changes.pushHere",
            task_id,
            move |of, task_id| async move {
                let listening = &of.listening;
                let pushing = async {
                    stands.await?;
                    listening.push_here(&task_id, heads.as_deref()).await
                };
                listening.branches.with_lock("", pushing).await
            },
        )
        .await
    }

    /// Closes the task's pull request unmerged, and deletes its branch there where asked: what its host said to that, where it
    /// didn't.
    pub async fn close(
        &self,
        cause: Cause,
        task_id: String,
        url: String,
        delete_branch: bool,
    ) -> Result<Option<String>, Failed> {
        self.asked(cause, "Changes.close", task_id, move |of, task_id| async move {
            of.listening.close(&task_id, &url, delete_branch).await
        })
        .await
    }

    /// Does what the person asked on a task's changes, once what is under way on them is done. Once begun it is seen through, a stop or not, so what went to a host is in the record too; one whose turn comes as
    /// the runtime closes isn't begun.
    async fn asked<T, F>(
        &self,
        cause: Cause,
        name: &str,
        task_id: String,
        act: impl FnOnce(Arc<Inner>, String) -> F + Send + 'static,
    ) -> Result<T, Failed>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, Failed>> + Send + 'static,
    {
        let caused = move |of: Arc<Inner>, task: String| cause.over(act(of, task));
        self.in_turn(name, task_id, caused).await
    }

    /// The same of what Althar does by itself, as a run that ends.
    async fn in_turn<T, F>(
        &self,
        name: &str,
        task_id: String,
        act: impl FnOnce(Arc<Inner>, String) -> F + Send + 'static,
    ) -> Result<T, Failed>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, Failed>> + Send + 'static,
    {
        let inner = self.0.clone();
        let listening = &self.0.listening;
        let acting = async move {
            let listening = &inner.listening;
            let task = task_id.clone();
            let its = inner.clone();
            let acting = async {
                if listening.scope.is_closed() {
                    return Err(cut_short());
                }
                Box::pin(act(its, task)).await
            };
            listening.locks.with_lock(&task_id, acting).await
        };
        // Part of the command answered now, where one is.
        let acting = Cause::carried(acting);
        let acting = listening.background.finish(name, &listening.scope, acting);
        acting
            .join()
            .await
            .done()
            .unwrap_or_else(|| Err(cut_short()))
    }
}

/// Whether the word a merge or push is done on still stands, asked once nothing else moves its branches.
pub type Stands = BoxFuture<'static, Result<(), Failed>>;

/// The person's own press.
fn stands_anyway() -> Stands {
    Box::pin(async { Ok(()) })
}

/// What it was cut short in, nobody can tell.
fn cut_short() -> Failed {
    let why = CommandRefusedWhy::OutcomeUnknown;
    ActError::Called {
        reason: "CommandOutcomeUnknown",
        code: Box::new(ErrorCode::CommandRefused { why }),
    }
    .into()
}

impl Inner {
    /// Opens a task's pull request, and has it asked about at once.
    async fn opens_change(self: Arc<Self>, task_id: String, asks: Asks) -> Result<(), Failed> {
        self.listening.open_change(&task_id, asks).await?;
        self.wake.offer(Some(task_id));
        Ok(())
    }

    /// Has what follows each merge done, once the task is let go of.
    fn after_merges(self: &Arc<Self>, after: Vec<After>) {
        let listening = &self.listening;
        for one in after {
            let its = self.clone();
            let following = async move { its.listening.after_merge(one).await };
            (listening.background).fork("Changes.afterMerge", &listening.scope, following);
        }
    }

    /// A turn: one task's changes where it asked, else all that is due, then what waits for one that merged and the
    /// pull requests of the projects' repositories.
    async fn listen_once(&self, only: Option<String>) {
        let turn = contained(self.listening.turn(only.as_deref())).await;
        if let Some(Err(error)) = turn {
            tracing::warn!(place = "Changes.listen", error = %error, "Could not listen to tasks’ pull requests");
        }
        if only.is_some() {
            return;
        }
        let left = contained(self.listening.bring_in_left()).await;
        if let Some(Err(error)) = left {
            tracing::warn!(place = "Changes.listen", error = %error, "Could not read what waits for a merged change");
        }
        if let Some(Err(error)) = contained(self.following.tick()).await {
            tracing::warn!(place = "Changes.follow", error = %error, "Could not follow the projects’ pull requests");
        }
    }
}

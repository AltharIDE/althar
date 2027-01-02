//! Althar's turns of listening to tasks' pull requests (`listenOnce`, `listenTo`, packages/runtime/src/workflow/changes/
//! changes.ts): one whose last news is a while past is asked about less often, and one that can't be asked waits.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use althar_connectors::dates::date_parse;
use althar_connectors::errors::Reason;
use althar_git::Git;
use althar_kit::background::{AfterOpen, Background, KeyedLock, Scope, contained};
use althar_kit::clock::SharedClock;
use althar_record::rusqlite::Connection;
use althar_record::{Cause, Ledger};
use althar_rt_place::agents::Agents;
use althar_rt_place::code_hosts::credit_branch::Memory;
use althar_rt_place::code_hosts::recorded_remotes::RecordedRemotes;
use althar_rt_place::connections::Connections;
use althar_rt_place::going::Going;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::workers::back::WorkBack;
use althar_rt_place::worktrees::local::Local;
use althar_rt_read::Queries;
use althar_rt_read::standing::{Folder, worktree_of};
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};

use super::after_end::Ends;
use super::after_look::Done;
use super::conflicts::{How, Looks};
use super::keeping;
use super::lead::Lead;
use super::pace::{Listened, listen_due};
use super::records::{Link, links_of};
use super::resolving::Rounds;
use super::{Catalog, Inner, Says};
use crate::busy::Busy;
use crate::drafts::Drafts;
use crate::failed::Failed;
use crate::outward::Outside;
use crate::reviews::after_merge::MergeReviews;

/// How many turns running a pull request whose host hasn't worked out whether it conflicts is asked again each turn.
const UNKNOWN_TURNS: u32 = 5;

/// How many turns one that couldn't be asked waits, where its service doesn't say.
const TURNS_AFTER_FAILURE: f64 = 4.0;

/// When each pull request listened to was last asked and had news, in milliseconds.
#[derive(Default)]
struct Pace {
    /// By its task: when it last had news.
    news_at: HashMap<String, f64>,
    /// By its link, as the rest: when it was last asked.
    polled_at: HashMap<String, f64>,
    /// How long one that couldn't be asked waits.
    wait_until: HashMap<String, Wait>,
    /// Those whose host hasn't worked out yet whether they conflict, by how many turns running.
    unknown_for: HashMap<String, u32>,
}

/// How long one that couldn't be asked waits.
#[derive(Clone, Copy)]
struct Wait {
    until: f64,
    /// Its service said so: it isn't asked before, not even as the person looks at its task.
    limited: bool,
}

impl Pace {
    /// Whether its service lets it be asked now.
    fn is_let(&self, link: &Link, now: f64) -> bool {
        let wait = self.wait_until.get(&link.id);
        !wait.is_some_and(|wait| wait.limited && wait.until > now)
    }

    fn is_due(&mut self, link: &Link, now: f64, every: f64) -> bool {
        if self
            .wait_until
            .get(&link.id)
            .is_some_and(|wait| wait.until > now)
        {
            return false;
        }
        // A pull request first seen this launch counts as busy until it has been quiet a while.
        let news_at = *self.news_at.entry(link.task_id.clone()).or_insert(now);
        let unknown = self.unknown_for.get(&link.id).copied().unwrap_or_default();
        let listened = Listened {
            now,
            polled_at: self.polled_at.get(&link.id).copied(),
            news_at,
            every,
        };
        listen_due(&listened) || (1..=UNKNOWN_TURNS).contains(&unknown)
    }

    /// A change no longer listened to, merged, closed, its task or project gone, is forgotten: these would keep one for each
    /// forever.
    fn only(&mut self, listened: &[Link]) {
        let links: HashSet<&str> = listened.iter().map(|link| link.id.as_str()).collect();
        let tasks: HashSet<&str> = listened.iter().map(|link| link.task_id.as_str()).collect();
        self.polled_at.retain(|id, _| links.contains(id.as_str()));
        self.wait_until.retain(|id, _| links.contains(id.as_str()));
        self.unknown_for.retain(|id, _| links.contains(id.as_str()));
        self.news_at.retain(|id, _| tasks.contains(id.as_str()));
    }
}

/// Listening to tasks' pull requests.
pub(super) struct Listening {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub git: Git,
    pub clock: SharedClock,
    pub queries: Queries,
    pub connections: Connections,
    pub policies: Policies,
    pub follow_ups: FollowUps,
    pub going: Arc<dyn Going>,
    pub lead: Arc<dyn Lead>,
    pub background: Background,
    pub scope: Scope,
    pub after_open: AfterOpen,
    pub outside: Outside,
    /// What crediting a branch before it is sent stands on: the agents' names, and what it made of commits before.
    pub agents: Agents,
    pub models: Catalog,
    pub local: Arc<Local>,
    pub memory: Memory,
    /// How a thread says why something stopped, as the window would.
    pub says: Says,
    /// How long a turn is, in milliseconds.
    pub every: f64,
    /// One thing at a time on a task's pull requests.
    pub locks: KeyedLock,
    /// One thing at a time on the repositories' own branches, whichever task moves them: by no name.
    pub branches: KeyedLock,
    /// One task attached to a pull request at a time: by no name.
    pub attaching: KeyedLock,
    /// What waits for a lead to be done after its turn, and what was said of it.
    pub ends: Ends,
    pub pace: PaceKept,
    /// The remotes kept for the repositories, read again from their clones.
    pub remotes: Arc<RecordedRemotes>,
    /// What looks for conflicts remember.
    pub looks: Looks,
    /// What reads the work that merged with no review of it, made with the sessions; none where nothing reads it.
    pub merge_reviews: Arc<OnceLock<MergeReviews>>,
    /// What moves a task's issues on with its pull requests, made with the cards of changes to them; none where nothing does.
    pub drafts: Arc<OnceLock<Drafts>>,
    /// The places among the agents at work, which a lead asked to resolve one takes.
    pub busy: Busy,
    /// Tasks' work on their workers, brought back and pushed from there.
    pub work_back: WorkBack,
    pub rounds: Rounds,
    /// What this is of, for what goes on after what began it.
    pub itself: Weak<Inner>,
}

/// The pace of listening, shared by its turns.
#[derive(Default)]
pub(super) struct PaceKept(Mutex<Pace>);

impl PaceKept {
    fn now(&self) -> MutexGuard<'_, Pace> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Not worked out yet by its host, whether it conflicts is asked again next turn, a few turns running, not taken for a no.
    pub fn unknown(&self, link_id: &str, unknown: bool) {
        let mut pace = self.now();
        if unknown {
            *pace.unknown_for.entry(link_id.to_owned()).or_default() += 1;
        } else {
            pace.unknown_for.remove(link_id);
        }
    }

    /// Whether its service lets a pull request be asked now.
    pub fn is_let(&self, link: &Link, now: f64) -> bool {
        self.now().is_let(link, now)
    }

    /// Something happened on a task's pull request: it is asked about often from now.
    pub fn news(&self, task_id: &str, now: f64) {
        self.now().news_at.insert(task_id.to_owned(), now);
    }
}

/// The pull requests listened to in projects not archived; of one task's, where it is named.
fn listened(connection: &Connection, task_id: Option<&str>) -> Result<Vec<Link>, ReadError> {
    let columns = Link::COLUMNS;
    let listened = format!(
        "SELECT {columns} FROM external_links WHERE kind = 'change' AND listening = 1
            AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL) AND (?1 IS NULL OR task_id = ?1)"
    );
    rows(connection, &listened, [task_id], Link::from)
}

impl Listening {
    pub(super) fn now(&self) -> i64 {
        self.clock.now_millis()
    }

    /// Reads the store.
    pub(super) async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.reads.run(Lane::Background, read).await
    }

    /// The task's folder a pull request is from; none where it was switched to another change's branch.
    pub(super) async fn worktree_of(
        &self,
        task_id: &str,
        url: &str,
    ) -> Result<Option<Folder>, ReadError> {
        self.folder_of(task_id, url, false).await
    }

    /// As `worktree_of`, and with `left` that folder all the same.
    pub(super) async fn folder_of(
        &self,
        task_id: &str,
        url: &str,
        left: bool,
    ) -> Result<Option<Folder>, ReadError> {
        let (task, url) = (task_id.to_owned(), url.to_owned());
        self.queries
            .read_afresh(Lane::Background, move |connection, reading| {
                worktree_of(connection, reading, &task, &url, left)
            })
            .await
    }

    /// A turn: one task's pull requests, asked now, where it is named and their service lets it, else all that are due.
    pub async fn turn(&self, only: Option<&str>) -> Result<(), ReadError> {
        let task = only.map(str::to_owned);
        let links = self
            .read(move |connection| listened(connection, task.as_deref()))
            .await?;
        let now = self.now() as f64;
        let how = self.begins();
        for link in &links {
            {
                let mut pace = self.pace.now();
                let due = match only {
                    Some(_) => pace.is_let(link, now),
                    None => pace.is_due(link, now, self.every),
                };
                if !due {
                    continue;
                }
                pace.polled_at.insert(link.id.clone(), now);
            }
            // One whose look can't be made at all keeps none of the others from theirs.
            if contained(Box::pin(self.listen_to(link, now, how)))
                .await
                .is_none()
            {
                self.wait(link, now, (None, false));
            }
        }
        if only.is_none() {
            self.pace.now().only(&links);
            self.looks.only(&links);
        }
        Ok(())
    }

    /// Asks the host about one listened change now; one that can't be asked waits, as long as its service says or a while.
    pub(super) async fn listen_to(&self, link: &Link, now: f64, how: How) {
        let looked = self.listen(link, how).await;
        self.looked(link, now, looked);
    }

    /// One turn of listening to a change, taking its task to itself as it asks the host, at once: what is new there shows, and is
    /// kept, however long git takes. Where a conflict is to be looked for on what must be fetched first, that is with the task let
    /// go, so a remote that hangs keeps no push or Ship of its waiting, and then the task is taken again for it.
    pub(super) async fn listen(&self, link: &Link, how: How) -> Result<bool, Failed> {
        let task = &link.task_id;
        let looking = self.listens(link, How { apart: true, ..how });
        let Done { happened, rest } = self.locks.with_lock(task, looking).await?;
        let Some(rest) = rest else {
            return Ok(happened);
        };
        let how = How {
            answered: Some(self.begins().began),
            ..how
        };
        let of = (link.id.as_str(), task.as_str());
        self.fetches_first(of, how).await;
        let finishing = Box::pin(self.finish_look(of, how, rest));
        self.locks.with_lock(task, finishing).await?;
        Ok(happened)
    }

    /// The same for whoever has the task to itself already, unless its service says not to ask yet; whether it was looked at.
    pub(super) async fn looks_now(&self, link: &Link) -> bool {
        let now = self.now() as f64;
        {
            let mut pace = self.pace.now();
            if !pace.is_let(link, now) {
                return false;
            }
            pace.polled_at.insert(link.id.clone(), now);
        }
        let looked = self.listens(link, self.begins()).await;
        let looked = looked.map(|done| done.happened);
        let answered = looked.is_ok();
        self.looked(link, now, looked);
        answered
    }

    async fn listens(&self, link: &Link, how: How) -> Result<Done, Failed> {
        // A stop may have held the lock while this turn chose its links. Honour it before asking the host.
        let task = link.task_id.clone();
        let links = self
            .read(move |connection| links_of(connection, &task))
            .await?;
        let still = links.iter().find(|one| one.id == link.id && one.listening);
        match still {
            Some(link) => self.look_so(link, how).await,
            None => Ok(Done::quiet()),
        }
    }

    fn looked(&self, link: &Link, now: f64, looked: Result<bool, Failed>) {
        let error = match looked {
            Ok(happened) => {
                if happened {
                    self.pace.news(&link.task_id, self.now() as f64);
                }
                return;
            }
            Err(error) => error,
        };
        let limited =
            matches!(&error, Failed::Host(failed) if failed.reason == Reason::RateLimited);
        let until = match &error {
            Failed::Host(failed) if limited => failed.retry_at.as_deref().and_then(date_parse),
            _ => None,
        };
        self.wait(link, now, (until, limited));
        if !matches!(&error, Failed::Host(failed) if failed.reason != Reason::InvalidResponse) {
            tracing::warn!(error = %error, "Could not listen to a pull request");
        }
    }

    /// One that couldn't be asked waits until its service says, or a few turns.
    fn wait(&self, link: &Link, now: f64, (until, limited): (Option<i64>, bool)) {
        let wait = Wait {
            until: until.map_or(now + self.every * TURNS_AFTER_FAILURE, |until| until as f64),
            limited,
        };
        self.pace.now().wait_until.insert(link.id.clone(), wait);
    }

    /// Listens to a task's change at `url` no more, as the person says: once what is under way on the task is done.
    pub async fn stop(&self, cause: Cause, task_id: &str, url: &str) -> Result<(), ActError> {
        let on = (&self.reads, &self.git);
        let stopping =
            keeping::stop_listening(on, &self.ledger, &self.instance, cause, (task_id, url));
        self.locks.with_lock(task_id, stopping).await
    }
}

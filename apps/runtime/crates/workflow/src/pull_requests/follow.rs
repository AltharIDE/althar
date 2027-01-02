//! Every open pull request in a project's repositories, whoever opened it, for news (ADR-081; packages/runtime/src/
//! workflow/pullRequests/follow.ts). Not a second poller: listening's turn calls [`Following::tick`] each time it runs, and
//! this decides what is due.
//!
//! A pull request followed so has no task, no lead and no card. What is kept of it is facts, in Althar's words: its state,
//! its head, how its checks stand. Never its title, its description or what anyone said on it, whoever opened it: the
//! coordinator hears of a stranger's pull request only what the host says in numbers and states, and a title is the
//! author's to word.
//!
//! What it asks of a host:
//! - the open list, every five minutes, by ETag where the host has them;
//! - a pull request's checks when its head moved or a check still runs, and, at an unchanged head, for a day after they
//!   failed, so a rerun without a push still comes as news;
//! - one an errand waits on as a task's own is read, every turn, and ten times slower once it has been quiet;
//!
//! and all of it within a fifth of the host's hourly allowance, backing off as what is left falls (`follow_budget`).

use std::collections::{HashMap, HashSet};

use althar_connectors::dates::date_parse;
use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::http::Allowance;
use althar_connectors::json::Num;
use althar_connectors::model::{ChangeQuery, ChangeState, ListedChange, ListedState, Repository};
use althar_git::Git;
use althar_kit::clock::{SharedClock, iso_of_millis};
use althar_record::rusqlite::Connection;
use althar_record::{Ledger, Set, WriteError, set};
use althar_rt_place::code_hosts::checks::{Outcome as Sum, checks_of};
use althar_rt_place::code_hosts::pull_request_places::{Place, places_of};
use althar_rt_place::connections::Connections;
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use tokio::sync::Mutex;

use super::follow_budget::{FAILED_READ_FOR, Pace, Spending, easing, list_every};
use super::followed::{
    self, Named, News, Outcome, Row, Waited, Which, followed, task_urls, waited_on,
};
use crate::changes::pace::{Listened, listen_due};

pub use super::followed::names_pull;

/// How often a running check is read again.
const RUNNING_EVERY: f64 = 2.0 * 60_000.0;

/// How long the repositories of a project are kept before they are looked up again.
const PLACES_KEPT: f64 = 5.0 * 60_000.0;

/// How long a repository's description is kept: what it allows doesn't change by the minute.
const REPOSITORY_KEPT: f64 = 60.0 * 60_000.0;

/// How long a head with no checks at all is read again, for a check that starts late.
const EMPTY_FOR: f64 = 30.0 * 60_000.0;

/// How many open pull requests a repository's list is read for. A list this long may hold more, so none missing from it is
/// taken as gone.
const OPEN_LISTED: usize = 100;

/// How soon a followed pull request's checks are read, the first first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// An errand waits on it, and it is due as a task's own would be.
    Awaited,
    /// Its head moved since its checks were read, or they still run.
    Moved,
    /// They failed, or its head had none: read again in case that changed.
    Again,
}

/// What of a followed pull request says when its checks are read.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stands<'a> {
    pub head_sha: Option<&'a str>,
    pub checks_sha: Option<&'a str>,
    pub checks_outcome: Option<&'a str>,
    pub failed_at: Option<&'a str>,
    /// Whether it is due as a task's own pull request would be, where an errand waits on it.
    pub awaited_due: Option<bool>,
    pub now: f64,
    pub polled_at: Option<f64>,
    /// How often its repository's list is read.
    pub every: f64,
    /// How much slower running checks are read, as the host's allowance falls.
    pub ease: f64,
    /// When this head's checks were first found to be none, where they were.
    pub empty_since: Option<f64>,
}

/// Whether `every` has gone by since `at`; or `at` is yet to come, by a clock set back since, which would leave it waiting
/// until then.
fn elapsed(at: f64, now: f64, every: f64) -> bool {
    now < at || now - at >= every
}

/// Whether a followed pull request's checks are due to be read now, and how soon: awaited, when it is due as a task's own
/// pull request would be; moved, one whose head moved since its checks were read, or whose checks still run (every few
/// minutes); again, one whose checks failed, at its unchanged head, for a day after: each time the list is read, so a rerun
/// without a push still comes as news; and, for half an hour after a head turned out to have no checks at all, at each
/// list, in case one starts late. None for the rest: checks that passed, or that the head has none.
pub fn due_rank(of: &Stands<'_>) -> Option<Rank> {
    if let Some(due) = of.awaited_due {
        return due.then_some(Rank::Awaited);
    }
    // Read and found empty, the head is recorded as read: it isn't read again for want of that.
    if of.head_sha.is_some() && of.checks_sha != of.head_sha {
        return Some(Rank::Moved);
    }
    let waited = |every: f64| of.polled_at.is_none_or(|at| elapsed(at, of.now, every));
    let lately = |since: Option<f64>, within: f64| since.is_some_and(|at| of.now - at < within);
    let failed_at = of.failed_at.and_then(date_parse).map(|at| at as f64);
    match of.checks_outcome {
        Some("running") => waited(RUNNING_EVERY * of.ease).then_some(Rank::Moved),
        None => (lately(of.empty_since, EMPTY_FOR) && waited(of.every)).then_some(Rank::Again),
        Some("failed") => {
            (lately(failed_at, FAILED_READ_FOR) && waited(of.every)).then_some(Rank::Again)
        }
        Some(_) => None,
    }
}

/// What following stands on.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub connections: Connections,
    pub git: Git,
    pub clock: SharedClock,
    /// How often a task's own pull request is asked, in milliseconds.
    pub every: f64,
}

/// The pull requests followed, and what was asked of their hosts for them.
pub struct Following {
    parts: Parts,
    reads: Reads,
    seen: Mutex<Seen>,
}

/// What this launch knows of what it reads.
#[derive(Default)]
struct Seen {
    spending: Spending,
    /// When each repository's list was last read, by connection and path.
    listed_at: HashMap<String, f64>,
    /// What the last round of reading each repository cost, in requests.
    costed: HashMap<String, f64>,
    /// Repositories whose first list was read: what was open then is a baseline, not news.
    baselined: HashSet<String>,
    /// Where a repository, or a whole connection, is left alone until: a host that asked to wait, or failed.
    left_until: HashMap<String, f64>,
    checked_at: HashMap<String, f64>,
    /// Heads whose checks were read and were none, and since when.
    empty_since: HashMap<String, (String, f64)>,
    /// Which project's repositories go first in a turn, so a project that spends the fifth doesn't always take it.
    turn: usize,
    news_at: HashMap<String, f64>,
    repositories: HashMap<String, (f64, Repository)>,
    places: HashMap<String, (f64, Vec<Place>)>,
}

/// Why a repository's round stopped.
#[derive(Debug, thiserror::Error)]
enum Failed {
    #[error(transparent)]
    Host(#[from] ConnectorFailed),
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error(transparent)]
    Write(#[from] WriteError),
}

/// One repository of one project's, in a turn.
struct Entry {
    project_id: String,
    place: Place,
    waited: Vec<Waited>,
    task_urls: HashSet<String>,
}

impl Entry {
    fn key(&self) -> String {
        format!("{}|{}", self.place.connection_id, self.place.repository())
    }

    /// The errands that wait on something that names this pull request.
    fn errands_for(&self, url: &str, repository: &str, number: i64) -> Vec<String> {
        let names = |one: &&Waited| {
            let mut texts = one.texts.iter();
            texts.any(|text| names_pull(text, url, repository, number))
        };
        let waiting = self.waited.iter().filter(names);
        waiting.map(|one| one.errand_id.clone()).collect()
    }

    fn is_a_tasks(&self, url: &str) -> bool {
        self.task_urls.contains(&url.to_lowercase())
    }
}

/// What a repository may still ask in a turn: its share of what its connection has left.
struct Room {
    started_with: f64,
    fair: f64,
}

/// One followed pull request to read now.
struct Due {
    row: Row,
    errands: Vec<String>,
    awaited: bool,
    rank: Rank,
}

const fn word_of(state: ChangeState) -> &'static str {
    match state {
        ChangeState::Open => "open",
        ChangeState::Merged => "merged",
        ChangeState::Closed => "closed",
    }
}

impl Following {
    pub fn new(parts: Parts) -> Self {
        Self {
            reads: Reads::new(parts.ledger.store().clone()),
            parts,
            seen: Mutex::default(),
        }
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.reads.run(Lane::Background, read).await
    }

    /// One listening turn's share: what is due across every project not archived, the connections' fifths shared among
    /// them all.
    pub async fn tick(&self) -> Result<(), ActError> {
        let mut seen = self.seen.lock().await;
        let seen = &mut *seen;
        let now = self.parts.clock.now_millis() as f64;
        let mut entries = Vec::new();
        for project_id in self.read(followed::projects).await? {
            let places = self.places_for(seen, &project_id, now).await?;
            if places.is_empty() {
                continue;
            }
            let project = project_id.clone();
            let known = move |connection: &Connection| {
                Ok((
                    waited_on(connection, &project)?,
                    task_urls(connection, &project)?,
                ))
            };
            let (waited, urls) = self.read(known).await?;
            entries.extend(places.into_iter().map(|place| Entry {
                project_id: project_id.clone(),
                place,
                waited: waited.clone(),
                task_urls: urls.iter().cloned().collect(),
            }));
        }
        // A connection's fifth is one, whichever projects' repositories it is spent on.
        let mut shared: HashMap<String, usize> = HashMap::new();
        for entry in &entries {
            *shared.entry(entry.place.connection_id.clone()).or_default() += 1;
        }
        if !entries.is_empty() {
            let first = seen.turn % entries.len();
            seen.turn += 1;
            entries.rotate_left(first);
        }
        let mut left = shared.clone();
        for entry in &entries {
            let on = &entry.place.connection_id;
            let sharing = shared.get(on).copied().unwrap_or(1);
            let still = left.get(on).copied().unwrap_or(1);
            if let Err(failed) = self.round(seen, entry, sharing, still, now).await {
                self.leave(seen, entry, &failed, now);
            }
            left.insert(on.clone(), still.saturating_sub(1));
        }
        // What isn't open any more is forgotten here.
        if seen.listed_at.len() > 1000 {
            seen.listed_at.clear();
        }
        Ok(())
    }

    /// A repository, or its whole connection where its host said when to come back, is left alone a while.
    fn leave(&self, seen: &mut Seen, entry: &Entry, failed: &Failed, now: f64) {
        let retry_at = match failed {
            Failed::Host(failed) if failed.reason == Reason::RateLimited => {
                failed.retry_at.as_deref()
            }
            _ => None,
        };
        let (left, until) = match retry_at {
            // A time that can't be read holds nothing back.
            Some(at) => (
                entry.place.connection_id.clone(),
                date_parse(at).map_or(0.0, |at| at as f64),
            ),
            None => (entry.key(), now + self.parts.every * 4.0),
        };
        seen.left_until.insert(left, until);
        let expected =
            matches!(failed, Failed::Host(failed) if failed.reason != Reason::InvalidResponse);
        if !expected {
            tracing::warn!(error = %failed, "Could not follow a repository’s pull requests");
        }
    }

    async fn places_for(
        &self,
        seen: &mut Seen,
        project_id: &str,
        now: f64,
    ) -> Result<Vec<Place>, ReadError> {
        if let Some((at, places)) = seen.places.get(project_id)
            && now - at < PLACES_KEPT
        {
            return Ok(places.clone());
        }
        let Parts {
            connections,
            git,
            instance,
            ..
        } = &self.parts;
        let device = &instance.device_id;
        let found = places_of(&self.reads, connections, git, device, project_id).await?;
        let places: Vec<Place> = found.places.into_iter().flatten().collect();
        let kept = (now, places.clone());
        seen.places.insert(project_id.to_owned(), kept);
        Ok(places)
    }

    /// Runs a read of a host and notes what it cost: what the host counted where it can say, else one request.
    async fn measured<T>(
        &self,
        seen: &mut Seen,
        place: &Place,
        now: f64,
        read: impl Future<Output = Result<T, ConnectorFailed>>,
    ) -> Result<T, ConnectorFailed> {
        let counted = || place.host.allowance().map(|said| said.counted);
        let before = counted();
        let given = read.await;
        let cost = match (before, counted()) {
            (Some(before), Some(after)) => after as f64 - before as f64,
            _ => 1.0,
        };
        seen.spending.spend(&place.connection_id, cost, now);
        given
    }

    async fn repository_of(
        &self,
        seen: &mut Seen,
        entry: &Entry,
        now: f64,
    ) -> Result<Repository, ConnectorFailed> {
        let key = entry.key();
        if let Some((at, repository)) = seen.repositories.get(&key)
            && now - at < REPOSITORY_KEPT
        {
            return Ok(repository.clone());
        }
        let place = &entry.place;
        let asked = place.host.repository(&place.path);
        let repository = self.measured(seen, place, now, asked).await?;
        seen.repositories.insert(key, (now, repository.clone()));
        Ok(repository)
    }

    /// A row changed, its news and its errands with it.
    async fn update(
        &self,
        seen: &mut Seen,
        row: &Row,
        set: Set,
        place: &Place,
        said: Option<News>,
        errands: &[String],
    ) -> Result<(), WriteError> {
        let (row_id, news) = (row.id.clone(), said.is_some());
        let (row, errands) = (row.clone(), errands.to_vec());
        let (named, system) = (Named::at(place), self.parts.instance.system_id.clone());
        let written = self.parts.ledger.write(None, move |writing| {
            followed::update(writing, &row, set, named, said.as_ref(), &errands, &system)
        });
        written.await?;
        if news {
            let at = self.parts.clock.now_millis() as f64;
            seen.news_at.insert(row_id, at);
        }
        Ok(())
    }

    /// A row's columns changed, and nothing said of it.
    async fn keep(&self, row: &Row, set: Set) -> Result<(), WriteError> {
        let id = row.id.clone();
        let written = self
            .parts
            .ledger
            .write(None, move |writing| writing.change(&id, &set).map(drop));
        written.await
    }

    /// One followed pull request read again: where it stands now, and its checks at its head.
    async fn read_one(
        &self,
        seen: &mut Seen,
        due: &Due,
        place: &Place,
        repository: &Repository,
        now: f64,
    ) -> Result<(), Failed> {
        let mut current = due.row.clone();
        if due.awaited {
            // Read as a task's own: its state and head, not what the list said minutes ago.
            let asked = place
                .host
                .change(repository, Num(current.number as f64), false);
            let change = self.measured(seen, place, now, asked).await?;
            let state = word_of(change.state);
            let (moved, ended) = (change.head_sha != current.head_sha, state != current.state);
            if moved || ended {
                let mut set = set!("followed_pulls";);
                if moved {
                    set = set.with("head_sha", change.head_sha.clone());
                }
                if ended {
                    set = set.with("state", state.to_owned());
                }
                let news = ended.then(|| News::ended(state));
                let errands = if ended { due.errands.as_slice() } else { &[] };
                (self.update(seen, &current, set, place, news, errands)).await?;
                current.head_sha = change.head_sha;
                current.state = state.to_owned();
            }
            if current.state != "open" {
                return Ok(());
            }
        }
        let Some(sha) = current.head_sha.clone() else {
            return Ok(());
        };
        let asked = place.host.checks(repository, &sha, false);
        let ran = match self.measured(seen, place, now, asked).await {
            // Checks it can't read are not news.
            Err(failed) if matches!(failed.reason, Reason::Forbidden | Reason::NotFound) => {
                Vec::new()
            }
            ran => ran?,
        };
        seen.checked_at.insert(current.id.clone(), now);
        let reading = iso_of_millis(now as i64);
        let read_at = || set!("followed_pulls"; "checks_read_at" => reading.clone());
        let sum = checks_of(&sha, &ran).outcome;
        let outcome = match sum {
            Sum::None => {
                let empty = seen.empty_since.entry(current.id.clone());
                let empty = empty.or_insert_with(|| (sha.clone(), now));
                if empty.0 != sha {
                    *empty = (sha.clone(), now);
                }
                // The head is read, and there is nothing: what stood for the head before it isn't this one's, and a late
                // start is a first result.
                let set = set!("followed_pulls";
                    "checks_sha" => sha,
                    "checks_outcome" => None::<String>,
                    "failed_at" => None::<String>,
                    "baseline" => 0,
                    "checks_read_at" => reading,
                );
                return Ok(self.keep(&current, set).await?);
            }
            Sum::Running => Outcome::Running,
            Sum::Passed => Outcome::Passed,
            Sum::Failed => Outcome::Failed,
        };
        seen.empty_since.remove(&current.id);
        let known = current.checks_sha.as_deref() == Some(sha.as_str());
        if known && current.checks_outcome == Some(outcome) {
            return Ok(self.keep(&current, read_at()).await?);
        }
        let set = read_at()
            .with("checks_sha", sha.clone())
            .with("checks_outcome", outcome.as_str().to_owned());
        if outcome == Outcome::Running {
            // Kept as running: whatever ends it next is a result, even the one the head had before.
            return Ok((self.update(seen, &current, set, place, None, &[])).await?);
        }
        // Open before Althar looked, its first checks are where it begins, not news; an errand that waits on it is told all
        // the same.
        let silent = current.baseline && current.checks_outcome.is_none();
        let failed_at = (outcome == Outcome::Failed).then_some(reading);
        let set = set
            .with("checks_revision", current.checks_revision + 1)
            .with("baseline", 0)
            .with("failed_at", failed_at);
        let news = (!silent).then_some(News::Checks { outcome, sha });
        Ok((self.update(seen, &current, set, place, news, &due.errands)).await?)
    }

    /// A pull request that began, kept: with its news and the errands that wait on it, unless it was open before Althar
    /// first looked.
    async fn began(
        &self,
        seen: &mut Seen,
        entry: &Entry,
        one: &ListedChange,
        from_fork: bool,
        first: bool,
    ) -> Result<(), WriteError> {
        let (place, change) = (&entry.place, &one.change);
        let number = change.number.0 as i64;
        let row = Row {
            id: String::new(),
            project_id: entry.project_id.clone(),
            repository: place.repository(),
            number,
            url: change.url.clone(),
            state: "open".to_owned(),
            head_sha: change.head_sha.clone(),
            from_fork,
            baseline: first,
            checks_sha: None,
            checks_outcome: None,
            checks_revision: 0,
            failed_at: None,
        };
        let errands = entry.errands_for(&row.url, &row.repository, number);
        let (connection_id, product) = (place.connection_id.clone(), place.host.product());
        let (named, system) = (Named::at(place), self.parts.instance.system_id.clone());
        let written = self.parts.ledger.write(None, move |writing| {
            let mut row = row;
            row.id = writing.id_as("fpull")?;
            let at = writing.timestamp()?;
            writing.insert(&set!("followed_pulls";
                "id" => row.id.clone(),
                "project_id" => row.project_id.clone(),
                "connection_id" => connection_id,
                "product" => product.as_str().to_owned(),
                "repository" => row.repository.clone(),
                "number" => row.number,
                "url" => row.url.clone(),
                "state" => row.state.clone(),
                "head_sha" => row.head_sha.clone(),
                "from_fork" => i64::from(row.from_fork),
                "baseline" => i64::from(row.baseline),
                "created_at" => at.clone(),
                "updated_at" => at,
            ))?;
            if !first {
                let set = set!("followed_pulls";);
                let opened = Some(&News::Opened);
                followed::update(writing, &row, set, named, opened, &errands, &system)?;
            }
            Ok::<_, WriteError>(row.id)
        });
        let id = written.await?;
        if !first {
            let at = self.parts.clock.now_millis() as f64;
            seen.news_at.insert(id, at);
        }
        Ok(())
    }

    /// A repository's open list read: pull requests that began, and ones that stopped being open, found.
    async fn list(
        &self,
        seen: &mut Seen,
        entry: &Entry,
        repository: &Repository,
        room: &Room,
        now: f64,
    ) -> Result<(), Failed> {
        let place = &entry.place;
        let query = ChangeQuery {
            state: ListedState::Open,
            author: None,
            text: None,
            review_requested: None,
            draft: None,
            updated_until: None,
            limit: OPEN_LISTED,
        };
        let listed = match place.host.open_changes(repository) {
            Some(asked) => self.measured(seen, place, now, asked).await?,
            None => {
                let asked = place.host.list_changes(repository, &query);
                self.measured(seen, place, now, asked).await?.changes
            }
        };
        let known = self.followed(entry, Which::All).await?;
        let first = !seen.baselined.contains(&entry.key()) && known.is_empty();
        for one in &listed {
            let change = &one.change;
            if change.state != ChangeState::Open || entry.is_a_tasks(&change.url) {
                continue;
            }
            let from_fork =
                one.fork_owner.is_some() || matches!(change.head_repository, Some(Some(_)));
            let number = change.number.0 as i64;
            let Some(row) = known.iter().find(|row| row.number == number) else {
                self.began(seen, entry, one, from_fork, first).await?;
                continue;
            };
            let mut set = set!("followed_pulls";);
            if row.state != "open" {
                set = set.with("state", "open".to_owned());
            }
            if row.head_sha != change.head_sha {
                set = set.with("head_sha", change.head_sha.clone());
            }
            if row.from_fork != from_fork {
                set = set.with("from_fork", i64::from(from_fork));
            }
            if !set.is_empty() {
                self.update(seen, row, set, place, None, &[]).await?;
            }
        }
        seen.baselined.insert(entry.key());
        // Open as last seen, and not on the list: merged or closed since, and the list is whole to tell it.
        if listed.len() >= OPEN_LISTED {
            return Ok(());
        }
        let there: HashSet<i64> = (listed.iter())
            .map(|one| one.change.number.0 as i64)
            .collect();
        for row in &known {
            if row.state != "open" || there.contains(&row.number) {
                continue;
            }
            // Out of room, the rest wait for the next list: they are still open as last seen, and still missing from it.
            if !has_room(seen, place, room, false, now) {
                break;
            }
            let asked = place.host.change(repository, Num(row.number as f64), false);
            let change = self.measured(seen, place, now, asked).await?;
            if change.state == ChangeState::Open {
                continue;
            }
            let state = word_of(change.state);
            let set = set!("followed_pulls"; "state" => state.to_owned());
            let errands = entry.errands_for(&row.url, &row.repository, row.number);
            let news = Some(News::ended(state));
            self.update(seen, row, set, place, news, &errands).await?;
        }
        Ok(())
    }

    async fn followed(&self, entry: &Entry, which: Which) -> Result<Vec<Row>, ReadError> {
        let (project, on) = (entry.project_id.clone(), entry.place.connection_id.clone());
        let repository = entry.place.repository();
        self.read(move |connection| followed(connection, &project, &on, &repository, which))
            .await
    }

    /// Everything due for one repository now.
    async fn round(
        &self,
        seen: &mut Seen,
        entry: &Entry,
        shared: usize,
        left: usize,
        now: f64,
    ) -> Result<(), Failed> {
        let (place, key) = (&entry.place, entry.key());
        let on = place.connection_id.as_str();
        let is_left = |kept: &str| seen.left_until.get(kept).is_some_and(|until| *until > now);
        if is_left(on) || is_left(&key) || !overall(seen, place, now) {
            return Ok(());
        }
        // The room left is shared out among the repositories of the connection still to be read this turn, so none takes it
        // all (one an errand waits on may take what the cap leaves).
        let product = place.host.product();
        let allowance = || -> Option<Allowance> { place.host.allowance() };
        let remains = (seen.spending).room(on, product, allowance().as_ref(), now);
        let room = Room {
            started_with: seen.spending.spent_in(on, now),
            fair: (remains / (left as f64).max(1.0)).ceil().max(1.0),
        };
        let repository = self.repository_of(seen, entry, now).await?;
        let every = list_every(Pace {
            product,
            allowance: allowance().as_ref(),
            cost: seen.costed.get(&key).copied().unwrap_or(1.0),
            shared,
            now,
        });
        let listed_at = seen.listed_at.get(&key).copied();
        if listed_at.is_none_or(|at| elapsed(at, now, every)) {
            seen.listed_at.insert(key.clone(), now);
            self.list(seen, entry, &repository, &room, now).await?;
        }
        // One an errand waits on first, then the ones whose head moved or whose checks run, then the failed ones' rerun.
        let mut due = Vec::new();
        for row in self.followed(entry, Which::Open).await? {
            if entry.is_a_tasks(&row.url) {
                continue;
            }
            let errands = entry.errands_for(&row.url, &row.repository, row.number);
            let awaited = !errands.is_empty();
            let polled_at = seen.checked_at.get(&row.id).copied();
            let news_at = *seen.news_at.entry(row.id.clone()).or_insert(now);
            let awaited_due = awaited.then(|| {
                listen_due(&Listened {
                    now,
                    polled_at,
                    news_at,
                    every: self.parts.every,
                })
            });
            let empty = seen.empty_since.get(&row.id);
            let empty = empty.filter(|(sha, _)| Some(sha) == row.head_sha.as_ref());
            let rank = due_rank(&Stands {
                head_sha: row.head_sha.as_deref(),
                checks_sha: row.checks_sha.as_deref(),
                checks_outcome: row.checks_outcome.map(Outcome::as_str),
                failed_at: row.failed_at.as_deref(),
                awaited_due,
                now,
                polled_at,
                every,
                ease: easing(allowance().as_ref(), now),
                empty_since: empty.map(|(_, at)| *at),
            });
            due.extend(rank.map(|rank| Due {
                row,
                errands,
                awaited,
                rank,
            }));
        }
        due.sort_by_key(|one| one.rank);
        for one in &due {
            let urgent = one.rank == Rank::Awaited;
            if !has_room(seen, place, &room, urgent, now) {
                break;
            }
            self.read_one(seen, one, place, &repository, now).await?;
        }
        let cost = seen.spending.spent_in(on, now) - room.started_with;
        seen.costed.insert(key, cost.max(1.0));
        Ok(())
    }
}

/// Whether the connection's fifth has anything left.
fn overall(seen: &mut Seen, place: &Place, now: f64) -> bool {
    let allowance = place.host.allowance();
    let (on, product) = (&place.connection_id, place.host.product());
    let room = seen.spending.room(on, product, allowance.as_ref(), now);
    easing(allowance.as_ref(), now).is_finite() && room > 0.0
}

/// Whether a repository may still ask this turn: within its share, or, where an errand waits on it, whatever is left.
fn has_room(seen: &mut Seen, place: &Place, room: &Room, urgent: bool, now: f64) -> bool {
    let spent = seen.spending.spent_in(&place.connection_id, now) - room.started_with;
    overall(seen, place, now) && (urgent || spent < room.fair)
}

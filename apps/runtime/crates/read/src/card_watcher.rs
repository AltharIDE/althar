//! The board keeps up (packages/runtime/src/read/queries/cardWatcher.ts): as a change of a task is recorded, its card is
//! worked out again, git asked, with the calls it waits on, and where that came out different from the last time the feed
//! said `card` changes once, so a window reads its boards, the home and the coordinator's cards again on that alone. A card
//! that came out different is written for the board's reads (`board_card_views`) in the transaction that says so.
//!
//! It also looks again at what a read showed as it was before anything of it was looked at here, or otherwise than it last
//! had it ([`crate::looked`]), and at what time alone moves, as a wait that is over: said only where it came out otherwise
//! than was shown.
//!
//! Its reads are the store's readers', woken once what the ledger wrote is committed. A card whose read fails is tried
//! again in a while, and how far the cards are written (`board_cards_as_of`) stays before what moved it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use althar_domain::AggregateType;
use althar_kit::background::{Background, Closed, Queue, Scope};
use althar_kit::clock::SharedClock;
use althar_record::{Cause, Change, Ledger, WriteError, Writing, sql};
use althar_rt_store::{Lane, ReadError};
use futures_util::{StreamExt, stream};
use rusqlite::Connection;
use serde_json::Value;

use crate::calls::{CallRow, call_rows};
use crate::cards::Cards;
use crate::json::parse;
use crate::looked::{Look, Views};
use crate::moved::{Moving, cards_as_of, moving, others_moved, tasks_moved};
use crate::objects::waiting;
use crate::{Queries, feed};

/// How long changes are gathered before the cards they moved are worked out again: a burst works each out once.
const GATHER: Duration = Duration::from_millis(50);
/// How often it is written how far the cards are worked out: behind, it costs only cards worked out again.
const AS_OF_APART: i64 = 5_000;
/// How long a card that couldn't be worked out waits to be tried again, the first time: twice as long each time after.
const FAILED_WAIT: Duration = Duration::from_secs(1);
/// The longest it waits.
const FAILED_WAIT_MOST: Duration = Duration::from_mins(5);
/// How many cards are worked out at once: each may ask git.
const AT_ONCE: usize = 4;
/// How many that no change moved are looked at in a round, so one that did never waits long behind them.
const LOOKED_AT: usize = 8;

/// Why a round didn't come to its end.
#[derive(Debug, thiserror::Error)]
enum RoundError {
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error(transparent)]
    Write(#[from] WriteError),
}

/// A card that couldn't be worked out: passed by until it is tried again, so one that keeps failing holds back no other's.
struct Failing {
    at: i64,
    wait: Duration,
    why: String,
    /// What it was being worked out for.
    due: Why,
}

/// Why a card is worked out, which says when the feed says it.
#[derive(Clone, Debug)]
enum Why {
    /// A change moved it: said, unless it came out as it was last said.
    Moved { project_id: String },
    /// A read showed it, as `looked` has it: said where it is otherwise.
    Shown,
    /// Time, or what other tasks do, may have moved it: said where it came out otherwise than it was written.
    Time,
    /// A preset or its project's rules moved it, or it moved before this runtime opened: no change says so of it, nor does
    /// this, but to a read that showed it otherwise. So too where only the runtime read it ([`Looked::read_unseen`]).
    Quiet,
}

/// A card that came out different, or a project's own calls: what the feed says once.
struct Said {
    /// The task, or the project whose own calls these are.
    id: String,
    project_id: String,
    cause: Option<Cause>,
}

/// What the feed said since a round before.
struct Found {
    to: i64,
    changes: Vec<Moving>,
    /// The tasks it moved, each with its project, and those it moved with nothing said of them.
    tasks: Vec<(String, String)>,
    quiet: Vec<String>,
    /// The projects a change of no task was in, each with its own calls as they are now.
    calls: Vec<(String, String)>,
}

/// A task's card, worked out.
struct Shown {
    project_id: String,
    /// It as its view keeps it, and as it was written before.
    view: String,
    before: Option<String>,
    /// All a window shows of it, by which the next time is told from this one.
    whole: String,
    /// How far the feed was read.
    to: i64,
    until: Option<i64>,
    settled: bool,
    /// It says where it stands among other tasks, which moves with no change of its own.
    among: bool,
}

struct Watcher {
    queries: Queries,
    ledger: Ledger,
    clock: SharedClock,
    /// How far the feed is read for what it moved.
    after: i64,
    /// What was last said of each card, or a read showed of it, and of each project's own calls, by its id: nothing before
    /// this launch said or showed it.
    said: HashMap<String, String>,
    failing: HashMap<String, Failing>,
    /// The cards that moved before this runtime opened and aren't worked out since.
    behind: BTreeSet<String>,
    /// When each card whose wait is running would come out otherwise.
    until: HashMap<String, i64>,
    /// The cards that say where they stand among other tasks.
    among: HashSet<String>,
    /// How many times this launch said a card changed.
    revision: i64,
    /// When it was last written how far every card is worked out, and how far.
    written: Option<(i64, i64)>,
}

/// Starts it, on what the feed says after `after`, woken by `grown`.
pub fn watch_cards(
    background: &Background,
    scope: &Scope,
    queries: Queries,
    ledger: Ledger,
    grown: Queue<()>,
    after: i64,
) {
    queries.reading.looked.watched(after, grown.clone());
    let mut watcher = Watcher {
        clock: queries.reading.clock.clone(),
        queries,
        ledger,
        after,
        said: HashMap::new(),
        failing: HashMap::new(),
        behind: BTreeSet::new(),
        until: HashMap::new(),
        among: HashSet::new(),
        revision: 0,
        written: None,
    };
    background.run("Queries.cards", scope, move |cards| async move {
        cards.claim(&grown);
        match cards.round(watcher.begin()).await {
            Ok(()) if watcher.behind.is_empty() => {}
            Ok(()) => {
                grown.offer(());
            }
            Err(error) => {
                tracing::warn!(error = %error, "Could not read how far the cards are written");
            }
        }
        let mut stalled = FAILED_WAIT;
        loop {
            // Woken by the record growing, a card shown that is to be looked at again, or one's time come.
            let woken = match watcher.due() {
                None => cards.listen(&grown).await,
                Some(at) => cards.take_until(&grown, at).await.map(drop),
            };
            if let Err(Closed) = woken {
                return;
            }
            let round = cards.round(async {
                cards.sleep(GATHER).await;
                watcher.round().await
            });
            match round.await {
                Ok(more) => {
                    stalled = FAILED_WAIT;
                    if more {
                        grown.offer(());
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, "Could not work out the cards that changed: they are tried again in a while");
                    cards.rest(stalled).await;
                    stalled = (stalled * 2).min(FAILED_WAIT_MOST);
                    grown.offer(());
                }
            }
        }
    });
}

impl Watcher {
    /// Where no runtime said how far the cards are written, they stand for all there is: said, so what moves them from now
    /// on is found. Else what moved since is to be worked out.
    async fn begin(&mut self) -> Result<(), RoundError> {
        let after = self.after;
        let read = self.queries.read(Lane::Interactive, move |connection, _| {
            let Some(as_of) = cards_as_of(connection)? else {
                return Ok(None);
            };
            let changes = moving(connection, as_of, after)?;
            let mut behind: BTreeSet<String> =
                tasks_moved(connection, &changes)?.into_keys().collect();
            behind.extend(others_moved(connection, &changes)?.into_keys());
            Ok(Some(behind))
        });
        match read.await? {
            Some(behind) => self.behind = behind,
            None => {
                self.ledger
                    .write(None, move |writing| put_as_of(writing, after))
                    .await?;
            }
        }
        Ok(())
    }

    /// When the first card that failed is tried again, or one's time comes.
    fn due(&self) -> Option<i64> {
        let failing = self.failing.values().map(|failing| failing.at);
        failing.chain(self.until.values().copied()).min()
    }

    /// The cards to work out now, each with why, the strongest reason of several; and whether more are left.
    fn work(&mut self, found: &Found, now: i64) -> (Vec<(String, Why)>, bool) {
        let mut work: BTreeMap<String, Why> = BTreeMap::new();
        for (id, project_id) in &found.tasks {
            let why = Why::Moved {
                project_id: project_id.clone(),
            };
            work.insert(id.clone(), why);
        }
        for (id, failing) in &self.failing {
            if failing.at <= now {
                work.entry(id.clone())
                    .or_insert_with(|| failing.due.clone());
            }
        }
        let looked = self.queries.reading.looked.clone();
        let (shown, mut more) = looked.to_look_at(LOOKED_AT);
        for id in shown {
            let unseen = looked.shown_of(&id).is_empty();
            work.entry(id)
                .or_insert(if unseen { Why::Quiet } else { Why::Shown });
        }
        let timed = self
            .until
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(id, _)| id.clone());
        let among = self
            .among
            .iter()
            .filter(|_| !found.changes.is_empty())
            .cloned();
        for id in timed.chain(among) {
            work.entry(id).or_insert(Why::Time);
        }
        for id in &found.quiet {
            work.entry(id.clone()).or_insert(Why::Quiet);
        }
        for id in self.behind.iter().take(LOOKED_AT) {
            work.entry(id.clone()).or_insert(Why::Quiet);
        }
        more |= self.behind.len() > LOOKED_AT;
        // One that failed waits its time, whatever else asks for it; what moved it meanwhile is kept.
        for (id, failing) in &mut self.failing {
            if failing.at > now
                && let Some(why @ Why::Moved { .. }) = work.remove(id)
            {
                failing.due = why;
            }
        }
        (work.into_iter().collect(), more)
    }

    /// Whether more is left to look at.
    async fn round(&mut self) -> Result<bool, RoundError> {
        let now = self.clock.now_millis();
        let after = self.after;
        let found = self
            .queries
            .read(Lane::Interactive, move |connection, _| {
                found(connection, after)
            })
            .await?;
        let (work, more) = self.work(&found, now);
        // What reads showed of each, before it is worked out: what one shows meanwhile is for the next round.
        let looked = self.queries.reading.looked.clone();
        let read: HashMap<String, Views> = (work.iter())
            .map(|(id, _)| (id.clone(), looked.shown_of(id)))
            .collect();
        let shown: Vec<_> = stream::iter(work.into_iter().map(|(id, why)| {
            let queries = self.queries.clone();
            async move {
                let lane = match why {
                    Why::Moved { .. } => Lane::Interactive,
                    _ => Lane::Background,
                };
                let task = id.clone();
                let shown = queries.read_cards(lane, move |connection, reading| {
                    card_shown(connection, &Cards::new(connection, reading)?, &task)
                });
                (id, why, shown.await)
            }
        }))
        .buffered(AT_ONCE)
        .collect()
        .await;

        let mut views: Vec<(String, String)> = Vec::new();
        let mut said: Vec<Said> = Vec::new();
        let mut whole: Vec<(String, Option<String>)> = Vec::new();
        let mut out: Vec<(String, Option<Shown>)> = Vec::new();
        let mut failed: Vec<(String, Why, ReadError)> = Vec::new();
        for (id, why, shown) in shown {
            let shown = match shown {
                Ok(shown) => shown,
                Err(error) => {
                    failed.push((id, why, error));
                    continue;
                }
            };
            let last = self.said.get(&id);
            let as_shown = matches!(why, Why::Shown);
            // A window that read it otherwise is told, whatever it is worked out for.
            let otherwise = |shown: &Shown| {
                read[&id]
                    .iter()
                    .any(|(before, _)| !same(before, &shown.view))
            };
            let is_said = shown.as_ref().is_some_and(otherwise)
                || match (&why, &shown) {
                    (Why::Moved { .. }, Some(shown)) => last != Some(&shown.whole),
                    (Why::Moved { .. }, None) => true,
                    (Why::Time, Some(shown)) => shown.before.as_ref() != Some(&shown.view),
                    (Why::Shown | Why::Quiet, _) | (_, None) => false,
                };
            if is_said {
                let project_id = match (&shown, why) {
                    (Some(shown), _) => shown.project_id.clone(),
                    (None, Why::Moved { project_id }) => project_id,
                    (None, _) => continue,
                };
                let of = |change: &Moving| change.task_id.as_ref() == Some(&id);
                said.push(Said {
                    id: id.clone(),
                    project_id,
                    cause: caused(&found.changes, of),
                });
                whole.push((id.clone(), shown.as_ref().map(|shown| shown.whole.clone())));
            } else if let (Some(shown), None) = (&shown, last)
                && as_shown
                && shown.to == found.to
            {
                // A read showed it just so, and nothing was recorded meanwhile: a change that leaves it so is no news.
                whole.push((id.clone(), Some(shown.whole.clone())));
            }
            if let Some(shown) = &shown
                && shown.before.as_ref() != Some(&shown.view)
            {
                views.push((id.clone(), shown.view.clone()));
            }
            out.push((id, shown));
        }
        // And each project a change of no task was in, whose own calls it may have moved. Not yet worked out since Althar
        // started, they are said changed: a window may hold calls read before, which a change now may have answered.
        for (project_id, calls) in &found.calls {
            if self.said.get(project_id) == Some(calls) {
                continue;
            }
            let own = |change: &Moving| {
                change.task_id.is_none() && change.project_id.as_ref() == Some(project_id)
            };
            said.push(Said {
                id: project_id.clone(),
                project_id: project_id.clone(),
                cause: caused(&found.changes, own),
            });
            whole.push((project_id.clone(), Some(calls.clone())));
        }
        self.came_out(&out, now);
        for (id, why, error) in failed {
            self.failed(id, why, &error, now);
        }
        // Every card moved so far is written: said now and then.
        let further = self
            .written
            .is_none_or(|(at, before)| now - at >= AS_OF_APART && found.to > before);
        let all = self.behind.is_empty() && self.failing.is_empty();
        let as_of = (further && all).then_some(found.to);
        let told: HashSet<String> = said.iter().map(|said| said.id.clone()).collect();
        self.write(views, said, as_of).await?;
        if let Some(to) = as_of {
            self.written = Some((now, to));
        }
        for (id, whole) in whole {
            match whole {
                Some(whole) => self.said.insert(id, whole),
                None => self.said.remove(&id),
            };
        }
        for (id, shown) in &out {
            let shown = shown.as_ref();
            let look = Look {
                view: shown.map(|shown| shown.view.as_str()),
                held_to: &read[id],
                to: shown.map_or(found.to, |shown| shown.to),
                now,
                said: told.contains(id),
                settled: shown.is_some_and(|shown| shown.settled),
                turns_at: shown
                    .filter(|shown| !shown.among)
                    .and_then(|shown| shown.until),
            };
            looked.worked_out(id, look);
        }
        self.after = found.to;
        Ok(more)
    }

    /// What is known of the cards that came out: they fail no more, aren't behind, and when time moves each next.
    fn came_out(&mut self, out: &[(String, Option<Shown>)], now: i64) {
        for (id, shown) in out {
            self.failing.remove(id);
            self.behind.remove(id);
            match shown.as_ref().and_then(|shown| shown.until) {
                // Never at once again: what time moves is over by then.
                Some(until) => self.until.insert(id.clone(), until.max(now + 1)),
                None => self.until.remove(id),
            };
            if shown.as_ref().is_some_and(|shown| shown.among) {
                self.among.insert(id.clone());
            } else {
                self.among.remove(id);
            }
        }
    }

    /// Writes what came out and says what the feed is to say, in one transaction.
    async fn write(
        &mut self,
        views: Vec<(String, String)>,
        said: Vec<Said>,
        as_of: Option<i64>,
    ) -> Result<(), RoundError> {
        if views.is_empty() && said.is_empty() && as_of.is_none() {
            return Ok(());
        }
        let first = self.revision;
        self.revision += said.len() as i64;
        self.ledger
            .write(None, move |writing| {
                for (task_id, view) in &views {
                    put_view(writing, task_id, view)?;
                }
                for (at, said) in said.iter().enumerate() {
                    let change = Change {
                        project_id: Some(&said.project_id),
                        aggregate_type: AggregateType::Card,
                        aggregate_id: &said.id,
                        revision: first + at as i64 + 1,
                    };
                    writing.notify_as(&change, said.cause.as_ref())?;
                }
                if let Some(to) = as_of {
                    put_as_of(writing, to)?;
                }
                Ok::<_, WriteError>(())
            })
            .await?;
        Ok(())
    }

    /// Why is said in the log once, and again only where it fails otherwise.
    fn failed(&mut self, id: String, due: Why, error: &ReadError, now: i64) {
        let why = error.to_string();
        let before = self.failing.remove(&id);
        if before.as_ref().is_none_or(|before| before.why != why) {
            tracing::warn!(task = %id, error = %why, "Could not work out a task’s card: it is tried again in a while");
        }
        let wait = before.map_or(FAILED_WAIT, |before| {
            (before.wait * 2).min(FAILED_WAIT_MOST)
        });
        let at = now + i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
        self.until.remove(&id);
        self.failing.insert(id, Failing { at, wait, why, due });
    }
}

/// What the feed said after a place in it.
fn found(connection: &Connection, after: i64) -> Result<Found, ReadError> {
    let to = feed::cursor(connection)?;
    let changes = moving(connection, after, to)?;
    let tasks = tasks_moved(connection, &changes)?;
    let tasks = tasks
        .into_iter()
        .map(|(id, (project_id, _))| (id, project_id))
        .collect();
    let quiet = others_moved(connection, &changes)?.into_keys().collect();
    let projects: BTreeSet<&String> = (changes.iter())
        .filter(|change| change.task_id.is_none())
        .filter_map(|change| change.project_id.as_ref())
        .collect();
    let mut calls = Vec::with_capacity(projects.len());
    for project_id in projects {
        let own = waiting(&call_rows(connection, Some(project_id))?, None);
        calls.push((project_id.clone(), shown_as_text(&own)?));
    }
    Ok(Found {
        to,
        changes,
        tasks,
        quiet,
        calls,
    })
}

/// Whether two views say the same, whatever order their keys are in.
fn same(a: &str, b: &str) -> bool {
    a == b || parse(a) == parse(b)
}

/// A task's card, by its project, as its view keeps it and with its calls; none where the task is gone.
fn card_shown(
    connection: &Connection,
    cards: &Cards<'_>,
    task_id: &str,
) -> Result<Option<Shown>, ReadError> {
    let Some((project_id, row)) = cards.row(task_id)? else {
        return Ok(None);
    };
    let Some(out) = cards.work_out(&row, true)? else {
        return Ok(None);
    };
    let card = &out.card;
    let among = out.is_among();
    let settled = card.get("phase").is_some_and(|phase| phase == "settled");
    let calls: Vec<CallRow> = call_rows(connection, Some(&project_id))?;
    let its = shown_as_text(&waiting(&calls, Some(task_id)))?;
    // Written by the TypeScript, the same card has its keys in another order: it stays as it is written.
    let view = Value::Array(vec![out.card]).to_string();
    let view = match &row.view {
        Some(before) if same(before, &view) => before.clone(),
        _ => view,
    };
    Ok(Some(Shown {
        project_id,
        whole: format!("{view}\n{its}"),
        view,
        before: row.view,
        to: feed::cursor(connection)?,
        until: out.until,
        settled,
        among,
    }))
}

/// A card said changed is named as caused by the last command that moved it in this round's part of the feed, where one
/// did: the person's press, which their client lets go of on it. Else Althar's own, as the watcher's work is.
fn caused(changes: &[Moving], of: impl Fn(&Moving) -> bool) -> Option<Cause> {
    let last = changes
        .iter()
        .rev()
        .filter(|change| of(change))
        .find_map(|change| change.cause.clone());
    last.map(|(actor_id, command_id)| Cause {
        actor_id,
        command_id: Some(command_id),
    })
}

fn shown_as_text(calls: &[althar_wire::generated::HeardBoardCall]) -> Result<String, ReadError> {
    serde_json::to_string(calls).map_err(|error| ReadError::unreadable("the calls", error))
}

/// Writes a task's card for the board's reads, where it is another (`putProjection`).
fn put_view(writing: &Writing<'_>, task_id: &str, view: &str) -> Result<(), WriteError> {
    writing.run(
        sql!(
            "INSERT INTO board_card_views (task_id, view)
    SELECT id, ?2 FROM tasks WHERE id = ?1
    ON CONFLICT (task_id) DO UPDATE SET view = excluded.view WHERE board_card_views.view != excluded.view"
        ),
        (task_id, view),
    )?;
    Ok(())
}

/// Writes how far the record had been read for every card as it is written (`putCardsAsOf`).
fn put_as_of(writing: &Writing<'_>, cursor: i64) -> Result<(), WriteError> {
    writing.run(
        sql!("INSERT INTO board_cards_as_of (one, cursor) VALUES (1, ?1) ON CONFLICT (one) DO UPDATE SET cursor = excluded.cursor"),
        [cursor],
    )?;
    Ok(())
}

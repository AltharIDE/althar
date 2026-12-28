//! The board keeps up (packages/runtime/src/read/queries/cardWatcher.ts): as a change of a task is recorded, its card is
//! brought up to it, with the calls it waits on, and where that came out different from the last time the feed said
//! `card` changes once, so a window reads its boards, the home and the coordinator's cards again on that alone. A card
//! that came out different is written for the board's reads (`board_card_views`) in the transaction that says so.
//!
//! Its reads are the store's readers', woken once what the ledger wrote is committed. A card that can't be worked out here
//! yet ([`ReadError::Owed`]) fails as one whose read fails does: nothing is said of it, it is tried again in a while, and
//! how far the cards are written (`board_cards_as_of`) stays before what moved it, so the runtime that can works it out.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use althar_domain::AggregateType;
use althar_kit::background::{Background, Closed, Queue, Scope};
use althar_kit::clock::SharedClock;
use althar_record::{Cause, Change, Ledger, WriteError, Writing, sql};
use althar_rt_store::{Lane, ReadError};
use rusqlite::Connection;

use crate::calls::{CallRow, call_rows};
use crate::cards::Cards;
use crate::moved::{Moving, cards_as_of, moving, tasks_moved};
use crate::objects::waiting;
use crate::{Queries, Reading, feed};

/// How long changes are gathered before the cards they moved are worked out again: a burst works each out once.
const GATHER: Duration = Duration::from_millis(50);
/// How often it is written how far the cards are worked out: behind, it costs only cards worked out again.
const AS_OF_APART: i64 = 5_000;
/// How long a card that couldn't be worked out waits to be tried again, the first time: twice as long each time after.
const FAILED_WAIT: Duration = Duration::from_secs(1);
/// The longest it waits.
const FAILED_WAIT_MOST: Duration = Duration::from_mins(5);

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
    project_id: String,
    at: i64,
    wait: Duration,
    why: String,
}

/// A card that came out different, or a project's own calls: what the feed says once.
#[derive(Clone)]
struct Said {
    /// The task, or the project whose own calls these are.
    id: String,
    project_id: String,
    /// The task's card as its view keeps it; none for a project's, and for a task that is gone.
    view: Option<String>,
    /// All a window shows of it, by which the next time is told from this one; none for a task that is gone.
    whole: Option<String>,
    cause: Option<Cause>,
}

/// What a round read.
struct Read {
    to: i64,
    said: Vec<Said>,
    /// The tasks whose cards came out, and those that didn't, each with its project.
    came_out: Vec<String>,
    failed: Vec<(String, String, ReadError)>,
    /// Every card moved since they were last all written, where they were asked for and each came out.
    standing: Option<Vec<(String, String)>>,
}

struct Watcher {
    queries: Queries,
    ledger: Ledger,
    clock: SharedClock,
    /// How far the feed is read for what it moved.
    after: i64,
    /// What was last said of each card, and of each project's own calls, by its id: nothing before this launch said it.
    said: HashMap<String, String>,
    failing: HashMap<String, Failing>,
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
    let mut watcher = Watcher {
        clock: queries.reading.clock.clone(),
        queries,
        ledger,
        after,
        said: HashMap::new(),
        failing: HashMap::new(),
        revision: 0,
        written: None,
    };
    background.run("Queries.cards", scope, move |cards| async move {
        cards.claim(&grown);
        let first = cards.round(watcher.begin()).await;
        if let Err(error) = first {
            tracing::warn!(error = %error, "Could not say how far the cards are written");
        }
        let mut stalled = FAILED_WAIT;
        loop {
            // Woken by the record growing, or a card that failed being due again.
            let woken = match watcher.due() {
                None => cards.listen(&grown).await,
                Some(due) => cards.take_within(&grown, due).await.map(|_| ()),
            };
            if let Err(Closed) = woken {
                return;
            }
            let round = cards.round(async {
                cards.sleep(GATHER).await;
                watcher.round().await
            });
            match round.await {
                Ok(()) => stalled = FAILED_WAIT,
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
    /// on is found.
    async fn begin(&mut self) -> Result<(), RoundError> {
        let read = self
            .queries
            .read(Lane::Interactive, |connection, _| cards_as_of(connection));
        if read.await?.is_none() {
            let after = self.after;
            self.ledger
                .write(None, move |writing| put_as_of(writing, after))
                .await?;
        }
        Ok(())
    }

    /// How long until the first card that failed is tried again.
    fn due(&self) -> Option<Duration> {
        let first = self.failing.values().map(|failing| failing.at).min()?;
        let left = first.saturating_sub(self.clock.now_millis());
        Some(Duration::from_millis(u64::try_from(left).unwrap_or(0)))
    }

    async fn round(&mut self) -> Result<(), RoundError> {
        let now = self.clock.now_millis();
        let due = (self.failing.iter())
            .filter(|(_, failing)| failing.at <= now)
            .map(|(id, failing)| (id.clone(), failing.project_id.clone()))
            .collect();
        let waiting = (self.failing.iter())
            .filter(|(_, failing)| failing.at > now)
            .map(|(id, _)| id.clone())
            .collect();
        let after = self.after;
        let last = self.said.clone();
        let whole = (self.written).is_none_or(|(at, _)| now - at >= AS_OF_APART);
        let read = self
            .queries
            .read(Lane::Interactive, move |connection, reading| {
                read_round(connection, reading, after, due, &waiting, &last, whole)
            })
            .await?;
        self.say(&read, now).await?;
        for said in read.said {
            match said.whole {
                Some(whole) => self.said.insert(said.id, whole),
                None => self.said.remove(&said.id),
            };
        }
        for id in read.came_out {
            self.failing.remove(&id);
        }
        for (id, project_id, error) in read.failed {
            self.failed(id, project_id, &error, now);
        }
        self.after = read.to;
        Ok(())
    }

    /// Writes what came out different and says it, in one transaction.
    async fn say(&mut self, read: &Read, now: i64) -> Result<(), RoundError> {
        let moved = read.said.clone();
        let to = read.to;
        let further = self.written.is_none_or(|(_, before)| to > before);
        let standing = read.standing.clone().filter(|_| further);
        if moved.is_empty() && standing.is_none() {
            return Ok(());
        }
        let as_of = standing.is_some();
        let first = self.revision;
        self.revision += moved.len() as i64;
        self.ledger
            .write(None, move |writing| {
                for (at, said) in moved.iter().enumerate() {
                    if let Some(view) = &said.view {
                        put_view(writing, &said.id, view)?;
                    }
                    let change = Change {
                        project_id: Some(&said.project_id),
                        aggregate_type: AggregateType::Card,
                        aggregate_id: &said.id,
                        revision: first + at as i64 + 1,
                    };
                    writing.notify_as(&change, said.cause.as_ref())?;
                }
                if let Some(standing) = standing {
                    for (task_id, view) in &standing {
                        put_view(writing, task_id, view)?;
                    }
                    put_as_of(writing, to)?;
                }
                Ok::<_, WriteError>(())
            })
            .await?;
        if as_of {
            self.written = Some((now, to));
        }
        Ok(())
    }

    /// Why is said in the log once, and again only where it fails otherwise.
    fn failed(&mut self, id: String, project_id: String, error: &ReadError, now: i64) {
        let why = error.to_string();
        let before = self.failing.remove(&id);
        if before.as_ref().is_none_or(|before| before.why != why) {
            tracing::warn!(task = %id, error = %why, "Could not work out a task’s card: it is tried again in a while");
        }
        let wait = before.map_or(FAILED_WAIT, |before| {
            (before.wait * 2).min(FAILED_WAIT_MOST)
        });
        let at = now + i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
        let failing = Failing {
            project_id,
            at,
            wait,
            why,
        };
        self.failing.insert(id, failing);
    }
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

fn read_round(
    connection: &Connection,
    reading: &Reading,
    after: i64,
    due: HashMap<String, String>,
    passed_by: &BTreeSet<String>,
    last: &HashMap<String, String>,
    whole: bool,
) -> Result<Read, ReadError> {
    let to = feed::cursor(connection)?;
    let changes = moving(connection, after, to)?;
    let mut tasks = due;
    for (id, (project_id, _)) in tasks_moved(connection, &changes)? {
        if !passed_by.contains(&id) {
            tasks.insert(id, project_id);
        }
    }
    let cards = Cards::new(connection, &reading.instance)?;
    // Each project's calls are read once, however many of its cards are worked out.
    let mut calls: HashMap<String, Vec<CallRow>> = HashMap::new();
    let mut read = Read {
        to,
        said: Vec::new(),
        came_out: Vec::new(),
        failed: Vec::new(),
        standing: None,
    };
    for (id, moved_in) in tasks {
        let shown = card_shown(connection, &cards, &mut calls, &id);
        let (project_id, view, whole) = match shown {
            Err(error) => {
                read.failed.push((id, moved_in, error));
                continue;
            }
            Ok(None) => (moved_in, None, None),
            // Not yet said by this launch, one that stands as it was last said is no news either.
            Ok(Some(shown)) if shown.as_said && !last.contains_key(&id) => {
                read.came_out.push(id);
                continue;
            }
            Ok(Some(shown)) => (shown.project_id, Some(shown.view), Some(shown.whole)),
        };
        read.came_out.push(id.clone());
        if whole.is_some() && last.get(&id) == whole.as_ref() {
            continue;
        }
        let cause = caused(&changes, |change| change.task_id.as_ref() == Some(&id));
        read.said.push(Said {
            id,
            project_id,
            view,
            whole,
            cause,
        });
    }
    // And each project a change of no task was in, whose own calls it may have moved. Not yet worked out since Althar
    // started, they are said changed: a window may hold calls read before, which a change now may have answered.
    let projects: BTreeSet<&String> = (changes.iter())
        .filter(|change| change.task_id.is_none())
        .filter_map(|change| change.project_id.as_ref())
        .collect();
    for project_id in projects {
        let own = waiting(calls_of(connection, &mut calls, project_id)?, None);
        let whole = shown_as_text(&own)?;
        if last.get(project_id) == Some(&whole) {
            continue;
        }
        let own = |change: &Moving| {
            change.task_id.is_none() && change.project_id.as_ref() == Some(project_id)
        };
        read.said.push(Said {
            id: project_id.clone(),
            project_id: project_id.clone(),
            view: None,
            whole: Some(whole),
            cause: caused(&changes, own),
        });
    }
    if whole {
        read.standing = cards.all_moved()?;
    }
    Ok(read)
}

fn calls_of<'c>(
    connection: &Connection,
    calls: &'c mut HashMap<String, Vec<CallRow>>,
    project_id: &str,
) -> Result<&'c [CallRow], ReadError> {
    if !calls.contains_key(project_id) {
        calls.insert(
            project_id.to_owned(),
            call_rows(connection, Some(project_id))?,
        );
    }
    Ok(calls.get(project_id).map_or(&[], Vec::as_slice))
}

/// A task's card, by its project, as its view keeps it and with its calls.
struct Shown {
    project_id: String,
    view: String,
    whole: String,
    /// Whether it is as it was last said, by whichever launch.
    as_said: bool,
}

/// A task's card; none where the task is gone.
fn card_shown(
    connection: &Connection,
    cards: &Cards<'_>,
    calls: &mut HashMap<String, Vec<CallRow>>,
    task_id: &str,
) -> Result<Option<Shown>, ReadError> {
    let Some((project_id, row)) = cards.row(task_id)? else {
        return Ok(None);
    };
    let (view, _) = cards.written(&row)?;
    let its = waiting(calls_of(connection, calls, &project_id)?, Some(task_id));
    let whole = format!("{view}\n{}", shown_as_text(&its)?);
    Ok(Some(Shown {
        project_id,
        as_said: cards.as_said(&row, &view),
        view,
        whole,
    }))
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

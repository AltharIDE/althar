//! The `workspace` area (packages/runtime/src/api/workspace.ts): the workspace as a whole, its status and its change
//! feed (`Watch`, `WatchFrom`, `WatchLive`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use althar_rt_place::launches::wire_of;
use althar_rt_read::feed::{self, LogHead, ThreadChange, wire_log, wire_position};
use althar_rt_read::sent::objects_for;
use althar_rt_store::Lane;
use althar_wire::API_VERSION;
use althar_wire::generated::{
    ErrorCodeSnapshotRequiredWhy, FeedPosition, HeardEvent, HeardEventChanged, HeardEventLaunches,
    HeardEventPlanUsage, HeardEventSnapshotRequired, HeardEventSnapshotRequiredWhy as Why,
    HeardLiveLaneEvent, HeardLiveLaneEventPlanUsage, Launch, ObjectsWanted, PlanUsage, Status,
    StatusPayload, WatchFromPayload, WatchLivePayload, WatchPayload,
};
use althar_wire::server::{Answered, Failure};
use futures_util::{Stream, StreamExt, stream};
use tokio::sync::watch;

use crate::errors::{read_failed, snapshot_required};
use crate::{Asked, Services};

/// How often the change feed is read when nothing says it grew: a fallback, not the way changes arrive.
const FEED_FALLBACK: Duration = Duration::from_secs(1);
/// How many changes are read at once.
const BATCH: i64 = 500;

/// `Status`: which agents are here, their versions and sign-ins, looked at once the window has its first screen.
pub async fn status((services, _, payload): Asked<StatusPayload>) -> Answered<Status> {
    services.after_open.opened().await;
    Ok(Status {
        api_version: (API_VERSION as f64).into(),
        app_version: services.queries.reading.config.app_version.clone(),
        agents: services.agents.status(payload.recheck == Some(true)).await,
        extra: Default::default(),
    })
}

/// Something happening now, beside the record: what is sent of it is whole, and tells all of the thing it is of.
enum Now {
    PlanUsage(PlanUsage),
    Launches(String, Vec<Launch>),
}

/// The plans' usage each time it is told, and what the projects run each time it changes, from now on: each thing as it is
/// as a client takes it, so one that is behind is sent the newest of it alone. No agent runs in this runtime, and no other
/// client is looking, so it is all that happens.
fn happening(services: &Services) -> impl Stream<Item = Vec<Now>> + Send + 'static + use<> {
    let told = services.agents.plan_usage.told();
    let usage = stream::unfold(told, |told| async move {
        let usage = told.take().await.ok()?;
        Some((vec![Now::PlanUsage((*usage).clone())], told))
    });
    let runs = stream::unfold(services.launches.watch(), |mut runs| async move {
        let changed = runs.next().await?.into_iter();
        let changed = changed.map(|(project, runs)| {
            let runs = runs.iter().map(wire_of).collect();
            Now::Launches(project, runs)
        });
        Some((changed.collect(), runs))
    });
    stream::select(usage, runs)
}

/// `WatchLive`: what is happening now, beside the record.
pub fn watch_live(
    (services, _, _): Asked<WatchLivePayload>,
) -> impl Stream<Item = Answered<Vec<HeardLiveLaneEvent>>> + Send + 'static {
    let heard = |now| match now {
        Now::PlanUsage(usage) => HeardLiveLaneEvent::PlanUsage(HeardLiveLaneEventPlanUsage {
            tag: Default::default(),
            usage,
            extra: Default::default(),
        }),
        Now::Launches(project_id, launches) => {
            HeardLiveLaneEvent::Launches(launches_event(project_id, launches))
        }
    };
    happening(&services).map(move |all| Ok(all.into_iter().map(heard).collect()))
}

fn launches_event(project_id: String, launches: Vec<Launch>) -> HeardEventLaunches {
    HeardEventLaunches {
        tag: Default::default(),
        launches,
        project_id,
        extra: Default::default(),
    }
}

/// A watch's changes, with what is happening now beside them unless its client asks for a stream of that alone
/// (`withLive`).
fn with_live(
    live: Option<impl Stream<Item = Vec<Now>> + Send + 'static>,
    changed: impl Stream<Item = Answered<Vec<HeardEvent>>> + Send + 'static,
) -> impl Stream<Item = Answered<Vec<HeardEvent>>> + Send + 'static {
    let Some(live) = live else {
        return changed.boxed();
    };
    let heard = |now| match now {
        Now::PlanUsage(usage) => HeardEvent::PlanUsage(HeardEventPlanUsage {
            tag: Default::default(),
            usage,
            extra: Default::default(),
        }),
        Now::Launches(project_id, launches) => {
            HeardEvent::Launches(launches_event(project_id, launches))
        }
    };
    let live = live.map(move |all| Ok(all.into_iter().map(heard).collect()));
    stream::select(changed, live).boxed()
}

/// `Watch`: every change from now on.
pub fn watch(
    (services, caller, payload): Asked<WatchPayload>,
) -> impl Stream<Item = Answered<Vec<HeardEvent>>> + Send + 'static {
    let grown = services.grown.clone();
    let actor_id = caller.identity.actor_id.clone();
    let begin = {
        let services = services.clone();
        async move {
            let start = services
                .queries
                .read(Lane::Interactive, |connection, _| feed::cursor(connection))
                .await
                .map_err(read_failed("Watch"))?;
            Ok(Begun {
                start,
                sent: HashMap::new(),
                said: Vec::new(),
            })
        }
    };
    let live = (payload.live != Some(false)).then(|| happening(&services));
    with_live(
        live,
        changes(
            services,
            "Watch",
            (actor_id, payload.objects),
            grown,
            begin,
            true,
        ),
    )
}

/// `WatchFrom`: every change after the places the client holds in the workspace's logs.
pub fn watch_from(
    (services, caller, payload): Asked<WatchFromPayload>,
) -> impl Stream<Item = Answered<Vec<HeardEvent>>> + Send + 'static {
    let grown = services.grown.clone();
    let actor_id = caller.identity.actor_id.clone();
    let objects = payload.objects;
    let begin = {
        let services = services.clone();
        async move {
            let positions = payload.positions;
            // Another workspace's places, or another database's of this workspace: none of its logs goes on from them here.
            if positions.workspace_id != services.queries.reading.instance.workspace_id {
                return Err(snapshot_required(ErrorCodeSnapshotRequiredWhy::Elsewhere));
            }
            services
                .queries
                .read(Lane::Interactive, move |connection, reading| {
                    let workspace = &reading.instance.workspace_id;
                    let now = feed::cursor(connection)?;
                    let logs = feed::logs(connection)?;
                    begin_from(workspace, now, &logs, &positions.logs, |log, sequence| {
                        feed::place(connection, log, sequence)
                    })
                })
                .await
                .map_err(read_failed("WatchFrom"))
        }
    };
    let live = (payload.live != Some(false)).then(|| happening(&services));
    with_live(
        live,
        changes(
            services,
            "WatchFrom",
            (actor_id, objects),
            grown,
            begin,
            false,
        ),
    )
}

/// Where a watch starts: the cursor the feed is read after, the last place it sent in each log, and what it says before
/// any change.
#[derive(Debug, PartialEq)]
struct Begun {
    start: i64,
    sent: HashMap<String, i64>,
    said: Vec<HeardEvent>,
}

/// A log to read again, from `position` on, while the others go on: by why.
fn restart(workspace_id: &str, log: &str, why: Why, at: Option<(i64, Option<&str>)>) -> HeardEvent {
    HeardEvent::SnapshotRequired(HeardEventSnapshotRequired {
        tag: Default::default(),
        log: wire_log(workspace_id, log),
        why,
        position: at
            .map(|(sequence, checkpoint)| wire_position(workspace_id, log, sequence, checkpoint)),
        extra: Default::default(),
    })
}

/// Where a watch from a client's places starts in each log the workspace has. A place it holds goes on from there, if it
/// is one of the log's; else the log is read again from where it stands now: the place is ahead of it or of no log here
/// (`elsewhere`), older than the log keeps (`too_old`), or isn't the change it was (`mismatch`). A log it holds no place
/// in is read again (`unheld`) where it has changes, whenever it began, as the client can't know what it holds; one with
/// none yet, or none until after the watch began, a project made meanwhile, comes from its start; an archived project's
/// is only followed. The feed is read from the earliest change any of them goes on after, or from now.
fn begin_from<E>(
    workspace_id: &str,
    now: i64,
    logs: &[LogHead],
    positions: &[FeedPosition],
    place: impl Fn(&str, i64) -> Result<Option<(i64, String)>, E>,
) -> Result<Begun, E> {
    let by_log: HashMap<&str, &LogHead> = logs.iter().map(|log| (log.log.as_str(), log)).collect();
    let mut begun = Begun {
        start: now,
        sent: HashMap::new(),
        said: Vec::new(),
    };
    let mut held = HashSet::new();
    for at in positions {
        let log = if at.log == workspace_id {
            ""
        } else {
            at.log.as_str()
        };
        if !held.insert(log) {
            continue;
        }
        let Some(kept) = by_log.get(log) else {
            begun
                .said
                .push(restart(workspace_id, log, Why::Elsewhere, None));
            continue;
        };
        // Older than the log keeps before it is checked, as a place no longer kept has no change to match.
        let pruned = kept.oldest.is_some_and(|oldest| {
            if at.sequence == 0 {
                oldest > 1
            } else {
                at.sequence < oldest
            }
        });
        let found = if at.sequence == 0 || pruned {
            None
        } else {
            place(log, at.sequence)?
        };
        let matches = if at.sequence == 0 {
            at.checkpoint.is_none()
        } else {
            found.as_ref().map(|(_, checkpoint)| checkpoint) == at.checkpoint.as_ref()
                // A place whose change isn't there and that says no checkpoint isn't a change either.
                && found.is_some()
        };
        let why = if at.sequence > kept.head {
            Some(Why::Elsewhere)
        } else if pruned {
            Some(Why::TooOld)
        } else if !matches {
            Some(Why::Mismatch)
        } else {
            None
        };
        if let Some(why) = why {
            let head = (kept.head, kept.head_checkpoint.as_deref());
            begun.said.push(restart(workspace_id, log, why, Some(head)));
            begun.sent.insert(log.to_owned(), kept.head);
            continue;
        }
        begun.sent.insert(log.to_owned(), at.sequence);
        let after = match (&found, kept.first_cursor) {
            (Some((cursor, _)), _) => *cursor,
            (None, None) => now,
            (None, Some(first)) => first - 1,
        };
        begun.start = begun.start.min(after);
    }
    for kept in logs {
        if held.contains(kept.log.as_str()) {
            continue;
        }
        let from = if kept.archived || kept.head == 0 {
            kept.head
        } else if kept.first_cursor.is_some_and(|first| first > now) {
            // Begun after where the feed stood, it is all in what the feed is read from.
            0
        } else {
            let head = (kept.head, kept.head_checkpoint.as_deref());
            begun
                .said
                .push(restart(workspace_id, &kept.log, Why::Unheld, Some(head)));
            kept.head
        };
        begun.sent.insert(kept.log.clone(), from);
    }
    Ok(begun)
}

/// Where one watch stands in the feed.
struct Following {
    services: Arc<Services>,
    call: &'static str,
    actor_id: String,
    /// The objects it asked for with its changes.
    wanted: Option<Arc<ObjectsWanted>>,
    grown: watch::Receiver<u64>,
    cursor: i64,
    sent: HashMap<String, i64>,
    /// Whether it began from now, so takes a log it hasn't met from wherever it meets it.
    from_now: bool,
    said: VecDeque<Vec<HeardEvent>>,
}

/// Changes from the store's feed, from where `begin` says, each in the log it is on, in the order of the cursor: the
/// window reads again what shows them. In each log, it goes on from the last place it sent, and passes over one at or
/// before it, which the client has, or reads again. A log met after a gap moved under the watch, and is said to
/// (`moved`), from where it is now. One not in `sent` is a project's made since the watch began, from its start. It
/// reads when the feed is said to have grown, and once a second in case it wasn't.
///
/// A client that asks for objects is sent, with the changes, those they moved of what it asked for
/// (`althar_rt_read::sent`); a change that says none is one it reads again what it touched for.
fn changes(
    services: Arc<Services>,
    call: &'static str,
    (actor_id, wanted): (String, Option<ObjectsWanted>),
    grown: watch::Receiver<u64>,
    begin: impl Future<Output = Answered<Begun>> + Send + 'static,
    from_now: bool,
) -> impl Stream<Item = Answered<Vec<HeardEvent>>> + Send + 'static {
    stream::once(async move {
        let begun = match begin.await {
            Ok(begun) => begun,
            Err(failure) => return stream::once(async { Err(failure) }).boxed(),
        };
        let following = Following {
            services,
            call,
            actor_id,
            wanted: wanted.map(Arc::new),
            grown,
            cursor: begun.start,
            sent: begun.sent,
            from_now,
            said: VecDeque::from([begun.said]),
        };
        stream::try_unfold(following, |mut following| async move {
            let events = following.next().await?;
            Ok(Some((events, following)))
        })
        .boxed()
    })
    .flatten()
}

impl Following {
    /// The next events to send: a batch may come to none, where the client has what it read.
    async fn next(&mut self) -> Result<Vec<HeardEvent>, Failure> {
        if let Some(said) = self.said.pop_front() {
            return Ok(said);
        }
        // Marked before it reads, so what lands while it does wakes it.
        self.grown.borrow_and_update();
        let after = self.cursor;
        let batch = self
            .services
            .queries
            .read(Lane::Interactive, move |connection, reading| {
                feed::changes_since(connection, &reading.instance, after, BATCH)
            })
            .await
            .map_err(read_failed(self.call))?;
        let Some(last) = batch.last() else {
            self.wait().await;
            return Ok(Vec::new());
        };
        self.cursor = last.cursor;
        let mut events = self.told(&batch);
        self.with_objects(batch, &mut events).await;
        Ok(events)
    }

    /// Over once the feed is said to have grown, or after a while.
    async fn wait(&mut self) {
        let grown = async {
            // Its sender gone, nothing will ever say so: only the time does.
            if self.grown.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        let _ = tokio::time::timeout(FEED_FALLBACK, grown).await;
    }

    /// Gives each change sent the objects it moved of what the watch asked for.
    async fn with_objects(&self, mut batch: Vec<ThreadChange>, events: &mut [HeardEvent]) {
        let Some(wanted) = self.wanted.clone() else {
            return;
        };
        let going: HashSet<i64> = (events.iter())
            .filter_map(|event| match event {
                HeardEvent::Changed(change) => Some(change.cursor),
                _ => None,
            })
            .collect();
        if going.is_empty() {
            return;
        }
        batch.retain(|change| going.contains(&change.cursor));
        let made = self
            .services
            .queries
            .read_cards(Lane::Interactive, move |connection, reading| {
                objects_for(connection, reading, &batch, &wanted)
            });
        match made.await {
            Ok(mut objects) => {
                for event in events {
                    if let HeardEvent::Changed(change) = event {
                        change.objects = objects.remove(&change.cursor);
                    }
                }
            }
            Err(error) => {
                tracing::warn!(call = self.call, error = %error, "Could not make the feed's objects: its changes go without");
            }
        }
    }

    fn told(&mut self, batch: &[ThreadChange]) -> Vec<HeardEvent> {
        let workspace_id = &self.services.queries.reading.instance.workspace_id;
        let mut events = Vec::with_capacity(batch.len());
        for change in batch {
            let begins = if self.from_now {
                change.sequence - 1
            } else {
                0
            };
            let last = self.sent.get(&change.log).copied().unwrap_or(begins);
            if change.sequence <= last {
                continue;
            }
            self.sent.insert(change.log.clone(), change.sequence);
            if change.sequence > last + 1 {
                let at = (change.sequence, Some(change.checkpoint.as_str()));
                events.push(restart(workspace_id, &change.log, Why::Moved, Some(at)));
                continue;
            }
            let own = change.actor_id.as_deref() == Some(self.actor_id.as_str());
            let renamed = change.renamed_to.is_some();
            events.push(HeardEvent::Changed(HeardEventChanged {
                tag: Default::default(),
                cursor: change.cursor,
                log: wire_log(workspace_id, &change.log),
                sequence: change.sequence,
                checkpoint: change.checkpoint.clone(),
                aggregate_type: change.aggregate_type.clone(),
                aggregate_id: change.aggregate_id.clone(),
                project_id: change.project_id.clone(),
                thread_id: change.thread_id.clone(),
                renamed_to: change.renamed_to.clone(),
                renamed_by_agent: renamed.then_some(change.renamed_by_agent == Some(true)),
                // Said to the client of whoever made it, which holds its press until then.
                command: change.command_id.clone().filter(|_| own),
                objects: None,
                extra: Default::default(),
            }));
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORKSPACE: &str = "ws_1";

    /// A log whose changes from `oldest` to `head` are kept, each at the cursor ten times its place.
    fn log(log: &str, oldest: i64, head: i64) -> LogHead {
        let kept = head >= oldest && head > 0;
        LogHead {
            log: log.to_owned(),
            archived: false,
            head,
            head_cursor: kept.then_some(head * 10),
            head_checkpoint: kept.then(|| format!("c{head}")),
            first_cursor: kept.then_some(oldest * 10),
            oldest: kept.then_some(oldest),
        }
    }

    fn at(log: &str, sequence: i64, checkpoint: Option<&str>) -> FeedPosition {
        wire_position(WORKSPACE, log, sequence, checkpoint)
    }

    fn begun(logs: &[LogHead], positions: &[FeedPosition]) -> Begun {
        let kept = |name: &str, sequence: i64| {
            let log = logs.iter().find(|log| log.log == name)?;
            let there = log.oldest.is_some_and(|oldest| oldest <= sequence) && sequence <= log.head;
            there.then(|| (sequence * 10, format!("c{sequence}")))
        };
        begin_from(WORKSPACE, 100, logs, positions, |log, sequence| {
            Ok::<_, std::convert::Infallible>(kept(log, sequence))
        })
        .unwrap()
    }

    /// Each log said to be read again, by why.
    fn said(begun: &Begun) -> Vec<(String, Why)> {
        let one = |event: &HeardEvent| match event {
            HeardEvent::SnapshotRequired(event) => (event.log.clone(), event.why.clone()),
            other => panic!("{other:?} before any change"),
        };
        begun.said.iter().map(one).collect()
    }

    #[test]
    fn goes_on_from_the_earliest_place_held() {
        let logs = [log("", 1, 9), log("p1", 1, 6), log("p2", 1, 3)];
        let held = [
            at("", 9, Some("c9")),
            at("p1", 4, Some("c4")),
            at("p2", 3, Some("c3")),
        ];
        let begun = begun(&logs, &held);
        assert_eq!(said(&begun), []);
        assert_eq!(begun.start, 30);
        let sent = [("", 9), ("p1", 4), ("p2", 3)].map(|(log, at)| (log.to_owned(), at));
        assert_eq!(begun.sent, HashMap::from(sent));
    }

    #[test]
    fn reads_a_log_from_its_first_change_where_nothing_of_it_is_held() {
        let begun = begun(&[log("", 1, 9)], &[at("", 0, None)]);
        assert_eq!(said(&begun), []);
        assert_eq!((begun.start, begun.sent[""]), (9, 0));
    }

    #[test]
    fn says_each_place_it_cannot_go_on_from_and_follows_the_log_from_its_head() {
        for (position, why) in [
            (at("p1", 7, Some("c7")), Why::Elsewhere),
            (at("p1", 2, Some("c2")), Why::TooOld),
            (at("p1", 0, None), Why::TooOld),
            (at("p1", 5, Some("another's")), Why::Mismatch),
            (at("p1", 5, None), Why::Mismatch),
        ] {
            let begun = begun(&[log("p1", 3, 6)], std::slice::from_ref(&position));
            assert_eq!(said(&begun), [("p1".to_owned(), why)], "{position:?}");
            assert_eq!((begun.start, begun.sent["p1"]), (100, 6), "{position:?}");
        }
    }

    #[test]
    fn says_a_log_of_no_project_here_is_elsewhere() {
        let begun = begun(&[], &[at("p9", 1, Some("c1"))]);
        assert_eq!(said(&begun), [("p9".to_owned(), Why::Elsewhere)]);
        assert!(begun.sent.is_empty());
    }

    #[test]
    fn says_a_log_with_changes_that_is_not_held_unless_it_began_since_or_is_archived() {
        let archived = LogHead {
            archived: true,
            ..log("old", 1, 4)
        };
        let since = LogHead {
            first_cursor: Some(101),
            ..log("new", 1, 2)
        };
        let begun = begun(&[log("p1", 1, 6), log("none", 1, 0), archived, since], &[]);
        assert_eq!(said(&begun), [("p1".to_owned(), Why::Unheld)]);
        let sent = [("p1", 6), ("none", 0), ("old", 4), ("new", 0)];
        assert_eq!(
            begun.sent,
            HashMap::from(sent.map(|(log, at)| (log.to_owned(), at)))
        );
    }
}

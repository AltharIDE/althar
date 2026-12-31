//! One look at a task's pull request (`pollThrough`, packages/runtime/src/workflow/changes/listening.ts): its state, how
//! its checks stand and what was said since the last, heard, kept and told. All its host says is read before any of what
//! was said on it is kept, and that goes with how it stands now in one transaction: a look that a stop or its host cuts
//! short has taken none of it, and the next hears it whole.

use althar_connectors::dates::date_parse;
use althar_connectors::model::{
    Activity, ChangeRequest, ChangeState, CodeHost, LeftQueue, Repository,
};
use althar_kit::background::contained;
use althar_kit::clock::iso_of_millis;
use althar_record::Writing;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::check_logs::{Build, queue_detail_of};
use althar_rt_place::code_hosts::checks::{ChecksSum, Outcome};
use althar_rt_place::code_hosts::queue_words::{QueueDetail, queued_note};
use althar_rt_read::standing::{FixingOn, Hands, checks_on};
use althar_rt_store::items::Content;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError};

use super::checks::{ChecksRead, Part, checks_wait};
use super::conflicts::{How, Stands};
use super::heard::{self, Heard, News, line};
use super::kept::{Leaving, Seen, look_ended};
use super::lead::Telling;
use super::pushed::{caught_up, sent_to};
use super::records::{Link, Snapshot, json_of, links_of};
use super::said::ForLead;
use super::turns::Listening;
use crate::conflicts::rounds::is_under_way;
use crate::failed::Failed;
use crate::reviews::after_merge::decides;

/// How long what merging a pull request needs is kept before it is read again, where nothing happened on it.
const RULES_EVERY: i64 = 5 * 60_000;

/// How many reads a merge-queue send-back waits for its host to confirm the queue's build before it is told without.
const QUEUE_WAITS: i64 = 5;

/// Kept once a lead was told of a send-back there was nobody to tell of as it was heard.
const QUEUE_TOLD: &str = "queue_told";

/// A pull request being looked at, through its connection.
pub(super) struct Look<'a> {
    pub of: &'a Listening,
    pub link: &'a Link,
    pub host: &'a dyn CodeHost,
    pub repository: &'a Repository,
    /// As a line names it: `PR #12`.
    pub name: &'a str,
}

/// What a look found and kept, for what follows from it.
pub(super) struct Looked<'a> {
    pub now: &'a ChangeRequest,
    pub after: &'a Snapshot,
    /// How its checks end waits for its plan's run.
    pub held: bool,
    /// It merged since it was seen last.
    pub landed: bool,
}

/// How a pull request leaves, enters or waits in its target's merge queue, by what its host says now.
#[derive(Clone, Copy, Debug, Default)]
struct Queueing {
    /// Put in from outside Althar, it is in it as one Althar put there, said once.
    entered: bool,
    /// Out of it otherwise than as it merged, open: the queue took it out, and it is the person's to merge again.
    left: bool,
    /// The host named its build without confirming it: the send-back waits a few reads, as told once it is never told again.
    waits: bool,
    /// Out of it as it merged, though read open still a moment, or its host didn't say: it is where it was.
    stays: bool,
}

impl Queueing {
    fn of(before: &Snapshot, now: &ChangeRequest) -> Self {
        let open = now.state == ChangeState::Open;
        let was = before.is("queued") && open;
        let out = was && now.queued == Some(false);
        let lands = out && now.left_queue == Some(Some(LeftQueue::Merged));
        let leaving = out && !lands;
        let waits = leaving
            && now.queue_unconfirmed == Some(true)
            && before.times("queueWaits") < QUEUE_WAITS;
        Self {
            entered: !before.is("queued") && open && now.queued == Some(true),
            left: leaving && !waits,
            waits,
            stays: lands || waits || (was && now.queued.is_none()),
        }
    }
}

impl Listening {
    /// One turn of listening to a change. Whether anything happened on it, so a quiet one is asked less often.
    pub(super) async fn look(&self, asked: &Link) -> Result<bool, Failed> {
        self.look_so(asked, self.begins()).await
    }

    /// The same, a conflict looked for as `how` says.
    pub(super) async fn look_so(&self, asked: &Link, how: How) -> Result<bool, Failed> {
        // As kept now, not as when it was asked for: a look that waited on the task's lock behind a merge, or another look,
        // starts from what they saved, so a host's read that lags behind its merge doesn't open it again.
        let (task, id) = (asked.task_id.clone(), asked.id.clone());
        let links = self
            .read(move |connection| links_of(connection, &task))
            .await?;
        let Some(link) = links.into_iter().find(|link| link.id == id) else {
            return Ok(false);
        };
        let Some(connection_id) = link.connection_id.clone() else {
            return Ok(false);
        };
        // Read and acted on whole while its connection is there, or not at all: a removal waits for it, and none reads after
        // one began. Nothing read through a connection being removed is half heard, so a connection made again hears it anew.
        let looking = Box::pin(self.look_through(&link, &connection_id, how));
        let looked = self
            .connections
            .while_there(&connection_id, looking)
            .await?;
        looked.unwrap_or(Ok(false))
    }

    async fn look_through(
        &self,
        link: &Link,
        connection_id: &str,
        how: How,
    ) -> Result<bool, Failed> {
        let (info, adapters) = self.connections.adapters(connection_id).await?;
        let Some(host) = adapters.host else {
            return Ok(false);
        };
        let host: &dyn CodeHost = host.as_ref();
        let before = link.seen()?;
        let path = before.repository();
        let repository = host.repository(&path).await?;
        // Asked about its merge queue too, where its branch has one: whether it is in it, however it got there (the host's
        // site, its command line, another tool), and why the queue took it out.
        let mut now = host.change(&repository, before.number(), true).await?;
        // Merged, it stays so: for a moment after a merge, a host can still answer it as it was.
        if before.state() == ChangeState::Merged {
            now.state = ChangeState::Merged;
        }
        now.head_sha = self
            .head_of((link, before.url()), &now, host, &repository)
            .await?;
        let name = before.name();
        let look = Look {
            of: self,
            link,
            host,
            repository: &repository,
            name: &name,
        };
        look.at(&before, &now, (&info.account_id, how)).await
    }
}

impl Listening {
    /// What follows a merge. What its host can't be asked now fails this, to be taken up by the next look; one still waiting for it
    /// has it meanwhile. `landed`, it is heard merged for the first time.
    pub(super) async fn merge_follows(
        &self,
        link: &Link,
        merged: &Snapshot,
        landed: bool,
    ) -> Result<(), Failed> {
        let pointed = self.retarget_above(link, merged).await;
        self.bring_in_waiting(link, merged).await?;
        pointed?;
        let (task, url) = (link.task_id.clone(), merged.url().to_owned());
        let system = self.instance.system_id.clone();
        let deciding =
            move |writing: &Writing<'_>| decides(writing, &system, (&task, &url, landed));
        let may_owe = self.ledger.write(None, deciding).await?;
        // Its review after the merge, where one is owed, reads the change now that it merged, in the task itself.
        if may_owe && let Some(reviews) = self.merge_reviews.get().cloned() {
            let (task, url) = (link.task_id.clone(), merged.url().to_owned());
            let reading = async move { reviews.merged(&task, &url).await };
            drop((self.background).fork("Changes.reviewMerged", &self.scope, reading));
        }
        self.settle_if_done(&link.task_id).await
    }

    /// Its head, once its host has read Althar's last push to it. `url` is where Althar has it, which its host may have moved.
    async fn head_of(
        &self,
        (link, url): (&Link, &str),
        read: &ChangeRequest,
        host: &dyn CodeHost,
        repository: &Repository,
    ) -> Result<Option<String>, Failed> {
        let (project, at) = (link.project_id.clone(), url.to_owned());
        let sent = self
            .read(move |connection| sent_to(connection, &project, &at))
            .await?;
        let folder = self.worktree_of(&link.task_id, url).await?;
        let (Some(sent), Some(folder)) = (sent, folder) else {
            return Ok(read.head_sha.clone());
        };
        let pushed = (sent.as_str(), folder.path.as_path());
        Ok(caught_up(&self.git, host, repository, read, pushed).await)
    }
}

/// Whether a send-back from its queue, its `left`th, was kept and its lead not told: by a look that never ended, or with nobody to
/// tell then.
fn queue_untold(connection: &Connection, link_id: &str, left: i64) -> Result<bool, ReadError> {
    let id = format!("queue_left:{left}");
    if heard::unfinished(connection, link_id, "queue_left", &id)? {
        return Ok(true);
    }
    let untold: Option<i64> = first(
        connection,
        "SELECT 1 FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1 AND kind = 'queue_left'
          AND json_extract(payload, '$.id') = ?2 AND json_extract(payload, '$.untold') = 1 LIMIT 1",
        [link_id, &id],
        |row| row.get(0),
    )?;
    Ok(untold.is_some() && heard::heard_at(connection, link_id, QUEUE_TOLD, &id)?.is_none())
}

/// Whether a pull request's change waits for another of its task's to merge.
fn waits_for_another(connection: &Connection, task_id: &str, url: &str) -> Result<bool, ReadError> {
    let waits: Option<i64> = first(
        connection,
        "SELECT 1 FROM repository_changes c JOIN folders w ON w.id = c.folder_id JOIN folders o ON o.id = w.waits_for
            WHERE c.pull_request_url = ?1 AND w.task_id = ?2 LIMIT 1",
        [url, task_id],
        |row| row.get(0),
    )?;
    Ok(waits.is_some())
}

impl Look<'_> {
    /// What of this pull request, read now, happened on it since it was seen last.
    async fn at(
        &self,
        before: &Snapshot,
        now: &ChangeRequest,
        (account_id, how): (&str, How),
    ) -> Result<bool, Failed> {
        // While its plan still publishes, how its checks end waits: once the run has ended, they are heard as the change's,
        // and a failure goes where it should (ADR-040). A Ship waiting to merge on them hears them as they go.
        let task = self.link.task_id.clone();
        let held = now.head_sha.is_some()
            && self
                .read(move |connection| checks_wait(connection, &task))
                .await?;
        // What was said since the cursor, read before the checks: someone asking a bot on it now is another agent at work on
        // them. Left for a runtime that can tell the lead, where this one can't.
        let hears = self.of.lead.hears();
        let activity = if hears {
            let cursor = self.link.cursor.as_deref();
            self.host
                .activity(self.repository, before.number(), cursor)
                .await?
        } else {
            Activity {
                comments: Vec::new(),
                reviews: Vec::new(),
                cursor: String::new(),
            }
        };
        let cursor = Some(activity.cursor.clone()).filter(|cursor| !cursor.is_empty());
        let spoke = !activity.reviews.is_empty() || !activity.comments.is_empty();
        let speaking = self.speaking(activity, account_id).await?;
        let mut rules = None;
        let checks = match now.head_sha.as_deref().filter(|_| !held) {
            Some(head) => {
                self.checks(before, now, head, &speaking.asked_now, &mut rules)
                    .await?
            }
            None => ChecksRead::as_before(before),
        };
        let queueing = Queueing::of(before, now);
        // What merging needs, read again where anything happened on it, its head moved, or it was read a while ago (DEV-204).
        let outcome = |sum: Option<&ChecksSum>| sum.map(|sum| sum.outcome);
        let happened = spoke
            || outcome(checks.sum.as_ref()) != outcome(before.checks().as_ref())
            || now.draft != before.draft()
            || now.conflicts != before.conflicts()
            || (now.queued == Some(true)) != before.is("queued");
        let rules = match rules {
            Some(Rules { kept, fresh: true }) => kept,
            _ => self.rules(before, now, happened).await?.kept,
        };
        // Told of a send-back an earlier look kept and never ended, or that nobody could be told of, its lead still is.
        let left = before.times("leftQueue") + i64::from(queueing.left);
        let id = self.link.id.clone();
        let untold = hears
            && now.state == ChangeState::Open
            && now.queued == Some(false)
            && self
                .read(move |connection| queue_untold(connection, &id, left))
                .await?;
        let leaves = queueing.left || untold;
        let queued = self.queue_detail(now, leaves).await;
        // Attached to the task, it stays so (ADR-052).
        let words = self.host.words();
        let (path, sum) = (before.repository(), checks.sum.as_ref());
        let mut after = Snapshot::of(now, &path, &words, sum, Some(before));
        if let Some(rules) = rules {
            after.set("rules", rules);
        }
        after.set("checksRevision", checks.revision);
        if before.is("attached") {
            after.set("attached", true);
        }
        if queueing.stays {
            after.set("queued", true);
        }
        if queueing.waits {
            after.set("queueWaits", before.times("queueWaits") + 1);
        }
        if queueing.left || before.json().get("leftQueue").is_some() {
            after.set("leftQueue", left);
        }
        let leaving = Leaving {
            why: now.left_queue.flatten(),
            times: left,
            hears,
            owed: untold,
            detail: queued,
            base: self.repository.default_branch.clone(),
            target: now.target.clone(),
        };
        let entered = queueing.entered;
        let entered = entered.then(|| line(queued_note(self.name, Some(&now.target))));
        let lead = ForLead {
            parts: checks.for_lead.clone(),
            ..ForLead::default()
        };
        let seen = Seen {
            before: before.clone(),
            after: after.clone(),
            url: now.url.clone(),
            head: now.head_sha.clone(),
            entered,
            left: leaves.then_some(leaving),
            said: speaking.said,
            trusted: self.trusted_bots().await?,
        };
        let lead = self.keep(seen, lead).await?;
        // While it is in the queue, it is worth asking about often: it lands, or comes back, as soon as the queue's checks end.
        let happened = held || checks.happened || lead.happened || after.is("queued");
        self.of
            .pace
            .unknown(&self.link.id, after.is_open() && now.conflicts.is_none());
        let looked = Looked {
            now,
            after: &after,
            held,
            landed: before.state() != ChangeState::Merged && after.state() == ChangeState::Merged,
        };
        self.follow_up(&looked, &checks, (lead, how)).await?;
        if untold {
            let id = format!("queue_left:{left}");
            self.hear(QUEUE_TOLD, id, Json::Fields(Vec::new()), None)
                .await?;
        }
        let settled = !after.is_open();
        let link = self.link.clone();
        let ending = move |writing: &Writing<'_>| look_ended(writing, &link, cursor, settled);
        self.of.ledger.write(None, ending).await?;
        // Its lead holding back for another agent, it is asked about as one busy is, so the wait's end is heard as it comes.
        let failed = checks.sum.is_some_and(|sum| sum.outcome == Outcome::Failed);
        let waits = !happened
            && after.is_open()
            && failed
            && self.fixing().await?.is_some_and(|fixing| fixing.waiting);
        Ok(happened || waits)
    }

    /// What follows from it, now that it is kept: a merge's course, then what its lead is told.
    async fn follow_up(
        &self,
        looked: &Looked<'_>,
        checks: &ChecksRead,
        (lead, how): (ForLead, How),
    ) -> Result<(), Failed> {
        let Looked { now, after, .. } = looked;
        let task = &self.link.task_id;
        if looked.landed {
            self.of.base_moved(&self.link.project_id);
        }
        if after.state() == ChangeState::Merged {
            // Listened to still, one that had merged already is one whose look never ended.
            self.of
                .merge_follows(self.link, after, looked.landed)
                .await?;
        }
        self.conflicting(looked, how).await?;
        // While a round is under way on this pull request, the checks that count are those on the merge it pushes: the round sees
        // them through. Another pull request's round leaves this one's checks to the lead.
        let rounds = self.resolving(Some(after.url())).await?;
        // Held for Ship, the checks that failed are the pushed head's, which Ship replaces: they start no fix, and show beside
        // Ship. Waiting for another change of the task's to merge, its failures are that one's to fix: they start no fix either.
        let folder = self.of.worktree_of(task, after.url()).await?;
        let held_back = folder.is_some_and(|folder| folder.held_at.is_some());
        let (of, url) = (task.clone(), after.url().to_owned());
        let waits = self
            .read(move |connection| waits_for_another(connection, &of, &url))
            .await?;
        let for_ship = held_back || waits;
        let ForLead {
            mut parts,
            notes,
            addressed,
            ..
        } = lead;
        let notes: Vec<Part> = notes.into_iter().map(Part::said).collect();
        let note = Telling {
            wake: false,
            note: true,
        };
        self.tell_lead(&notes, note).await?;
        // Read again as it is told: its person may have stopped its lead since this heard them, which waits for no look.
        let has_checks = parts.iter().any(|part| part.of_checks);
        let theirs = rounds || for_ship || (has_checks && self.left_to(checks.told_alone).await?);
        if theirs {
            parts.retain(|part| !part.of_checks);
        }
        // Merged or closed, what is said on it after starts no turn: its lead reads it with its next one.
        let open = after.is_open();
        let telling = Telling {
            wake: addressed || (open && checks.alone && !theirs),
            note: !open,
        };
        self.tell_lead(&parts, telling).await?;
        // Failing checks its lead was to see through but was never told, as when an earlier look heard them and ended before it
        // told the lead: told now, or handed to the person, never neither.
        let its_to_tell = !checks.told_alone && !checks.rerunning && !rounds && !for_ship;
        if now.state == ChangeState::Open && !looked.held && its_to_tell {
            self.tell_untold(looked).await?;
        }
        Ok(())
    }

    /// Whether checks just heard failing are no longer its lead's to be told, as it is about to be: the person stopped it since;
    /// or, where they were its to see through (`its`), it has been told them, or they are a head's before the one now.
    async fn left_to(&self, its: bool) -> Result<bool, Failed> {
        let fixing = self.fixing().await?;
        Ok(fixing.is_some_and(|fixing| fixing.stopped || (its && !fixing.unreached)))
    }

    /// Whether it conflicts, looked for before its lead is told the rest; one that can't be keeps none of that from it.
    async fn conflicting(&self, looked: &Looked<'_>, how: How) -> Result<(), Failed> {
        let Looked { now, after, .. } = looked;
        if now.state != ChangeState::Open {
            let of = (self.link.task_id.as_str(), self.link.id.as_str());
            return Ok(self.of.forget_unsent(of).await?);
        }
        if how.apart {
            return Ok(());
        }
        let stands = Stands {
            url: after.url(),
            target: &now.target,
            conflicts: now.conflicts,
            head: now.head_sha.as_deref(),
        };
        let through = (self.host, self.repository);
        let looking = self.of.look_for_conflict(self.link, stands, through, how);
        if let Some(Err(error)) = contained(Box::pin(looking)).await {
            tracing::warn!(%error, "Could not look for a conflict to resolve");
        }
        Ok(())
    }

    /// Reads the store.
    pub(super) async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, Failed> {
        Ok(self.of.read(read).await?)
    }

    /// Records something heard once, with what its thread shows of it; whether it was new.
    pub(super) async fn hear(
        &self,
        kind: &'static str,
        id: String,
        payload: Json,
        shown: Option<Content>,
    ) -> Result<bool, Failed> {
        let (link, system) = (self.link.clone(), self.of.instance.system_id.clone());
        let heard = Heard::new(kind, id, payload);
        let hearing =
            move |writing: &Writing<'_>| heard::hear(writing, &system, &link, &heard, shown);
        Ok(self.of.ledger.write(None, hearing).await?)
    }

    /// Whether something was heard on it already, and by a look that ended.
    pub(super) async fn known(&self, kind: &'static str, id: &str) -> Result<News, Failed> {
        let (link, id) = (self.link.id.clone(), id.to_owned());
        self.read(move |connection| {
            Ok(match heard::heard_at(connection, &link, kind, &id)? {
                None => News::New,
                Some(_) if heard::unfinished(connection, &link, kind, &id)? => News::Unfinished,
                Some(_) => News::Old,
            })
        })
        .await
    }

    /// Whether its task's checks are in Althar's hands, and where those that failed on it stand: none where it isn't open, or
    /// its task settled.
    pub(super) async fn hands(&self) -> Result<(Hands, Option<FixingOn>), Failed> {
        let task = self.link.task_id.clone();
        let queries = &self.of.queries;
        let read = queries.read(Lane::Background, move |connection, reading| {
            checks_on(connection, reading, &task)
        });
        let (hands, each) = read.await?;
        let its = each.into_iter().find(|one| one.link_id == self.link.id);
        Ok((hands, its.map(|its| self.reached(its))))
    }

    /// A message that waits for the lead whose session runs has reached it.
    fn reached(&self, mut fixing: FixingOn) -> FixingOn {
        let running = |thread: &String| self.of.lead.running(thread);
        fixing.unreached &= !fixing.told_on.as_ref().is_some_and(running);
        fixing
    }

    pub(super) async fn fixing(&self) -> Result<Option<FixingOn>, Failed> {
        Ok(self.hands().await?.1)
    }

    /// Whether a conflict round is under way on the task, or on this pull request of it.
    pub(super) async fn resolving(&self, url: Option<&str>) -> Result<bool, Failed> {
        let (task, url) = (self.link.task_id.clone(), url.map(str::to_owned));
        self.read(move |connection| is_under_way(connection, &task, url.as_deref()))
            .await
    }

    /// What merging an open pull request needs on its host (DEV-204), where it is due: never read, its head moved, something
    /// happened on it, or a while since. Kept as it was where it isn't due, or its host couldn't say now; none for one that
    /// isn't open, or a host that can't.
    pub(super) async fn rules(
        &self,
        before: &Snapshot,
        now: &ChangeRequest,
        happened: bool,
    ) -> Result<Rules, Failed> {
        let not_read = |kept| Rules { kept, fresh: false };
        let Some(asked) = (now.state == ChangeState::Open)
            .then(|| self.host.merge_rules(self.repository, now))
            .flatten()
        else {
            return Ok(not_read(None));
        };
        let at = self.of.now();
        let kept = before.json().get("rules").cloned();
        let read_at = kept.as_ref().and_then(|kept| kept.text_of("at"));
        let since = read_at.and_then(date_parse).map(|read| at - read);
        let same_head =
            kept.as_ref().and_then(|kept| kept.text_of("sha")) == now.head_sha.as_deref();
        if kept.is_some() && !happened && same_head && since.is_none_or(|since| since < RULES_EVERY)
        {
            return Ok(not_read(kept));
        }
        match asked.await {
            Ok(read) => {
                let mut read = json_of(&read);
                read.set_before("sha", now.head_sha.clone(), &[]);
                read.set_before("at", iso_of_millis(at), &[]);
                Ok(Rules {
                    kept: Some(read),
                    fresh: true,
                })
            }
            Err(error) => {
                tracing::warn!(error = %error, "Could not read what merging the pull request needs");
                Ok(not_read(kept))
            }
        }
    }

    /// Sent back for failing checks, or with no reason the host gives: what the merge-group build failed, read again as its
    /// host has it, with the default branch on the same jobs.
    async fn queue_detail(&self, now: &ChangeRequest, left: bool) -> Option<QueueDetail> {
        let why = now.left_queue.flatten();
        let sha = now.queue_sha.as_ref().and_then(Option::as_deref);
        let unsaid = matches!(why, None | Some(LeftQueue::Other)) && sha.is_some();
        if !left || !(why == Some(LeftQueue::Checks) || unsaid) {
            return None;
        }
        let build = Build {
            sha,
            unread: now.queue_error.as_ref().and_then(Option::as_deref),
            unconfirmed: now.queue_unconfirmed == Some(true),
        };
        Some(queue_detail_of(self.host, self.repository, build).await)
    }

    /// The bots the project lets its lead hear.
    async fn trusted_bots(&self) -> Result<Vec<String>, Failed> {
        let current = self.of.policies.current(&self.link.project_id).await?;
        Ok(current.rules.trusted_bots().to_vec())
    }
}

/// What merging needs, as a snapshot keeps it, and whether it was read now.
pub(super) struct Rules {
    pub kept: Option<Json>,
    pub fresh: bool,
}

//! A step of the merge line as it is now: its pull request, and its branch's head and checks, read from the host, and where it
//! stands in its line (`look`, packages/runtime/src/coordinator/mergeLine.ts). What this reads is what the step acts on, never
//! the last poll's news.

use std::sync::Arc;
use std::time::Duration;

use althar_connectors::model::{
    ChangeRequest, ChangeState, CodeHost, LeftQueue, MergeWays, QueueKind, Repository,
    RequiredChecks, Verdict,
};
use althar_kit::js::date_parse;
use althar_record::json::Json;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_place::code_hosts::checks::{ChecksSum, Outcome, checks_of};
use althar_rt_place::code_hosts::checks_words::{CheckFailures, check_failures_in};
use althar_rt_place::code_hosts::said_words::name_of;
use althar_rt_read::standing::pushed_unread;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;

use super::Line;
use super::entries::{Entry, is_ready};
use super::notes::{Note, Notes, note};
use super::reporting::is_held;
use super::words::{FAILED, PUSHED, ordinal, queue_words, short};
use crate::changes::merging::LeftOut;
use crate::errands::taking::{By, Fresh, MAY_LAND_FOR, Now};
use crate::failed::Failed;

/// How long, after Althar brought a branch up to date, a head with no checks is taken to be waiting for them to appear.
pub const CHECKS_APPEAR: Duration = Duration::from_secs(5 * 60);

/// What a step does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Merge,
    Auto,
    Enqueue,
    Update,
    Wait(On),
    /// Its checks failed or were cancelled, or its host's queue sent it back.
    Red {
        queue: bool,
        cancelled: bool,
    },
    Held,
    Conflict,
    /// It can't be brought up to date; `passing` where why passes, as a host that didn't answer, so Althar tries again itself.
    Stuck {
        passing: bool,
    },
    Behind,
    Settle,
    /// A press's merge the host has already, in its queue or by auto-merge, that must come out: pushed to, or red, since.
    Withdraw,
}

/// What a step that waits waits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    /// In the host's queue or train.
    Queue,
    Checks,
    ChecksStarting,
    AutoMerge,
    Merging,
    /// It has none.
    Commits,
}

/// What a fresh read says of a step: what comes next, and why.
#[derive(Clone)]
pub struct Look {
    pub now: Now,
    pub next: Next,
    pub why: String,
    pub(super) reason: Option<String>,
    pub answer: Option<String>,
    /// Who moved its head since the person saw it.
    pub(super) by: Option<By>,
    pub name: String,
    pub host: Arc<dyn CodeHost>,
    pub repository: Repository,
    pub change: ChangeRequest,
    pub ways: MergeWays,
    /// The target's head it read, where it read one.
    pub base: Option<String>,
    /// For one out of line for them: the checks that ran on its commits before and never on these.
    pub missing: Vec<String>,
}

impl Look {
    pub(super) fn because(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    pub(super) fn on(mut self, base: &str) -> Self {
        self.base = Some(base.to_owned());
        self
    }

    /// Why it stands so, in full.
    pub fn said(&self) -> &str {
        self.reason.as_ref().unwrap_or(&self.why)
    }

    pub fn head(&self) -> Option<&str> {
        self.change.head_sha.as_deref()
    }

    /// It as the errands ask.
    pub fn fresh(&self) -> Fresh {
        Fresh {
            now: self.now,
            head: self.change.head_sha.clone(),
            branch: Some(self.change.target.clone()),
            pushed_by: self.by,
            reason: self.reason.clone(),
            answer: self.answer.clone(),
        }
    }
}

/// A pull request as read from its host, for the look at it.
pub(super) struct Read {
    pub name: String,
    pub host: Arc<dyn CodeHost>,
    pub repository: Repository,
    pub change: ChangeRequest,
    ways: MergeWays,
    by: Option<By>,
}

impl Read {
    pub fn say(&self, now: Now, next: Next, why: impl Into<String>) -> Look {
        Look {
            now,
            next,
            why: why.into(),
            reason: None,
            answer: None,
            by: self.by,
            name: self.name.clone(),
            host: self.host.clone(),
            repository: self.repository.clone(),
            change: self.change.clone(),
            ways: self.ways.clone(),
            base: None,
            missing: Vec::new(),
        }
    }

    /// Why it ended, or is held, in full: the same as in short.
    fn over(&self, now: Now, reason: impl Into<String>) -> Look {
        let reason = reason.into();
        self.say(now, Next::Settle, reason.clone()).because(reason)
    }

    fn head(&self) -> &str {
        short(self.change.head_sha.as_deref())
    }

    /// Pushed to since by someone, its lead included.
    fn is_pushed(&self) -> bool {
        matches!(self.by, Some(By::Other | By::Lead))
    }

    async fn checks_at(&self, sha: &str) -> Result<ChecksSum, Failed> {
        let all = self.host.checks(&self.repository, sha, false).await?;
        Ok(checks_of(sha, &all))
    }

    /// Those of its checks that count: only the ones its host requires hold it out of line, an optional one's failure or
    /// cancellation doesn't (#1117). Where the host can't say which it requires, every check counts.
    async fn counted(&self, sum: &ChecksSum) -> CheckFailures {
        let asked = match sum.outcome {
            Outcome::Failed => self.host.merge_rules(&self.repository, &self.change),
            _ => None,
        };
        let required = match asked {
            Some(asked) => match asked.await.map(|rules| rules.required_checks) {
                Ok(RequiredChecks::Named(names)) => Some(names),
                _ => None,
            },
            None => None,
        };
        check_failures_in(sum, required.as_deref())
    }

    fn conflicting(&self, entry: &Entry, why: &str) -> Look {
        let (name, branch) = (&self.name, &entry.branch);
        let conflicts = format!("conflicts with {branch} at {}", self.head());
        self.say(Now::Waiting, Next::Conflict, conflicts).because(format!(
            "{name} conflicts with {branch}{why}: its task’s lead settles it, never by a rebase, or the person. It steps out of line until its head moves."
        ))
    }

    fn red(&self, counted: &CheckFailures) -> Look {
        let (name, head) = (&self.name, self.head());
        let cancelled = !counted.cancelled.is_empty() && counted.failed == 0;
        let why = format!("checks failed at {head}");
        let next = Next::Red {
            queue: false,
            cancelled,
        };
        self.say(Now::Waiting, next, why).because(if cancelled {
            let which = counted.cancelled.join(", ");
            format!("{name}’s checks were cancelled ({which}): it steps out of line until they run and pass.")
        } else {
            let which = counted.failing.join(", ");
            format!("{name}’s checks failed at {head} ({which}): it steps out of line and goes back in once they pass.")
        })
    }
}

pub const fn millis(of: Duration) -> i64 {
    of.as_millis() as i64
}

impl Line {
    /// The step read from its host, and where it stands in the line `line` has.
    pub(super) async fn look_at(
        &self,
        project_id: &str,
        entry: &Entry,
        line: &[Entry],
    ) -> Result<Look, Failed> {
        let (host, repository) = self.place_at(project_id, &entry.request.repository).await?;
        let number = entry.request.number;
        let words = host.words();
        let name = name_of(words.short, words.prefix, number);
        let change = host.change(&repository, number, true).await?;
        let ways = self
            .ways_of(host.as_ref(), &repository, &entry.branch)
            .await?;
        let mut on = Read {
            name,
            host,
            repository,
            change,
            ways,
            by: None,
        };
        // Who moved its head since the person saw it: Althar bringing it up to date, its lead, or someone else.
        if let Some(head) = on
            .change
            .head_sha
            .clone()
            .filter(|head| *head != entry.head)
        {
            on.by = Some(self.pushed_by(project_id, entry, &on, &head).await?);
        }
        let notes = self.notes(entry).await?;
        if let Some(ended) = self.ended(project_id, entry, &on).await? {
            return Ok(ended);
        }
        if let Some(there) = self.with_its_host((project_id, entry), &on, &notes).await? {
            return Ok(there);
        }
        if let Some(against) = objected(entry, &on).await {
            return Ok(against);
        }
        if on.change.conflicts == Some(true) {
            return Ok(on.conflicting(entry, ""));
        }
        if let Some(task_id) = &entry.task_id
            && self.changes.left_out(task_id, &entry.target).await? == LeftOut::ForShip
        {
            return Ok(on
                .say(Now::Waiting, Next::Held, "held for Ship")
                .because(format!(
                    "{} has commits held for Ship. Ship them before merging.",
                    on.name
                )));
        }
        let Some(head) = on.change.head_sha.clone() else {
            let none = on.say(Now::Waiting, Next::Wait(On::Commits), "no commits");
            return Ok(none.because(format!("{} has no commits.", on.name)));
        };
        let sum = on.checks_at(&head).await?;
        if sum.total > 0 {
            let id = format!("checks:{head}:{}", outcome_word(sum.outcome));
            let seen = fields! { "head" => head.as_str() };
            self.note(project_id, entry.step(), "checks_seen", id, seen)
                .await?;
        }
        let counted = on.counted(&sum).await;
        let there = self.first_there(project_id, entry, &head).await?;
        let there = there.as_str();
        // The host's own queue or train: it tests and merges each in turn, so there is no slot of Althar's to hold.
        if on.ways.queue.is_some() {
            return self
                .in_queue(project_id, entry, &on, (&sum, &counted, there))
                .await;
        }
        // A red head holds no slot even when main has advanced: updating it would put ungreen work ahead of the next.
        if counted.outcome == Outcome::Failed {
            return Ok(on.red(&counted));
        }
        self.in_line(project_id, (entry, line), &on, (&sum, &counted, there))
            .await
    }

    /// One merged, closed, or going elsewhere than the person asked.
    async fn ended(
        &self,
        project_id: &str,
        entry: &Entry,
        on: &Read,
    ) -> Result<Option<Look>, Failed> {
        let (name, host) = (&on.name, host_name(on.host.as_ref()));
        Ok(Some(match on.change.state {
            ChangeState::Merged => {
                self.landed(project_id, entry).await?;
                if on.by == Some(By::Other) {
                    let reason = format!(
                        "{name} was merged on {host} at {}, a head someone else pushed, not the one the person saw.",
                        on.head()
                    );
                    return Ok(Some(on.over(Now::Ended, reason)));
                }
                let answer = format!("{name} is merged into {}.", entry.branch);
                Look {
                    answer: Some(answer.clone()),
                    ..on.say(Now::Done, Next::Settle, answer)
                }
            }
            ChangeState::Closed => {
                let reason = format!("{name} was closed on {host}, so it isn’t merged.");
                on.over(Now::Ended, reason)
            }
            ChangeState::Open if on.change.target != entry.branch => {
                let (into, asked) = (&on.change.target, &entry.branch);
                let reason = format!(
                    "{name} goes into {into} now, not {asked}, which the person asked for."
                );
                on.over(Now::Ended, reason)
            }
            ChangeState::Open => return Ok(None),
        }))
    }

    /// One its host has a merge of in hand, or that was pushed to since it was asked for, or went back to a draft.
    async fn with_its_host(
        &self,
        (project_id, entry): (&str, &Entry),
        on: &Read,
        notes: &Notes,
    ) -> Result<Option<Look>, Failed> {
        let merging = notes.in_flight();
        let (name, host) = (&on.name, host_name(on.host.as_ref()));
        let auto = on.change.auto_merge;
        // A press's merge the host holds already, in its queue or by auto-merge, still merges only the head the person saw,
        // green: a push or a red check since takes it out of the host's hands and sends it back, whatever the host says.
        if entry.pressed
            && merging.is_some()
            && (on.change.queued == Some(true) || auto == Some(true))
        {
            let why = if on.is_pushed() {
                Some(PUSHED)
            } else if let Some(head) = &on.change.head_sha {
                let sum = on.checks_at(head).await?;
                let failed = on.counted(&sum).await.outcome == Outcome::Failed;
                failed.then_some(FAILED)
            } else {
                None
            };
            if let Some(why) = why {
                let out = on.say(Now::Waiting, Next::Withdraw, why);
                return Ok(Some(out.because(why)));
            }
        }
        // An accepted merge occupies its slot until the host says how it ended, or for as long as it may still land: read open
        // after that, and in no queue of the host's, it never will. Asked for again then, once; a second time without an answer
        // it ends, so what is behind it goes on. Auto-merge the host doesn't say the state of may still wait for its checks.
        let is_lapsed = |merging: &Note| {
            on.ways.queue.is_none()
                && !is_held(&on.change)
                && !merging.is("auto")
                && !merging.is_within(self.now(), millis(MAY_LAND_FOR))
        };
        let lapsed = merging.filter(|merging| is_lapsed(merging));
        let merging = merging.filter(|_| lapsed.is_none());
        if let Some(lapsed) = lapsed {
            let id = format!("lapsed:{}", lapsed.row);
            let said = fields! { "reason" => "not landed", "merged" => false, "lapsed" => true };
            self.note(project_id, entry.step(), "flight_settled", id, said)
                .await?;
        }
        let times = notes.all("flight_settled").filter(|note| note.is("lapsed"));
        if merging.is_none() && times.count() + usize::from(lapsed.is_some()) > 1 {
            let reason = format!(
                "{host} was asked twice to merge {name} and it didn’t land, so it isn’t asked again."
            );
            let over = on.over(Now::Ended, reason);
            return Ok(Some(Look { by: None, ..over }));
        }
        if let (None, Some(merging)) = (on.ways.queue, merging) {
            if merging.is("auto") && auto == Some(false) {
                let reason = format!("Auto-merge was turned off for {name} on {host}.");
                return Ok(Some(on.over(Now::Ended, reason)));
            }
            let (waits, why, reason) = if auto == Some(true) {
                let server = on.ways.server.as_deref().unwrap_or(host);
                let reason = format!(
                    "Auto-merge is on for {name}: {server} merges it once its checks pass."
                );
                (On::AutoMerge, "auto-merge on", reason)
            } else {
                let reason = format!("{name} is merging: it is done once a read shows it landed.");
                (On::Merging, "merging", reason)
            };
            let waiting = on.say(Now::Waiting, Next::Wait(waits), why).because(reason);
            return Ok(Some(Look {
                by: None,
                ..waiting
            }));
        }
        // Pressed, it merges the head the person saw: any push but Althar's own update of it sends it back.
        if entry.pressed && on.is_pushed() {
            return Ok(Some(on.over(Now::Ended, PUSHED)));
        }
        if on.by == Some(By::Other) {
            let reason = format!(
                "Someone else pushed to {name} (it is at {} now), so it isn’t merged unseen.",
                on.head()
            );
            return Ok(Some(on.over(Now::Ended, reason)));
        }
        if on.change.draft {
            let reason = format!("{name} went back to a draft after the person asked.");
            return Ok(Some(on.over(Now::Objection, reason)));
        }
        Ok(None)
    }

    /// One whose branch its host merges into through a queue or train of its own.
    async fn in_queue(
        &self,
        project_id: &str,
        entry: &Entry,
        on: &Read,
        (sum, counted, there): (&ChecksSum, &CheckFailures, &str),
    ) -> Result<Look, Failed> {
        let (name, branch, change) = (&on.name, &entry.branch, &on.change);
        let words = queue_words(&on.ways);
        let train = on.ways.queue == Some(QueueKind::MergeTrain);
        if change.queued == Some(true) || (train && change.auto_merge == Some(true)) {
            let waiting = on.say(
                Now::Waiting,
                Next::Wait(On::Queue),
                format!("in the {words}"),
            );
            return Ok(waiting.because(format!("{name} is in {branch}’s {words}.")));
        }
        let head = change.head_sha.as_deref();
        let mut notes = self.notes(entry).await?;
        if let Some(merging) = notes.in_flight() {
            let left = change.left_queue.flatten();
            if left == Some(LeftQueue::Removed) {
                let host = host_name(on.host.as_ref());
                let reason = format!("Someone took {name} out of {branch}’s {words} on {host}.");
                return Ok(on.over(Now::Ended, reason));
            }
            let same = merging.text("head") == head;
            // Sent back for a conflict, it is the lead's to settle (ADR-030), not to put in again as it is.
            if left == Some(LeftQueue::Conflict) && same {
                return Ok(on.conflicting(entry, &format!(": {branch}’s {words} sent it back")));
            }
            // A queue build tests the head with the work ahead of it. Green checks on the pull request's head do not supersede
            // a failed queue build. The rejected head is kept on the errand, so a restart or a host dropping its reason cannot
            // silently put it back. Only the person's fresh word puts it back in (`queue_readmitted`), for one try: each
            // rejection is kept by the try it ended (its `merging` note), so a second at the same head, its build unnamed too,
            // is kept as well and waits for their word again.
            let build = change.queue_sha.clone().flatten();
            let unsaid = matches!(left, None | Some(LeftQueue::Other)) && build.is_some();
            if same && (left == Some(LeftQueue::Checks) || unsaid) {
                let id = format!(
                    "rejected:{}:{}:{}",
                    merging.row,
                    head.unwrap_or("null"),
                    build.as_deref().unwrap_or_default()
                );
                let said =
                    fields! { "head" => or_null(head), "queueSha" => or_null(build.as_deref()) };
                self.note(project_id, entry.step(), "queue_rejected", id, said)
                    .await?;
                notes = self.notes(entry).await?;
            }
        }
        if notes.sent_back_at(head) {
            let next = Next::Red {
                queue: true,
                cancelled: false,
            };
            let back = on.say(Now::Waiting, next, "sent back by the queue");
            return Ok(back.because(format!(
                "{name} was sent back by {branch}’s {words}. This head waits for the person to put it back; its own green checks do not clear the queue’s failure."
            )));
        }
        if counted.outcome == Outcome::Failed {
            return Ok(on.red(counted));
        }
        if sum.outcome == Outcome::Running || counted.outcome == Outcome::Running {
            let waiting = on.say(Now::Waiting, Next::Wait(On::Checks), "checks running");
            return Ok(waiting.because(format!("{name}’s checks are running.")));
        }
        if sum.outcome == Outcome::None && self.appearing(entry, on, (&notes, there)).await? {
            let waiting = on.say(
                Now::Waiting,
                Next::Wait(On::ChecksStarting),
                "checks starting",
            );
            return Ok(waiting.because(format!("{name}’s checks haven’t started after its push.")));
        }
        let checks = (sum, there);
        if let Some(waiting) = self
            .unreported((project_id, entry), on, checks, None)
            .await?
        {
            return Ok(waiting);
        }
        let why = format!("green: it goes in {branch}’s {words}");
        Ok(on.say(Now::Absent, Next::Enqueue, why))
    }

    /// One in Althar's line: one slot for the branch.
    async fn in_line(
        &self,
        project_id: &str,
        (entry, line): (&Entry, &[Entry]),
        on: &Read,
        (sum, counted, there): (&ChecksSum, &CheckFailures, &str),
    ) -> Result<Look, Failed> {
        let (name, branch) = (&on.name, &entry.branch);
        let holding = self.ahead(project_id, entry, line).await?;
        if !holding.is_empty() {
            let ahead: Vec<String> = holding.iter().map(|one| format!("#{one}")).collect();
            let ahead = ahead.join(", ");
            let reason = if entry.request.now {
                format!("{name} goes next: it waits only for the merge in flight ({ahead}).")
            } else {
                let place = ordinal(holding.len() + 1);
                format!("{name} is {place} in line for {branch}, behind {ahead}.")
            };
            let behind = on.say(Now::Waiting, Next::Behind, reason.clone());
            return Ok(behind.because(reason));
        }
        let head = on.change.head_sha.as_deref();
        let base = on.host.branch_head(&on.repository, branch).await?;
        let at = short(Some(&base));
        let notes = self.notes(entry).await?;
        let here = |note: &&Note| note.text("head") == head && note.text("base") == Some(&base);
        if let Some(clash) = notes.last("conflict").filter(here) {
            let files = clash.texts("files").join(", ");
            return Ok(on.conflicting(entry, &format!(" at {at} ({files})")));
        }
        // One Althar can't bring up to date steps out of line until its head or the branch moves; for a passing reason, a while.
        let now = self.now();
        if let Some(stuck) = notes.last("cannot").filter(here) {
            let passing = stuck.is("passing");
            if !passing || stuck.is_within(now, millis(CHECKS_APPEAR)) {
                let (just_now, then) = match passing {
                    true => (" just now", "Althar tries again in a few minutes."),
                    false => (
                        "",
                        "Its task’s lead merges it in, never by a rebase, or the person.",
                    ),
                };
                let why = stuck.text("reason").unwrap_or_default();
                let out = format!("can’t be brought up to date at {at}");
                let out = on.say(Now::Waiting, Next::Stuck { passing }, out).on(&base);
                return Ok(out.because(format!(
                    "{name} must have {branch}’s {at} merged in before it merges, and Althar can’t merge it in{just_now}: {why}. {then} It steps out of line meanwhile."
                )));
            }
        }
        if !on.host.contains(&on.repository, &on.change, &base).await? {
            let behind = format!("behind {branch} at {at}");
            let update = on.say(Now::Waiting, Next::Update, behind).on(&base);
            return Ok(update.because(format!(
                "{name} is behind {branch} at {at}: it is brought up to date first."
            )));
        }
        if sum.outcome == Outcome::Running || counted.outcome == Outcome::Running {
            let waiting = on.say(Now::Waiting, Next::Wait(On::Checks), "checks running");
            let reason = format!("{name}’s checks are running at {}.", on.head());
            return Ok(waiting.on(&base).because(reason));
        }
        if sum.outcome == Outcome::None {
            let updated = notes.last("updated");
            let lately = updated.is_some_and(|note| note.is_within(now, millis(CHECKS_APPEAR)));
            if self.appearing(entry, on, (&notes, there)).await?
                || (on.by == Some(By::Althar) && lately)
            {
                let waiting = on.say(
                    Now::Waiting,
                    Next::Wait(On::ChecksStarting),
                    "checks starting",
                );
                let reason =
                    format!("{name}’s checks haven’t started since it was brought up to date.");
                return Ok(waiting.on(&base).because(reason));
            }
        }
        let checks = (sum, there);
        let unreported = self.unreported((project_id, entry), on, checks, Some(&base));
        if let Some(waiting) = unreported.await? {
            return Ok(waiting);
        }
        // A press merges only the head the person saw: where auto-merge takes no head (Data Center's takes no version of it), a
        // press merges plainly, at its version, once green.
        let auto = on.ways.auto_merge && (!entry.pressed || on.host.hosting().auto_merges_at_head);
        let next = if auto { Next::Auto } else { Next::Merge };
        let now = match notes.in_flight() {
            None => Now::Ready,
            Some(_) => Now::Absent,
        };
        let why = format!("green and up to date with {branch} at {at}");
        Ok(on.say(now, next, why).on(&base))
    }

    /// The pull requests that hold the branch's slot before this one: those merging, and those ahead of it that go on.
    async fn ahead(
        &self,
        project_id: &str,
        entry: &Entry,
        line: &[Entry],
    ) -> Result<Vec<String>, ReadError> {
        let (project, key, now) = (project_id.to_owned(), entry.line(), entry.request.now);
        let mine = line.iter().position(|one| one.errand_id == entry.errand_id);
        let others: Vec<(bool, Entry)> = (line.iter().enumerate())
            .filter(|(at, one)| Some(*at) != mine && one.line() == key)
            .map(|(at, one)| (mine.is_some_and(|mine| at < mine), one.clone()))
            .collect();
        let read = move |connection: &althar_record::rusqlite::Connection| {
            let mut holding = Vec::new();
            for (before, other) in others {
                let notes = Notes::of(connection, &other.step())?;
                let holds = notes.in_flight().is_some()
                    || (other.open
                        && !now
                        && before
                        && !notes.is_out()
                        && is_ready(connection, &project, &other)?);
                if holds {
                    holding.push(other.request.number.to_string());
                }
            }
            Ok(holding)
        };
        self.read(read).await
    }

    /// Whether its head's checks may still be to come after its push.
    async fn appearing(
        &self,
        entry: &Entry,
        on: &Read,
        (notes, there): (&Notes, &str),
    ) -> Result<bool, ReadError> {
        let (Some(task), Some(head)) = (entry.task_id.clone(), on.change.head_sha.clone()) else {
            return Ok(false);
        };
        let (url, known) = (on.change.url.clone(), notes.last("checks_seen").is_some());
        let there = there.to_owned();
        let pushed = self
            .read(move |connection| {
                pushed_unread(connection, (&task, &url, &head), known, Some(there))
            })
            .await?;
        let since = pushed
            .and_then(|at| date_parse(&at))
            .map(|at| self.now() - at);
        Ok(since.is_some_and(|since| since < millis(CHECKS_APPEAR)))
    }

    /// Who moved a head since the person saw it: only the very head an update made, as it was read back, is Althar's, and
    /// anyone's push on top of it is theirs.
    async fn pushed_by(
        &self,
        project_id: &str,
        entry: &Entry,
        on: &Read,
        head: &str,
    ) -> Result<By, Failed> {
        let notes = self.notes(entry).await?;
        let made = |kind| notes.all(kind).any(|note| note.text("to") == Some(head));
        if made("updated") || made("made") {
            return Ok(By::Althar);
        }
        // An update that hadn't landed when read back is read again now: the merge it made from the head it had.
        let last = notes
            .last("updated")
            .filter(|note| note.text("to").is_none());
        if let Some(from) = last.and_then(|note| note.text("from")) {
            let made = on.host.made_from(&on.repository, &on.change, from, None);
            if let Some(made) = made
                && made.await?
            {
                let said = fields! { "from" => from, "to" => head };
                let id = format!("made:{head}");
                self.note(project_id, entry.step(), "made", id, said)
                    .await?;
                return Ok(By::Althar);
            }
        }
        let Some(task) = entry.task_id.clone() else {
            return Ok(By::Other);
        };
        let head = head.to_owned();
        let pushed: Option<i64> = self
            .read(move |connection| {
                first(
                    connection,
                    "SELECT 1 FROM observations o JOIN external_links l ON l.id = o.subject_id AND o.subject_type = 'external_link'
                      WHERE l.task_id = ?1 AND o.kind = 'pushed' AND json_extract(o.payload, '$.sha') = ?2 LIMIT 1",
                    [&task, &head],
                    |row| row.get(0),
                )
            })
            .await?;
        Ok(if pushed.is_some() {
            By::Lead
        } else {
            By::Other
        })
    }

    /// A pull request the line merged, or saw merged, noted once; its task hears it now rather than at its next turn of
    /// listening, and settles as done, as the person's Accept on its card settles it.
    pub(super) async fn landed(&self, project_id: &str, entry: &Entry) -> Result<(), Failed> {
        self.note_landed(project_id, entry).await?;
        self.settle_task(entry);
        Ok(())
    }

    pub(super) fn settle_task(&self, entry: &Entry) {
        if let Some(task_id) = &entry.task_id {
            self.changes.refresh(task_id);
        }
    }

    pub(super) async fn note_landed(&self, project_id: &str, entry: &Entry) -> Result<(), Failed> {
        let number = entry.request.number;
        let said = fields! { "number" => json(number) };
        self.note(
            project_id,
            entry.line(),
            "landed",
            format!("landed:{number}"),
            said,
        )
        .await?;
        Ok(())
    }

    pub(super) async fn notes(&self, entry: &Entry) -> Result<Notes, ReadError> {
        self.notes_on(entry.step()).await
    }

    pub(super) async fn notes_on(&self, subject: String) -> Result<Notes, ReadError> {
        self.read(move |connection| Notes::of(connection, &subject))
            .await
    }

    /// Notes something once, by its id; whether it was new.
    pub(super) async fn note(
        &self,
        project_id: &str,
        subject: String,
        kind: &'static str,
        id: String,
        said: Json,
    ) -> Result<bool, Failed> {
        let project = project_id.to_owned();
        let noting =
            move |writing: &Writing<'_>| note(writing, (&project, &subject), kind, &id, said);
        Ok(self.ledger.write(None, noting).await?)
    }
}

/// One someone asked for changes on since the person asked for its merge. What a host can't say now isn't against it.
async fn objected(entry: &Entry, on: &Read) -> Option<Look> {
    let number = entry.request.number;
    let activity = on.host.activity(&on.repository, number, None).await.ok()?;
    let mut verdicts: Vec<&althar_connectors::model::Review> = Vec::new();
    // Each reviewer's last, in the order they first spoke.
    for review in &activity.reviews {
        let login = &review.author.login;
        match verdicts.iter_mut().find(|one| one.author.login == *login) {
            Some(before) => *before = review,
            None => verdicts.push(review),
        }
    }
    let objecting = verdicts.into_iter().find(|review| {
        review.verdict == Verdict::ChangesRequested && review.at > entry.created_at
    })?;
    let (who, name) = (&objecting.author.login, &on.name);
    let reason = format!("{who} asked for changes on {name} after the person asked.");
    Some(on.over(Now::Objection, reason))
}

pub(super) fn or_null(text: Option<&str>) -> Json {
    text.map_or(Json::Null, Json::from)
}

pub(super) fn json(number: althar_connectors::json::Num) -> Json {
    number.value().into()
}

fn outcome_word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::None => "none",
        Outcome::Running => "running",
        Outcome::Passed => "passed",
        Outcome::Failed => "failed",
    }
}

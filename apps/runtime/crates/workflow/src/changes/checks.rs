//! The checks on a task's pull request, as a look hears them (`pollThrough`'s part of them, packages/runtime/src/workflow/
//! changes/listening.ts): how they ended, once each; run again where one may have failed by chance or for others it waits
//! on (`reruns.rs` asks); and whose what fails is.

use std::collections::HashSet;

use althar_connectors::dates::date_parse;
use althar_connectors::errors::Reason;
use althar_connectors::model::{ChangeRequest, ChangeState, Check, CheckState, RequiredChecks};
use althar_kit::time::span_of;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::check_logs::{LOGS_TO_LEAD, LogRead, log_for_lead, read_log};
use althar_rt_place::code_hosts::checks::{ChecksSum, Outcome, checks_of};
use althar_rt_place::code_hosts::checks_words::{
    CheckFailures, check_failures_in, checks_for_lead, checks_for_lead_alone, checks_spent_for_lead,
};
use althar_rt_read::standing::{FIX_ROUNDS, FixingOn, STUCK_AFTER};
use althar_rt_store::items::Content;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ReadError, content};

use super::heard::{News, line};
use super::look::{Look, Rules};
use super::others::Agent;
use super::records::{Link, Snapshot, json_of};
use super::reruns::Rerun;
use crate::conflicts::rounds::taken;
use crate::conflicts::words::FailedChecks;
use crate::failed::Failed;

/// How long a check run again may take to show it runs before a failure is taken as its result (ADR-041).
pub(super) const RERUN_SHOWS: i64 = 3 * 60_000;

/// Something for the task's lead.
#[derive(Clone, Debug)]
pub(super) struct Part {
    pub text: String,
    /// That its checks failed: kept from it where the failure isn't its to fix now.
    pub of_checks: bool,
}

impl Part {
    pub fn said(text: String) -> Self {
        Self {
            text,
            of_checks: false,
        }
    }

    pub fn of_checks(text: String) -> Self {
        Self {
            text,
            of_checks: true,
        }
    }
}

/// What a look heard of the checks.
pub(super) struct ChecksRead {
    /// How they stand, as the pull request keeps it.
    pub sum: Option<ChecksSum>,
    /// Each, as read now; none where they weren't.
    pub each: Option<Vec<Check>>,
    /// How many times they ended.
    pub revision: i64,
    pub for_lead: Vec<Part>,
    /// Its lead sees them through whoever has looked, started again for it.
    pub alone: bool,
    /// Those that failed, where its lead is told of them now, to see through alone.
    pub failed: Option<FailedChecks>,
    pub rerunning: bool,
    pub happened: bool,
}

impl ChecksRead {
    /// Nothing new of them.
    pub fn as_before(before: &Snapshot) -> Self {
        Self {
            sum: before.checks(),
            each: None,
            revision: before.times("checksRevision"),
            for_lead: Vec::new(),
            alone: false,
            failed: None,
            rerunning: false,
            happened: false,
        }
    }
}

/// Whether how the task's checks end waits for its run, as while its plan still publishes: not for a Ship at its merge stop,
/// which is up and waits on those very checks, so its card shows them as they go.
pub(super) fn checks_wait(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let run: Option<(String, Option<String>)> = first(
        connection,
        "SELECT state, json_extract(parameters, '$.ships.at') AS at FROM runs
            WHERE task_id = ?1 AND (plan_id IS NOT NULL OR json_type(parameters, '$.ships') = 'object')
            ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(run.is_some_and(|(state, at)| state == "running" && at.as_deref() != Some("merge")))
}

/// The failed checks among `counted` that ended before a check they may wait on recovered: one seen failed or cancelled on
/// the same head (`troubled`) that has passed since, its run ending after theirs. A gate that waits on other checks (a merge
/// queue's, say) fails with them, and doesn't run again by itself once they pass on a rerun, the lead's, Althar's or
/// anyone's. Which checks a gate waits on no host says, so only once they are all that is left: every other check on the head
/// passed, or was skipped, none failing, cancelled or still running, which a gate run again then would fail on anew. Only
/// where the host says when each ended; a check that only passed late, never seen in trouble, isn't one it waited on.
pub fn after_others<'c>(
    counted: &[&'c Check],
    all: &[Check],
    troubled: &HashSet<String>,
) -> Vec<&'c Check> {
    let ended = |check: &Check| date_parse(ended_at(check)?);
    let behind: Vec<&Check> = (counted.iter().copied())
        .filter(|check| {
            let Some(at) = ended(check).filter(|_| check.state == CheckState::Failed) else {
                return false;
            };
            all.iter().any(|other| {
                other.name != check.name
                    && troubled.contains(&other.name)
                    && other.state == CheckState::Passed
                    && ended(other).is_some_and(|other| other > at)
            })
        })
        .collect();
    let settled = all.iter().all(|other| {
        let over = [CheckState::Passed, CheckState::Skipped, CheckState::Neutral];
        over.contains(&other.state) || behind.contains(&other)
    });
    if settled { behind } else { Vec::new() }
}

fn runs_of(checks: &[&Check]) -> Vec<String> {
    checks.iter().map(|check| run_of(check)).collect()
}

pub(super) fn ended_at(check: &Check) -> Option<&str> {
    check.completed_at.as_ref()?.as_deref()
}

/// A commit's checks run again after they failed (ADR-041), the latest time: Althar's own once, `rerun:<sha>`, and each the
/// lead asked for after, `rerun:<sha>:<n>`.
#[derive(Clone, Debug)]
pub(crate) struct RanAgain {
    pub at: String,
    /// The host has shown it running: a failure before that is the old one, still showing.
    pub started: bool,
    pub started_id: String,
    /// How its outcome is heard: Althar's own as it always was, each of the lead's apart.
    pub again: String,
    /// The runs it was asked for ([`run_of`]); none where it was kept before Althar kept them.
    ran: Option<Vec<String>>,
}

impl RanAgain {
    /// Whether how `check` ended is still the run before, its new one not shown yet: for as long as that may take, and then what
    /// it shows is its result. Where its host says when each ended, by that; else until any was seen running.
    pub fn is_before(&self, check: &Check, now: i64) -> bool {
        let shows = date_parse(&self.at).is_some_and(|at| now - at <= RERUN_SHOWS);
        let before = match &self.ran {
            Some(ran) if ended_at(check).is_some() => ran.contains(&run_of(check)),
            _ => !self.started,
        };
        shows && before
    }
}

/// One run of a check, by its name and when it ended.
pub(super) fn run_of(check: &Check) -> String {
    format!("{}@{}", check.name, ended_at(check).unwrap_or_default())
}

pub(crate) fn ran_again(
    connection: &Connection,
    link_id: &str,
    sha: &str,
) -> Result<Option<RanAgain>, ReadError> {
    let latest: Option<(String, String, Option<String>)> = first(
        connection,
        "SELECT observed_at AS at, json_extract(payload, '$.id') AS id, json_extract(payload, '$.ran') AS ran FROM observations
            WHERE subject_type = 'external_link' AND subject_id = ?1
              AND kind = 'checks_rerun' AND json_extract(payload, '$.sha') = ?2
            ORDER BY observed_at DESC, rowid DESC LIMIT 1",
        [link_id, sha],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let Some((at, id, ran)) = latest else {
        return Ok(None);
    };
    let started_id = id
        .strip_prefix("rerun:")
        .map_or_else(|| id.clone(), |attempt| format!("rerun-started:{attempt}"));
    let started = super::heard::heard_at(connection, link_id, "checks_rerun_started", &started_id)?;
    let again = if id == format!("rerun:{sha}") {
        ":again".to_owned()
    } else {
        format!(":{id}")
    };
    Ok(Some(RanAgain {
        at,
        started: started.is_some(),
        started_id,
        again,
        ran: ran.and_then(|ran| serde_json::from_str(&ran).ok()),
    }))
}

/// When the checks on a commit began to run, as far as Althar's patience goes: as they first showed so, or, run again since,
/// with that attempt; and whether that is an attempt of its own.
pub(super) fn running_since(
    connection: &Connection,
    link_id: &str,
    sha: &str,
) -> Result<Option<(String, bool)>, ReadError> {
    let running = format!("running:{sha}");
    let since = super::heard::heard_at(connection, link_id, "checks_running", &running)?;
    let Some(since) = since else {
        return Ok(None);
    };
    let rerun: Option<Option<String>> = first(
        connection,
        "SELECT max(observed_at) FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1
              AND kind = 'checks_rerun' AND json_extract(payload, '$.sha') = ?2",
        [link_id, sha],
        |row| row.get(0),
    )?;
    let rerun = rerun.flatten().filter(|rerun| *rerun > since);
    let again = rerun.is_some();
    Ok(Some((rerun.unwrap_or(since), again)))
}

/// The checks seen failed or cancelled on `sha`: in each failure heard on it, and in what was last read of it. Those passing
/// since recovered, and what failed waiting on them may run again.
fn troubled_on(
    connection: &Connection,
    link_id: &str,
    sha: &str,
    before: Option<&ChecksSum>,
) -> Result<HashSet<String>, ReadError> {
    let heard: Vec<String> = rows(
        connection,
        "SELECT payload FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1 AND kind = 'checks'",
        [link_id],
        |row| row.get(0),
    )?;
    let mut troubled = HashSet::new();
    for payload in &heard {
        let Ok(said) = Json::parse(payload) else {
            continue;
        };
        if said.text_of("sha") != Some(sha) {
            continue;
        }
        if let Some(Json::List(list)) = said.get("list") {
            let in_trouble = list
                .iter()
                .filter(|one| matches!(one.text_of("state"), Some("failed" | "cancelled")));
            troubled.extend(in_trouble.filter_map(|one| Some(one.text_of("name")?.to_owned())));
        }
    }
    let last = before.filter(|before| before.sha == sha);
    let last = last
        .and_then(|last| last.list.as_deref())
        .unwrap_or_default();
    let in_trouble = last
        .iter()
        .filter(|one| [CheckState::Failed, CheckState::Cancelled].contains(&one.state));
    troubled.extend(in_trouble.map(|one| one.name.clone()));
    Ok(troubled)
}

/// The checks of a pull request seen red on `sha`, of those its merge is held to as last read, that none seen since passed:
/// what a host that can't say how they stand now would let through.
pub(super) fn red_on(
    connection: &Connection,
    link: &Link,
    sha: &str,
) -> Result<Vec<String>, ReadError> {
    let (seen, last) = (link.seen()?, link.seen()?.checks());
    let mut red: Vec<String> = troubled_on(connection, &link.id, sha, last.as_ref())?
        .into_iter()
        .collect();
    let list = last
        .filter(|last| last.sha == sha)
        .and_then(|last| last.list);
    let list = list.unwrap_or_default();
    red.retain(|name| {
        !(list.iter()).any(|one| one.name == *name && one.state == CheckState::Passed)
    });
    if let Some((rules, ..)) = seen.rules()
        && let RequiredChecks::Named(names) = rules.required_checks
    {
        red.retain(|name| names.contains(name));
    }
    red.sort();
    Ok(red)
}

/// The checks its host requires, where it names them.
fn required_of(rules: Option<&Json>) -> Option<Vec<String>> {
    let required = rules?.get("requiredChecks")?;
    match serde_json::from_str(&required.text()).ok()? {
        RequiredChecks::Named(names) => Some(names),
        RequiredChecks::All | RequiredChecks::Unknown => None,
    }
}

/// How the checks on a head stand, as a look reads them.
struct Reading<'c> {
    /// As its host has them.
    sum: ChecksSum,
    /// As far as those that count go.
    own: ChecksSum,
    counted: CheckFailures,
    required: Option<Vec<String>>,
    each: &'c [Check],
    /// Where Althar has the pull request: its page as last kept, which its host may have moved since.
    url: &'c str,
    reran: Option<RanAgain>,
}

impl<'c> Reading<'c> {
    /// Those that count in a state: its host's required ones, where it names them.
    fn counted_in(&self, state: CheckState) -> Vec<&'c Check> {
        let counts = |check: &&Check| {
            let required = self.required.as_ref();
            required.is_none_or(|required| required.contains(&check.name))
        };
        let there = self.each.iter().filter(|check| check.state == state);
        there.filter(counts).collect()
    }

    /// Whether how they ended is another than was last kept: the same head may fail on an optional check first and on a
    /// required one later, its host's outcome failed both times.
    fn moved_from(&self, before: Option<&ChecksSum>) -> bool {
        let Some(before) = before else {
            return true;
        };
        let was = check_failures_in(before, self.required.as_deref());
        before.sha != self.sum.sha
            || before.outcome != self.sum.outcome
            || was.outcome != self.counted.outcome
            || was.failing != self.counted.failing
            || was.cancelled != self.counted.cancelled
    }

    fn again(&self) -> &str {
        self.reran.as_ref().map_or("", |reran| &reran.again)
    }
}

impl Look<'_> {
    /// The checks on its head, read and heard. Those the host won't show Althar don't stop it hearing the rest: the thread
    /// says so, once a commit, and a change in Althar's hands is the person's, since Althar can't see its checks through
    /// (ADR-041).
    pub(super) async fn checks(
        &self,
        before: &Snapshot,
        now: &ChangeRequest,
        head: &str,
        asked: &[Agent],
        rules: &mut Option<Rules>,
    ) -> Result<ChecksRead, Failed> {
        let mut read = ChecksRead::as_before(before);
        self.take_up_reruns().await?;
        let each = match self.host.checks(self.repository, head, false).await {
            Ok(each) => each,
            Err(error) if matches!(error.reason, Reason::Forbidden | Reason::NotFound) => {
                self.unreadable(head, &error.message).await?;
                return Ok(read);
            }
            Err(error) => return Err(error.into()),
        };
        let sum = checks_of(head, &each);
        // Where its host names the checks it requires, only those failing or cancelled are a failure to see through: an
        // optional one's holds nothing back, so it isn't counted, run again or handed to the lead, and the checks read as
        // passed as far as the rest go, or still running while a required one hasn't reported (#1117). As read where the host
        // doesn't say.
        let required = if sum.outcome == Outcome::Failed {
            let needs = self.rules(before, now, false).await?;
            required_of(rules.insert(needs).kept.as_ref())
        } else {
            None
        };
        let counted = check_failures_in(&sum, required.as_deref());
        // A check run again after it failed is heard again when it ends: once the host has shown it running again, or, one
        // too quick to be seen so, after a while. Until then a failure is the old one.
        let (link, sha) = (self.link.id.clone(), head.to_owned());
        let reran = self
            .read(move |connection| ran_again(connection, &link, &sha))
            .await?;
        let its = Reading {
            own: ChecksSum {
                outcome: counted.outcome,
                failed: counted.failed,
                failing: counted.failing.clone(),
                ..sum.clone()
            },
            sum,
            counted,
            required,
            each: &each,
            url: before.url(),
            reran,
        };
        // Checks still running keep the pull request worth asking about; too long, while Althar sees them through, and the
        // change is the person's. Running again after a rerun, from when they show so.
        if its.own.outcome == Outcome::Running {
            read.happened = true;
            let of_head = || fields! { "sha" => head };
            self.hear("checks_running", format!("running:{head}"), of_head(), None)
                .await?;
            if let Some(reran) = its.reran.as_ref().filter(|reran| !reran.started) {
                let id = reran.started_id.clone();
                self.hear("checks_rerun_started", id, of_head(), None)
                    .await?;
            }
            self.stuck(head).await?;
        }
        let settled = its.reran.as_ref().is_none_or(|reran| {
            let since = date_parse(&reran.at).map(|at| self.of.now() - at);
            reran.started || since.is_some_and(|since| since > RERUN_SHOWS)
        });
        if settled {
            self.run_behind_again(before, now, &its, &mut read).await?;
        }
        let finished = matches!(its.own.outcome, Outcome::Passed | Outcome::Failed);
        let kept_before = before.checks();
        if finished && settled && !read.rerunning && its.moved_from(kept_before.as_ref()) {
            // Advance even when this observation already exists: a previous look may have recorded it and then failed before
            // saving its snapshot. Reusing that observation repairs the snapshot without delivering the result twice.
            read.revision += 1;
            self.ended(now, &its, asked, &mut read).await?;
        }
        // Run again, they are running as far as Althar knows: how they end next is heard, however soon.
        let Reading { mut sum, .. } = its;
        if read.rerunning || !settled {
            sum.outcome = Outcome::Running;
        }
        read.sum = Some(sum);
        read.each = Some(each);
        Ok(read)
    }

    async fn unreadable(&self, head: &str, message: &str) -> Result<(), Failed> {
        let id = format!("unreadable:{head}");
        let (hands, fixing) = self.hands().await?;
        let theirs = hands.seeing || fixing.is_some_and(|fixing| fixing.open);
        let said = line(format!("Can't read the checks on {}.", self.name));
        let of = fields! { "message" => message };
        self.give_up(
            "checks_unreadable",
            id,
            of,
            theirs.then_some("unreadable"),
            said,
        )
        .await
    }

    /// Heard once: its head's checks can't be seen through, the task's from now where they were in Althar's hands (`how`),
    /// and its thread says so.
    async fn give_up(
        &self,
        kind: &'static str,
        id: String,
        payload: Json,
        how: Option<&'static str>,
        said: Content,
    ) -> Result<(), Failed> {
        let (link, system) = (self.link.clone(), self.of.instance.system_id.clone());
        let heard = super::heard::Heard::new(kind, id, payload);
        let hearing = move |writing: &Writing<'_>| {
            let new = super::heard::hear(writing, &system, &link, &heard, None)?;
            if new {
                if let Some(how) = how {
                    taken(writing, &link.task_id, how)?;
                }
                super::heard::show(writing, &link, &said)?;
            }
            Ok::<_, althar_rt_store::ActError>(())
        };
        Ok(self.of.ledger.write(None, hearing).await?)
    }

    /// Checks that have run on a commit too long, while the change is in Althar's hands, make it the person's: the thread
    /// says how long, once (ADR-041). The checks on a lead's fix too, after the person has looked (ADR-070). Each attempt is
    /// given up on once: one run again since is its own.
    async fn stuck(&self, sha: &str) -> Result<(), Failed> {
        let (link, of) = (self.link.id.clone(), sha.to_owned());
        let since = self
            .read(move |connection| running_since(connection, &link, &of))
            .await?;
        let Some((from, again)) = since else {
            return Ok(());
        };
        let ran = date_parse(&from).map_or(0, |from| self.of.now() - from);
        if ran < STUCK_AFTER {
            return Ok(());
        }
        let (hands, fixing) = self.hands().await?;
        if !hands.seeing && !fixing.is_some_and(|fixing| fixing.running) {
            return Ok(());
        }
        let id = if again {
            format!("stuck:{sha}:{from}")
        } else {
            format!("stuck:{sha}")
        };
        let ran = span_of(ran);
        let said = line(format!(
            "The checks on {} are still running after {ran}.",
            self.name
        ));
        self.give_up(
            "checks_stuck",
            id,
            fields! { "sha" => sha },
            Some("stuck"),
            said,
        )
        .await
    }

    /// A check that failed for others it waits on, as a gate on a workflow's run, still fails once they pass on a rerun: its
    /// failure was theirs, so it runs again, once for each attempt that failed so ([`after_others`]), and how it ends is what
    /// is heard of them.
    async fn run_behind_again(
        &self,
        before: &Snapshot,
        now: &ChangeRequest,
        its: &Reading<'_>,
        read: &mut ChecksRead,
    ) -> Result<(), Failed> {
        let open = now.state == ChangeState::Open && now.conflicts != Some(true);
        if its.own.outcome != Outcome::Failed || !open {
            return Ok(());
        }
        let sha = &its.sum.sha;
        let (link, of, kept) = (self.link.id.clone(), sha.clone(), before.checks());
        let troubled = self
            .read(move |connection| troubled_on(connection, &link, &of, kept.as_ref()))
            .await?;
        let candidates = after_others(&its.counted_in(CheckState::Failed), its.each, &troubled);
        if candidates.is_empty() || self.resolving(Some(its.url)).await? {
            return Ok(());
        }
        let mut behind = Vec::new();
        for check in candidates {
            let ended = ended_at(check).unwrap_or_default();
            let id = format!("after:{sha}:{}:{ended}", check.name);
            let payload = fields! { "sha" => sha.as_str() };
            // Kept before it is asked, so each attempt is asked once: an answer lost on the way may still have run it.
            if self.hear("checks_rerun_after", id, payload, None).await? {
                behind.push(check);
            }
        }
        let ran = runs_of(&behind);
        let said = match behind.as_slice() {
            [one] => format!(
                "Running {} on {} again: it failed before the checks it waits on passed.",
                one.name, self.name
            ),
            several => format!(
                "Running {} failed checks on {} again: they failed before the checks they wait on passed.",
                several.len(),
                self.name
            ),
        };
        let again = Rerun {
            id: format!("rerun:{sha}:after:{}", ran.join(",")),
            payload: fields! { "sha" => sha.as_str(), "after" => true, "ran" => ran },
            said,
        };
        if self.rerun(sha, &behind, again).await? {
            (read.happened, read.rerunning) = (true, true);
        }
        Ok(())
    }

    /// How they ended, heard once, with its thread's arrival; and what is done about it.
    async fn ended(
        &self,
        now: &ChangeRequest,
        its: &Reading<'_>,
        asked: &[Agent],
        read: &mut ChecksRead,
    ) -> Result<(), Failed> {
        let (own, sha) = (&its.own, &its.sum.sha);
        let outcome = match own.outcome {
            Outcome::Passed => "passed",
            _ => "failed",
        };
        let id = format!("checks:{sha}:{outcome}:{}{}", read.revision, its.again());
        // One a look heard and never ended is acted on all the same: nobody was told.
        let before = self.known("checks", &id).await?;
        if before == News::Old {
            return Ok(());
        }
        let failed = its.counted_in(CheckState::Failed);
        // The failed checks' logs, read once: the card shows their ends, or why there are none, and the lead is told the same.
        let mut logs: Vec<LogRead> = Vec::new();
        if its.sum.outcome == Outcome::Failed {
            for check in failed.iter().take(LOGS_TO_LEAD) {
                logs.push(read_log(self.host, self.repository, check, false).await);
            }
        }
        let optional = Some(its.counted.optional.clone()).filter(|optional| !optional.is_empty());
        let mut payload = json_of(own);
        if let Some(optional) = optional.clone() {
            payload.set_before("optional", optional, &[]);
        }
        let shown = logs.iter().map(|log| {
            fields! {
                "name" => log.name.as_str(),
                "url" => log.url.clone(),
                "log" => log.log.clone(),
                "missing" => log.missing.clone(),
            }
        });
        let shown: Vec<Json> = shown.collect();
        let arrival = content!(Arrival;
            "source" => self.link.product.as_str(),
            "kind" => "checks",
            "from" => Json::Null,
            "where" => self.name,
            "passed" => its.sum.passed as i64,
            "failed" => own.failed as i64,
            "failing" => own.failing.clone(),
            "optional" if optional,
            "logs" => shown,
            "url" => now.url.as_str(),
        );
        self.hear("checks", id, payload, Some(arrival)).await?;
        read.happened = true;
        if own.failed > 0 {
            self.failed(now, its, &failed, &logs, asked, read).await
        } else {
            self.cancelled(now, its, read).await
        }
    }

    /// A failure its lead is to see through, whether or not the person has looked (ADR-070), is run again once before the
    /// lead is told: it may have failed by chance. Not the checks on a merge a conflict round pushed: the round sees those
    /// through itself. Nor where the pull request conflicts: the lead is asked for both at once, and the merge's checks run
    /// anew.
    async fn failed(
        &self,
        now: &ChangeRequest,
        its: &Reading<'_>,
        failed: &[&Check],
        logs: &[LogRead],
        asked: &[Agent],
        read: &mut ChecksRead,
    ) -> Result<(), Failed> {
        let (sha, failing) = (&its.sum.sha, &its.own.failing);
        let fixing = self.fixing().await?;
        let open = fixing.as_ref().is_some_and(|fixing| fixing.open);
        // Merged or closed, how they end next is nobody's to hear.
        let runs = open && now.state == ChangeState::Open && its.reran.is_none();
        if runs && now.conflicts != Some(true) && !self.resolving(Some(its.url)).await? {
            let which = match failing.len() {
                1 => "a failed check".to_owned(),
                several => format!("{several} failed checks"),
            };
            let again = Rerun {
                id: format!("rerun:{sha}"),
                payload: fields! { "sha" => sha.as_str(), "ran" => runs_of(failed) },
                said: format!("Running {which} on {} again.", self.name),
            };
            if self.rerun(sha, failed, again).await? {
                read.rerunning = true;
                return Ok(());
            }
        }
        let logs: Vec<String> = logs.iter().map(log_for_lead).collect();
        // Its lead sees them through alone, whether or not the person has looked, started again if it must be, and its fix
        // goes up as it pushes (ADR-040, ADR-070). After its tries the change is the person's: its lead says once what it
        // tried. Stopped by the person since the failure came, it isn't told it again; else it is told, if it runs. Another
        // agent at work on them since they failed, it holds back a while, and is told once that is over.
        if let Some(fixing) = fixing.as_ref().filter(|fixing| fixing.open) {
            if self.others_first(sha, asked).await? {
                read.happened = true;
                return Ok(());
            }
            read.alone = true;
            let text = self
                .tell_alone((now, its.url), sha, its.again(), failing, &logs, fixing)
                .await?;
            read.for_lead.push(Part::of_checks(text));
            read.failed = Some(FailedChecks {
                failing: failing.clone(),
                logs,
            });
            return Ok(());
        }
        let stopped = fixing.as_ref().is_some_and(|fixing| fixing.stopped);
        let spent = fixing
            .as_ref()
            .is_some_and(|one| one.given && !one.stopped && one.failed == FIX_ROUNDS + 1);
        if spent {
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "warning",
                "title" => format!("The checks on {} still fail after {FIX_ROUNDS} fixes.", self.name),
            );
            let payload = fields! { "sha" => sha.as_str() };
            let id = format!("spent:{sha}");
            if self.hear("checks_spent", id, payload, Some(said)).await? {
                read.alone = true;
                let tries = FIX_ROUNDS as usize;
                let text = checks_spent_for_lead(failing, self.name, &logs, tries);
                read.for_lead.push(Part::of_checks(text));
                return Ok(());
            }
        }
        if !stopped {
            let text = checks_for_lead(failing, self.name, &logs);
            read.for_lead.push(Part::of_checks(text));
        }
        Ok(())
    }

    /// Keeps that its lead is told its checks failed, as its to see through, and where its branch was then: commits on it not
    /// pushed yet are the person's to push, a fix or not. What it is told. `url` is where Althar has the pull request.
    pub(super) async fn tell_alone(
        &self,
        (now, url): (&ChangeRequest, &str),
        sha: &str,
        again: &str,
        failing: &[String],
        logs: &[String],
        fixing: &FixingOn,
    ) -> Result<String, Failed> {
        let folder = self.of.worktree_of(&self.link.task_id, url).await;
        let branch = match folder.ok().flatten() {
            Some(folder) => self.of.git.commit_of(&folder.path, "HEAD").await.ok(),
            None => None,
        };
        let payload = fields! { "sha" => sha, "branch" => branch };
        self.hear("checks_told", format!("told:{sha}{again}"), payload, None)
            .await?;
        let left = (FIX_ROUNDS - fixing.failed + 1).max(0) as usize;
        let base = Some(now.target.as_str()).filter(|target| !target.is_empty());
        let base = base.unwrap_or(&self.repository.default_branch);
        Ok(checks_for_lead_alone(failing, self.name, logs, left, base))
    }

    /// None failed but some were cancelled, which a host holds a merge on as on a failure: run again once by Althar, whoever
    /// has looked, as the person would on the host (DEV-173). Cancelled again, they are the person's.
    async fn cancelled(
        &self,
        now: &ChangeRequest,
        its: &Reading<'_>,
        read: &mut ChecksRead,
    ) -> Result<(), Failed> {
        // Merged or closed, its checks hold nothing up any more.
        if now.state != ChangeState::Open || its.reran.is_some() {
            return Ok(());
        }
        let cancelled = its.counted_in(CheckState::Cancelled);
        if cancelled.is_empty() || self.resolving(Some(its.url)).await? {
            return Ok(());
        }
        let sha = &its.sum.sha;
        let which = match cancelled.len() {
            1 => "a cancelled check".to_owned(),
            several => format!("{several} cancelled checks"),
        };
        let again = Rerun {
            id: format!("rerun:{sha}"),
            payload: fields! { "sha" => sha.as_str(), "cancelled" => true, "ran" => runs_of(&cancelled) },
            said: format!("Running {which} on {} again.", self.name),
        };
        read.rerunning = self.rerun(sha, &cancelled, again).await?;
        Ok(())
    }
}

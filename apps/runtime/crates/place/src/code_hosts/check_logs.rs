//! A failed check's log, as Althar reads it for the thread's card and for the lead (packages/runtime/src/connections/
//! codeHosts/checkLogs.ts): its end, or all of it, or, where there is none to read, why in plain words, with what the check
//! reported of itself instead. Never nothing: a log that can't be read says so.

use std::collections::HashMap;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::json::Num;
use althar_connectors::model::{Check, CheckState, CodeHost, Repository};
use althar_connectors::products::info_of;
use althar_kit::js::{slice_last, slice_to, trim_end, without_terminal_codes};
use futures_util::StreamExt;
use futures_util::stream;

use super::queue_tests::{
    Compared, FailedTest, JobTests, TESTS_FROM_JOBS, annotated, compare_tests, is_roll_up,
    job_tests, shaped_as_roll_up,
};
use super::queue_words::{
    JobPage, QueueDetail, QueueJob, failing_on_base, passing_on_base, queue_main_line,
};

/// A check's log as it was read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogRead {
    pub name: String,
    /// The check's page, on its host or its CI service's.
    pub url: Option<String>,
    /// Its log, its end or all of it as asked; none where there is none to read.
    pub log: Option<String>,
    /// Why there is no log, in plain words: "GitHub refused (401): Bad credentials". None where there is one.
    pub missing: Option<String>,
    /// What a check with no log reported of itself, where it said more than its summary.
    pub report: Option<String>,
    /// Whether its host keeps a log of it at all: one it keeps failed to be read.
    pub kept: bool,
    /// Whether reading it again may go otherwise: its host was out of reach or busy, rather than refusing.
    pub passing: bool,
}

/// The host's own words after its status, where it said more than the status: ": Bad credentials".
fn said_of(error: &ConnectorFailed) -> String {
    let status = error.status.map(|status| status.to_string());
    if error.message.is_empty() || Some(&error.message) == status.as_ref() {
        String::new()
    } else {
        format!(": {}", error.message)
    }
}

/// Why a log the host keeps couldn't be read, in plain words.
pub fn why_unread(host: &str, error: &ConnectorFailed) -> String {
    if let Some(limit) = error.size_limit {
        let mib = Num(limit as f64 / (1024.0 * 1024.0));
        return format!("Log exceeds the {mib} MiB size cap; use the check URL");
    }
    let status = error.status;
    let status = status.map_or_else(String::new, |status| format!(" ({status})"));
    let said = said_of(error);
    match error.reason {
        // Only a sign-in a second look bore out as no good reaches here (Connections' `guarded`).
        Reason::Unauthorized => {
            format!("{host} refused{status}{said}. Its connection needs signing in again")
        }
        Reason::Forbidden => {
            format!("{host} refused{status}{said}. Its sign-in may not be allowed to read logs")
        }
        Reason::NotFound => format!(
            "{host} no longer has it{status}{said}. Logs are kept for a while, then deleted"
        ),
        Reason::RateLimited => {
            let until = error.retry_at.as_deref();
            let until = until.map_or_else(String::new, |at| format!(", until {at}"));
            format!("{host}'s rate limit was reached{until}")
        }
        Reason::Unreachable => format!("{host} didn't answer{said}"),
        // As the storage a log is sent to refuses its signed address.
        Reason::Rejected => format!("{host} refused it{status}{said}"),
        Reason::InvalidResponse => {
            format!("{host} answered with something Althar couldn't read{status}{said}")
        }
    }
}

/// The host's name, as people say it: GitHub, GitLab.
pub fn host_name(host: &dyn CodeHost) -> &'static str {
    info_of(host.product()).name
}

/// A failed queue, check or branch lookup, without a log-specific explanation for an unrelated API call.
fn lookup_failure(host: &dyn CodeHost, error: &ConnectorFailed) -> String {
    let status = error.status;
    let status = status.map_or_else(String::new, |status| format!(", {status}"));
    let again = error.retry_at.as_deref();
    let again = again.map_or_else(String::new, |at| format!("; retry after {at}"));
    let (host, reason) = (host_name(host), error.reason.as_str());
    format!("{host} ({reason}{status}): {}{again}", error.message)
}

/// A failed check's log, its end or with `whole` all of it, or why there is none: the host refused it, no longer keeps it,
/// or keeps no log of a check another CI service ran, whose own report is read instead.
pub async fn read_log(
    host: &dyn CodeHost,
    repository: &Repository,
    check: &Check,
    whole: bool,
) -> LogRead {
    let name = host_name(host);
    let read = LogRead {
        name: check.name.clone(),
        url: check.url.clone(),
        kept: true,
        ..LogRead::default()
    };
    match host.check_log(repository, check, whole).await {
        Ok(Some(log)) => LogRead {
            log: Some(log),
            ..read
        },
        Ok(None) => {
            let report = match host.check_report(repository, check) {
                Some(report) => report.await.ok().flatten(),
                None => None,
            };
            LogRead {
                missing: Some(format!("{name} keeps no log of it that Althar can read")),
                report,
                kept: false,
                ..read
            }
        }
        Err(error) => LogRead {
            missing: Some(why_unread(name, &error)),
            passing: matches!(error.reason, Reason::Unreachable | Reason::RateLimited),
            ..read
        },
    }
}

/// How many failed checks' logs are read for a lead, or for the coordinator, at once: the rest it reads with
/// `read_check_log`.
pub const LOGS_TO_LEAD: usize = 2;

/// The ends of the logs of the first `most` of these checks that failed, as a lead is told each.
pub async fn failed_logs(
    (host, repository): (&dyn CodeHost, &Repository),
    checks: &[Check],
    most: usize,
) -> Vec<String> {
    let mut logs = Vec::new();
    for check in checks {
        if logs.len() == most {
            break;
        }
        if check.state == CheckState::Failed {
            logs.push(log_for_lead(
                &read_log(host, repository, check, false).await,
            ));
        }
    }
    logs
}

/// What is said of the failed jobs of a queue build whose logs weren't read: how many, and how to read one.
pub fn unread_jobs(more: usize) -> String {
    let (jobs, logs) = if more == 1 {
        ("One more job".to_owned(), "log isn't")
    } else {
        (format!("{more} more jobs"), "logs aren't")
    };
    format!("{jobs} failed, whose {logs} given here: read_check_log (queue: true) reads one.")
}

/// How many lines of a check's whole log the lead reads at once.
const LOG_PAGE: usize = 300;

/// A page of a check's whole log, from a line, or its last page without one, saying where the pages before and after start.
pub fn log_page(log: &str, from_line: Option<f64>, name: &str, on: &str) -> String {
    let lines: Vec<&str> = trim_end(log).split('\n').collect();
    let all = lines.len();
    let last = (all + 1).saturating_sub(LOG_PAGE);
    let from = from_line.map_or(last, |line| line.floor().max(1.0) as usize);
    let from = from.clamp(1, all);
    let to = all.min(from + LOG_PAGE - 1);
    let mut around = String::new();
    if from > 1 {
        let before = from.saturating_sub(LOG_PAGE).max(1);
        around.push_str(&format!("; from_line {before} reads the page before"));
    }
    if to < all {
        let and = if around.is_empty() { "; " } else { ", " };
        around.push_str(&format!("{and}from_line {} reads on", to + 1));
    }
    let page = lines[from - 1..to].join("\n");
    format!("Lines {from} to {to} of {all} of {name}'s log on {on}{around}:\n```\n{page}\n```")
}

/// What the lead is told of a log it was given, or of one it couldn't be: why, and where to look instead.
pub fn log_for_lead(read: &LogRead) -> String {
    let name = &read.name;
    if let Some(log) = &read.log {
        return format!("The end of {name}'s log:\n```\n{log}\n```");
    }
    let page = read.url.as_deref();
    let page = page.map_or_else(String::new, |url| format!(" Its page: {url}"));
    let again = match (read.kept, read.passing) {
        (false, _) => "",
        (true, true) => " read_check_log may read it in a while.",
        (true, false) => {
            " Reading it again with read_check_log would fail the same way: work from what is here, or reproduce the check locally."
        }
    };
    let report = read.report.as_deref();
    let report = report.map_or_else(String::new, |report| {
        format!("\nWhat it reported of itself:\n```\n{report}\n```")
    });
    let missing = read.missing.as_deref().unwrap_or("its host keeps none");
    format!("Althar couldn't read {name}'s log: {missing}.{again}{page}{report}")
}

/// The end of a log as a queue's is given: without its terminal colours, which only stand in the way of reading it, a
/// person's or a lead's.
fn end_of(log: &str) -> String {
    let log = without_terminal_codes(log);
    let lines: Vec<&str> = trim_end(&log).split('\n').collect();
    let last = lines[lines.len().saturating_sub(150)..].join("\n");
    slice_last(&last, 12_000)
}

/// What is read of a build's jobs: each failed one's log's end, read once whether for its tests or to give it.
struct Reading<'a> {
    host: &'a dyn CodeHost,
    repository: &'a Repository,
    /// By the check's id and name.
    logs: tokio::sync::Mutex<HashMap<(String, String), LogRead>>,
}

fn key_of(check: &Check) -> (String, String) {
    (check.id.clone(), check.name.clone())
}

impl Reading<'_> {
    async fn log_of(&self, check: &Check) -> LogRead {
        if let Some(known) = self.logs.lock().await.get(&key_of(check)) {
            return known.clone();
        }
        let mut read = read_log(self.host, self.repository, check, false).await;
        read.log = read.log.as_deref().map(end_of);
        let mut logs = self.logs.lock().await;
        logs.insert(key_of(check), read.clone());
        read
    }

    async fn tests_of_one(&self, check: &Check) -> JobTests {
        let annotated = annotated(self.host, self.repository, check).await;
        if annotated.as_ref().is_some_and(|tests| !tests.is_empty()) {
            return job_tests(annotated, None);
        }
        let read = self.log_of(check).await;
        job_tests(annotated, read.log.as_deref())
    }

    /// The first jobs' tests, a few at a time, in their order.
    async fn tests_of(&self, checks: &[&Check]) -> Vec<JobTests> {
        let first = checks.iter().take(TESTS_FROM_JOBS);
        let asked = first.map(|check| self.tests_of_one(check));
        let asked: Vec<_> = asked.collect();
        stream::iter(asked).buffered(LOGS_TO_LEAD).collect().await
    }
}

/// How the default branch's latest commit stands on what the queue's build failed.
#[derive(Default)]
struct OnBase {
    main: String,
    too: Vec<String>,
    passed: Vec<String>,
    tests: Vec<FailedTest>,
    /// Every check on it finished and every failure's tests read: a test not among them doesn't fail there.
    settled: bool,
}

async fn on_base(reading: &Reading<'_>, failing: &[String]) -> Result<OnBase, ConnectorFailed> {
    let (host, repository) = (reading.host, reading.repository);
    let base = &repository.default_branch;
    let tip = host.branch_head(repository, base).await?;
    let checks = host.checks(repository, &tip, true).await?;
    let failed = checks
        .iter()
        .filter(|check| check.state == CheckState::Failed);
    let broken: Vec<&Check> = failed.collect();
    let tests = reading.tests_of(&broken).await;
    let going = |check: &Check| matches!(check.state, CheckState::Queued | CheckState::Running);
    let base = format!("{base} ({})", slice_to(&tip, 7));
    Ok(OnBase {
        main: queue_main_line(&base, failing, &checks),
        too: failing_on_base(failing, &checks),
        passed: passing_on_base(failing, &checks),
        settled: !checks.is_empty()
            && !checks.iter().any(going)
            && broken.len() <= TESTS_FROM_JOBS
            && tests.iter().all(|one| one.read),
        tests: tests.into_iter().flat_map(|one| one.tests).collect(),
    })
}

/// The build a queue took a pull request out of, as its host names it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Build<'a> {
    pub sha: Option<&'a str>,
    /// Why its host couldn't say which it was.
    pub unread: Option<&'a str>,
    /// The host named the build without confirming it (`queueUnconfirmed`).
    pub unconfirmed: bool,
}

/// What the queue's build failed: its jobs on its merge-group commit, the ends of a few of their logs ([`LOGS_TO_LEAD`])
/// and how many more failed, and the repository's default branch at its latest commit on the same jobs (not the pull
/// request's target). A failed lookup retains its exact reason; it never turns into an empty or successful check listing.
pub async fn queue_detail_of(
    host: &dyn CodeHost,
    repository: &Repository,
    build: Build<'_>,
) -> QueueDetail {
    let unavailable = |why: String| QueueDetail {
        queue_sha: build.sha.map(str::to_owned),
        logs: vec![why],
        ..QueueDetail::default()
    };
    let Some(sha) = build.sha else {
        let unidentified =
            "The host didn't identify the merge-queue build, so its failed jobs can't be read.";
        return unavailable(build.unread.unwrap_or(unidentified).to_owned());
    };
    let checks = match host.checks(repository, sha, true).await {
        Ok(checks) => checks,
        Err(error) => {
            let why = lookup_failure(host, &error);
            return unavailable(format!("Couldn't read the queue build's checks: {why}."));
        }
    };
    let reading = Reading {
        host,
        repository,
        logs: Default::default(),
    };
    let failed: Vec<&Check> = (checks.iter())
        .filter(|check| check.state == CheckState::Failed)
        .collect();
    let failing: Vec<String> = failed.iter().map(|check| check.name.clone()).collect();
    let evidence = reading.tests_of(&failed).await;
    let base = &repository.default_branch;
    let compared = match on_base(&reading, &failing).await {
        Ok(compared) => compared,
        Err(error) => OnBase {
            main: format!(
                "Couldn't compare with {base}'s latest commit: {}.",
                lookup_failure(host, &error)
            ),
            ..OnBase::default()
        },
    };
    let whose = Whose {
        roll_ups: roll_ups(host, repository, &failed, &evidence).await,
        failed: &failed,
        evidence: &evidence,
        compared: &compared,
    };
    let (on_base_too, passed_on_base) = whose.told(build.unconfirmed);
    let tests_on_base = whose.tests_on_base();
    let mut main = compared.main.clone();
    if !tests_on_base.is_empty() {
        let fails = match tests_on_base.len() {
            1 => "Its failing test fails".to_owned(),
            several => format!("{several} of its failing tests fail"),
        };
        main.push_str(&format!(
            " {fails} the same way on {base}'s latest commit too."
        ));
    }
    // Only a few logs are given, as on every other path that tells of failed checks: first those of jobs the default branch
    // passes, which name the pull request, then those it hasn't reported on, then those it fails too.
    let mut to_read = failed.clone();
    to_read.sort_by_key(|check| {
        if passed_on_base.contains(&check.name) {
            0
        } else if on_base_too.contains(&check.name) {
            2
        } else {
            1
        }
    });
    let mut reads = Vec::new();
    for check in to_read.iter().take(LOGS_TO_LEAD) {
        reads.push(reading.log_of(check).await);
    }
    let mut logs: Vec<String> = reads.iter().map(given).collect();
    let more = failed.len() - reads.len();
    if more > 0 {
        logs.push(unread_jobs(more));
    }
    let titles = evidence
        .iter()
        .flat_map(|one| one.tests.iter().map(|test| &test.title));
    QueueDetail {
        queue_sha: Some(sha.to_owned()),
        tests: each_once(titles),
        tests_on_base,
        unconfirmed: build.unconfirmed,
        logs,
        main: Some(main),
        jobs: reads.into_iter().map(job_of).collect(),
        pages: (failed.iter())
            .map(|check| JobPage {
                name: check.name.clone(),
                url: check.url.clone(),
            })
            .collect(),
        failing,
        on_base_too,
        passed_on_base,
    }
}

/// A queue's log as the lead is given it, with its page.
fn given(read: &LogRead) -> String {
    let words = log_for_lead(read);
    match (&read.log, &read.url) {
        (Some(_), Some(url)) => format!("{words} Its page: {url}"),
        _ => words,
    }
}

fn job_of(read: LogRead) -> QueueJob {
    QueueJob {
        name: read.name,
        url: read.url,
        tail: read.log,
        missing: read.missing,
    }
}

fn each_once<'t>(texts: impl IntoIterator<Item = &'t String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for text in texts {
        if !kept.contains(text) {
            kept.push(text.clone());
        }
    }
    kept
}

/// Which of the failed jobs, by their places, are roll-ups of the others. Its workflow file is read only for a job its run
/// already shows failing as a roll-up does.
async fn roll_ups(
    host: &dyn CodeHost,
    repository: &Repository,
    failed: &[&Check],
    evidence: &[JobTests],
) -> Vec<usize> {
    let first = failed.iter().take(TESTS_FROM_JOBS);
    let steps = first.map(|check| async move {
        match host.check_steps(repository, check) {
            Some(steps) => steps.await.ok().flatten(),
            None => None,
        }
    });
    let steps: Vec<_> = steps.collect();
    let steps: Vec<_> = stream::iter(steps).buffered(LOGS_TO_LEAD).collect().await;
    let mut found = Vec::new();
    for (index, steps) in steps.iter().enumerate() {
        let check = failed[index];
        let others = failed
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index);
        let others: Vec<&Check> = others.map(|(_, other)| *other).collect();
        if !shaped_as_roll_up(check, &others, evidence.get(index), steps.as_deref()) {
            continue;
        }
        let Some(asked) = host.check_workflow(repository, check) else {
            continue;
        };
        let workflow = asked.await.ok().flatten();
        if workflow.is_some_and(|workflow| is_roll_up(check, &others, &workflow.text)) {
            found.push(index);
        }
    }
    found
}

/// Whose each failure is. By its tests where they were read, under whatever name the default branch's own CI gives the job:
/// every one failing the same way there too, the branch's; any that doesn't, the pull request's where the branch passes the
/// job, fails it otherwise, or has finished every check and failed none of them. Else by name, as the branch reports it.
struct Whose<'a> {
    failed: &'a [&'a Check],
    evidence: &'a [JobTests],
    compared: &'a OnBase,
    roll_ups: Vec<usize>,
}

impl Whose<'_> {
    fn tests_on(&self, index: usize) -> &[FailedTest] {
        self.evidence.get(index).map_or(&[], |one| &one.tests)
    }

    // A test matched by name alone, from a log, is neither the branch's nor new: it decides nothing.
    fn on_main(&self, test: &FailedTest) -> bool {
        let mut there = self.compared.tests.iter();
        there.any(|other| compare_tests(test, other) == Compared::Same)
    }

    fn has_new(&self, index: usize) -> bool {
        self.tests_on(index).iter().any(|test| {
            let mut there = self.compared.tests.iter();
            there.all(|other| compare_tests(test, other) == Compared::Different)
        })
    }

    fn is_mains(&self, index: usize) -> bool {
        let tests = self.tests_on(index);
        (!tests.is_empty() && tests.iter().all(|test| self.on_main(test)))
            || (self.compared.too.contains(&self.failed[index].name)
                && !self.has_new(index)
                && !self.roll_ups.contains(&index))
    }

    /// The names of those the default branch fails too, and of those that are the pull request's. On a build the host didn't
    /// confirm, nothing is the pull request's: the person hears so, and its lead isn't asked.
    fn told(&self, unconfirmed: bool) -> (Vec<String>, Vec<String>) {
        let all = 0..self.failed.len();
        let mains: Vec<bool> = all.clone().map(|index| self.is_mains(index)).collect();
        // A roll-up of the other failures follows them: the branch's where they all are, never the pull request's by itself.
        let rolls = |index: usize| self.roll_ups.contains(&index);
        let theirs =
            !self.roll_ups.is_empty() && all.clone().all(|index| mains[index] || rolls(index));
        let name = |index: usize| self.failed[index].name.clone();
        let too = all
            .clone()
            .filter(|index| mains[*index] || (theirs && rolls(*index)));
        let too = too.map(name).collect();
        let own = all.filter(|index| {
            let index = *index;
            let (compared, own) = (self.compared, &self.failed[index].name);
            !unconfirmed
                && !mains[index]
                && !rolls(index)
                && (compared.passed.contains(own)
                    || (self.has_new(index) && (compared.too.contains(own) || compared.settled)))
        });
        (too, own.map(name).collect())
    }

    fn tests_on_base(&self) -> Vec<String> {
        let tests = (0..self.failed.len()).flat_map(|index| self.tests_on(index));
        let there = tests.filter(|test| self.on_main(test));
        each_once(there.map(|test| &test.title))
    }
}

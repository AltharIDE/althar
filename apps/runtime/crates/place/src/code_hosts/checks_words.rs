//! What Althar says of a pull request's checks (packages/runtime/src/connections/codeHosts/pullRequestWords.ts): to its
//! lead, as they fail and it is to see them through, and on its card, where they are the person's. And which failures
//! count, of the checks its host requires (`checkFailuresIn`, packages/contracts/src/attention/standing.ts).

use althar_connectors::model::CheckState;
use althar_kit::js::slice_to;

use super::checks::{ChecksSum, Outcome};

/// A head's checks that failed or were cancelled, those its host requires apart from the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckFailures {
    pub failing: Vec<String>,
    pub failed: usize,
    pub cancelled: Vec<String>,
    /// Failed or cancelled, but not required: nothing in the way (#1117).
    pub optional: Vec<String>,
    /// The head's outcome as far as the checks that count go: running where only others failed and a required one is still to
    /// report.
    pub outcome: Outcome,
}

/// A head's checks that failed or were cancelled, by the checks its host requires (`required`, none where it doesn't say,
/// and every check counts), and its outcome as far as those go: passed where the host's outcome failed only on others.
pub fn check_failures_in(checks: &ChecksSum, required: Option<&[String]>) -> CheckFailures {
    let counts = |name: &String| required.is_none_or(|required| required.contains(name));
    let listed = checks.list.as_deref().unwrap_or_default();
    let cancelled_all = listed
        .iter()
        .filter(|check| check.state == CheckState::Cancelled);
    let cancelled_all: Vec<&String> = cancelled_all.map(|check| &check.name).collect();
    let failing: Vec<String> = (checks.failing.iter())
        .filter(|name| counts(name))
        .cloned()
        .collect();
    let failed = required.map_or(checks.failed, |_| failing.len());
    let cancelled: Vec<String> = (cancelled_all.iter())
        .filter(|name| counts(name))
        .map(|name| (*name).clone())
        .collect();
    let mut optional: Vec<String> = Vec::new();
    for name in checks.failing.iter().chain(cancelled_all) {
        if !counts(name) && !optional.contains(name) {
            optional.push(name.clone());
        }
    }
    let mut required = required.unwrap_or_default().iter();
    let missing = required.any(|name| !listed.iter().any(|check| check.name == *name));
    let outcome = if checks.outcome == Outcome::Failed && failed == 0 && cancelled.is_empty() {
        if missing {
            Outcome::Running
        } else {
            Outcome::Passed
        }
    } else {
        checks.outcome
    };
    CheckFailures {
        failing,
        failed,
        cancelled,
        optional,
        outcome,
    }
}

/// A head's checks, in a line.
pub fn checks_line(sum: &ChecksSum) -> String {
    if sum.total == 0 {
        return "No checks have run.".to_owned();
    }
    let failing = if sum.failing.is_empty() {
        String::new()
    } else {
        format!(" (failed: {})", sum.failing.join(", "))
    };
    let (passed, failed, running) = (sum.passed, sum.failed, sum.running);
    format!("Checks: {passed} passed, {failed} failed, {running} running{failing}.")
}

/// What the lead reads of its failed checks: which, the ends of their logs, and what to do.
fn failed_for_lead(first: String, logs: &[String], rest: &[String]) -> String {
    let parts = [&[first], logs, rest].concat();
    parts.join("\n\n")
}

/// What the lead is told when its checks fail: which, the ends of their logs, and what to do.
pub fn checks_for_lead(failing: &[String], name: &str, logs: &[String]) -> String {
    failed_for_lead(
        format!("Checks failed on {name}: {}.", failing.join(", ")),
        logs,
        &["Fix what broke and commit it, then push it with push_to_pull_request. Or, if it isn’t the task’s to fix, say why. Read more with read_checks (tail, search, full log file, annotations and artifacts). read_check_log reads the whole of a check’s log, where its end doesn’t show the cause.".to_owned()],
    )
}

/// What the lead is told when the checks fail on its open pull request, whether or not the person has looked (ADR-040,
/// ADR-070): the checks are its to see through, it decides what broke them, a fix goes up as it pushes, and how many tries
/// are left before the change is the person's.
pub fn checks_for_lead_alone(
    failing: &[String],
    name: &str,
    logs: &[String],
    left: usize,
    base: &str,
) -> String {
    let ways = [
        "Their checks are yours to see through, without the person: work out what broke them, then".to_owned(),
        "- where this change broke them, fix it and commit it, then call push_to_pull_request, which pushes a fix for failing checks at once, and the checks run again;".to_owned(),
        "- where one failed by chance (a flaky test, a runner that went away), run it again with rerun_check, once;".to_owned(),
        format!("- where it is broken on {base}, or fails for a reason that has nothing to do with this change, as when the same check fails the same way on {base}'s latest commit (read_default_branch_checks shows its checks): change nothing on the branch to work around it, and call hand_checks_to_person with one short line saying so, such as \"Fails on {base} too: test times out in limit.test.ts\", and what would fix it;"),
        "- where it needs the person to decide, call hand_checks_to_person with what they are to decide.".to_owned(),
    ];
    let tries = if left <= 1 {
        "This is the last try before the change goes to the person.".to_owned()
    } else {
        format!("You have {left} tries before the change goes to the person.")
    };
    failed_for_lead(
        format!("Checks failed on {name}: {}.", failing.join(", ")),
        logs,
        &[
            ways.join("\n"),
            format!(
                "{tries} Read more with read_checks (tail, search, full log file, annotations and artifacts). read_check_log reads the whole of a check's log, where its end doesn't show the cause."
            ),
        ],
    )
}

/// What the lead is told when the checks fail again after its last try (ADR-070): the change is the person's, and it says
/// what it tried and why they still fail, rather than trying again.
pub fn checks_spent_for_lead(
    failing: &[String],
    name: &str,
    logs: &[String],
    tries: usize,
) -> String {
    failed_for_lead(
        format!("Checks failed on {name} again: {}.", failing.join(", ")),
        logs,
        &[format!(
            "That was the last of your {tries} tries, so the change goes to the person now. Don't change the branch: call hand_checks_to_person with what you tried and why the checks still fail, in a line or two."
        )],
    )
}

fn or_checks(failing: &[String]) -> String {
    if failing.is_empty() {
        "checks".to_owned()
    } else {
        failing.join(", ")
    }
}

/// What the lead is told when its turn ends with the checks it was to see through still failing, and nothing done with them
/// (ADR-070): no fix pushed, no rerun, no line for the person. Once.
pub fn checks_unsettled_for_lead(name: &str, failing: &[String]) -> String {
    format!(
        "Your turn ended, but the checks on {name} still fail ({}), and you haven't pushed a fix, run them again or brought them to the person. Do one of those now: push_to_pull_request for a fix you've committed, rerun_check for one that failed by chance, or hand_checks_to_person with a line on why they're the person's. Ending your turn again without one, the change goes to the person with only that they still fail.",
        or_checks(failing)
    )
}

/// What the lead is told, started again, when its agent went on its own after it was told the checks it was to see through
/// failed, before it did anything with them (ADR-070). Once.
pub fn checks_gone_for_lead(name: &str, failing: &[String]) -> String {
    format!(
        "Your agent stopped on its own before you dealt with the checks on {name}, which still fail ({}). Do one of these now: push_to_pull_request for a fix you've committed, rerun_check for one that failed by chance, or hand_checks_to_person with a line on why they're the person's. If your agent stops again first, the change goes to the person with only that they still fail.",
        or_checks(failing)
    )
}

/// Why the checks that fail on a change are the person's, as its card says, where its lead ended its turns, or its agent
/// stopped on its own (`gone`), without a fix or a reason.
pub fn unsettled_line(failing: &[String], gone: bool) -> String {
    let how = if gone {
        "the lead's agent stopped"
    } else {
        "the lead stopped"
    };
    format!("{}, and {how}. Tell it what to do.", failing_words(failing))
}

/// Why the checks that fail on a change are the person's, as its card says, where Althar couldn't tell its lead they
/// failed.
pub fn unreached_line(failing: &[String]) -> String {
    let failing = failing_words(failing);
    format!("{failing}, and Althar couldn't tell the lead. Tell it what to do.")
}

/// Checks that still fail: the one by its name, or how many.
fn failing_words(failing: &[String]) -> String {
    match failing {
        [] => "Checks still fail".to_owned(),
        [one] => format!("{one} still fails"),
        several => format!("{} checks still fail", several.len()),
    }
}

/// The checks on the default branch's latest commit, as `read_default_branch_checks` tells the lead (ADR-070).
pub fn base_checks_for_lead(sum: &ChecksSum, base: &str, logs: &[String]) -> String {
    let sha = slice_to(&sum.sha, 7);
    base_checks(sum, base, &format!("{base}'s latest commit, {sha}"), logs)
}

/// The checks at the end of a branch others build on, called `on`: how many went how, each, and the logs read of them.
pub fn base_checks(sum: &ChecksSum, base: &str, on: &str, logs: &[String]) -> String {
    let stand = if sum.total == 0 {
        format!(
            "none have run. Some repositories run their checks on pull requests only, so this says nothing of whether {base} is broken."
        )
    } else {
        let (passed, failed, running) = (sum.passed, sum.failed, sum.running);
        format!("{passed} passed, {failed} failed, {running} running.")
    };
    let mut parts = vec![format!("The checks on {on}: {stand}")];
    if sum.total > 0 {
        let each = sum.list.iter().flatten().map(|check| {
            let summary = check.summary.as_deref();
            let summary = summary.map_or_else(String::new, |summary| format!(" ({summary})"));
            format!("- {}: {}{summary}", check.name, check.state.as_str())
        });
        parts.push(each.collect::<Vec<_>>().join("\n"));
    }
    parts.extend(logs.iter().cloned());
    parts.join("\n\n")
}

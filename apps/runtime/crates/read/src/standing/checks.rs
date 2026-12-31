//! Where the checks on a task's pull requests stand for its card, read from the record each time (packages/runtime/src/
//! workflow/changes/listening.ts): whether Althar sees them through (`handsOf`), whose the failed ones are (`fixesOf`,
//! ADR-070), and whether they are still to appear (checksAppear.ts there) or ran too long (`ranTooLong`,
//! packages/runtime/src/read/queries/standing.ts).

use std::collections::HashMap;

use althar_kit::js::date_parse;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;
use serde_json::Value;

use super::facts::Facts;
use crate::json::{parse, text, text_or_none};

const MINUTE: i64 = 60_000;
/// How long after a push its checks may take to show.
pub const APPEAR: i64 = MINUTE;
/// How long the look that heard checks fail has to tell the lead before the card says nobody is on them.
const TOLD: i64 = MINUTE;
/// How long a lead holds back from failed checks while another agent is at work on its pull request.
pub const OTHERS_WAIT: i64 = 20 * MINUTE;
/// How long checks run before Althar no longer sees them through.
pub const STUCK_AFTER: i64 = 45 * MINUTE;
/// How many fixes a lead has for a run of failures.
pub const FIX_ROUNDS: i64 = 3;

/// Whether the repository's pull requests, `l`'s included, have had checks before: one with none never will.
const HAS_CHECKS: &str = "EXISTS (SELECT 1 FROM external_links e JOIN observations c ON c.subject_type = 'external_link' AND c.subject_id = e.id
                AND c.kind = 'checks' WHERE e.project_id = l.project_id AND e.kind = 'change'
                AND json_extract(e.snapshot, '$.repository') = json_extract(l.snapshot, '$.repository')) AS has_checks";

/// The later of two times on record.
fn later(a: Option<&str>, b: Option<&str>) -> Option<String> {
    let at = |time: Option<&str>| time.and_then(date_parse).unwrap_or(0);
    (if at(b) > at(a) { b } else { a }).map(str::to_owned)
}

/// Whether Althar sees a task's checks through (ADR-040): its run ended well, a pull request of it is open, and the person
/// hasn't taken it up since.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hands {
    pub seeing: bool,
    pub running: bool,
}

pub fn hands_of(facts: &Facts<'_>, task_id: &str) -> Result<Hands, ReadError> {
    // Its checks' outcome, when its run ended, when it was pushed, how often it failed since, and whether it has any.
    type Found = (Option<String>, String, Option<String>, i64, bool);
    let found: Vec<Found> = rows(
        facts.connection,
        &format!(
            "SELECT
              -- What the checks of its head say: those of a head before it, which a push has left behind, say nothing.
              CASE WHEN json_extract(l.snapshot, '$.checks.sha') = json_extract(l.snapshot, '$.headSha')
                THEN json_extract(l.snapshot, '$.checks.outcome') END AS outcome,
              r.ended_at,
              (SELECT max(p.observed_at) FROM observations p WHERE p.subject_type = 'external_link' AND p.subject_id = l.id
                AND p.kind = 'pushed') AS pushed_at,
              -- By commit: one run again after it failed is still one failure. A fix that brought them green starts the count
              -- again.
              (SELECT count(DISTINCT json_extract(o.payload, '$.sha')) FROM observations o WHERE o.subject_type = 'external_link'
                AND o.subject_id = l.id AND o.kind = 'checks' AND json_extract(o.payload, '$.outcome') = 'failed'
                AND coalesce(json_extract(o.payload, '$.failed'), 1) > 0
                AND o.observed_at >= max(r.ended_at, coalesce((SELECT max(p.observed_at) FROM observations p
                  WHERE p.subject_type = 'external_link' AND p.subject_id = l.id AND p.kind = 'checks'
                  AND json_extract(p.payload, '$.outcome') = 'passed'), ''))) AS failed,
              {HAS_CHECKS}
            FROM tasks k JOIN external_links l ON l.task_id = k.id AND l.kind = 'change'
            -- The run whose end it came back from: its plan's, or, for a next pull request, the Ship that opened it.
            JOIN runs r ON r.id = (SELECT id FROM runs WHERE task_id = k.id AND (plan_id IS NOT NULL OR created_at <= l.created_at)
              ORDER BY created_at DESC, rowid DESC LIMIT 1)
            WHERE k.id = ?1 AND k.state = 'open' AND r.state = 'succeeded'
              AND r.ended_at IS NOT NULL AND (k.seen_at IS NULL OR k.seen_at < r.ended_at)
              AND l.state = 'open' AND l.listening = 1
              -- Nor once the person has said anything on the task since, or stopped its lead: it is theirs.
              AND NOT EXISTS (SELECT 1 FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id JOIN threads h ON h.id = i.thread_id
                WHERE h.task_id = k.id AND a.kind = 'person' AND i.accepted_at >= r.ended_at)
              AND NOT EXISTS (SELECT 1 FROM observations o WHERE o.subject_type = 'external_link' AND o.subject_id = l.id
                AND o.kind = 'taken' AND o.observed_at >= r.ended_at)"
        ),
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    )?;
    let given = found
        .iter()
        .any(|(_, _, _, failed, _)| *failed > FIX_ROUNDS);
    let mut running = false;
    for (outcome, ended, pushed, _, has_checks) in &found {
        let outcome = outcome.as_deref().unwrap_or("none");
        let since = later(Some(ended), pushed.as_deref());
        // Asked whatever they did: the card is worked out again once their moment to show is over.
        let appearing = facts.is_within(since.as_deref(), APPEAR);
        running |= outcome == "running" || (outcome == "none" && *has_checks && appearing);
    }
    Ok(Hands {
        seeing: !found.is_empty() && !given,
        running,
    })
}

/// Where the checks that failed on a task's open pull requests stand, whether or not the person has looked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fixing {
    /// The checks on its lead's fix run.
    pub running: bool,
    /// Failing, and its lead is told or at them.
    pub with_lead: bool,
    /// Failing, and nobody told its lead.
    pub untold: bool,
    /// Its lead's to see through, and not untold.
    pub on_it: bool,
    /// Why they are the person's.
    pub why: Option<String>,
    /// Checks that fail now go to its lead once they end.
    pub failures_go: bool,
}

/// Where the checks that failed on one of a task's open pull requests stand, as listening to it goes by.
#[derive(Clone, Debug, PartialEq)]
pub struct FixingOn {
    pub link_id: String,
    /// How many commits' checks failed in this run of failures.
    pub failed: i64,
    /// Its tries are spent.
    pub given: bool,
    /// Its lead's to see through.
    pub open: bool,
    /// The person stopped it since the latest failure's commit was first seen, or Althar gave its checks up.
    pub stopped: bool,
    /// They fail on its head now.
    pub failing: bool,
    /// The person said something on the task since its head's checks were first seen.
    pub spoken: bool,
    /// Failing on its head and its lead's, with no turn that took up a message saying so.
    pub unreached: bool,
    /// The thread such a message still waits on: told all the same, where a session of it runs.
    pub told_on: Option<String>,
    /// When the run's checks first failed.
    pub failed_since: Option<String>,
    /// Since when an ask of another agent is about a failure its lead hasn't started on.
    pub asks_from: Option<String>,
    /// The heads someone else pushed since its lead last took the failures up.
    pub others: Vec<String>,
    /// When its lead first held back in the run for another agent.
    pub waited_from: Option<String>,
    /// The person spoke to the lead since it held back.
    pub spoke_since_wait: bool,
    /// Its lead holds back from its head's.
    pub waiting: bool,
    /// The checks on its lead's fix run.
    pub running: bool,
    /// Checks that fail on its head now go to its lead once they end.
    pub goes: bool,
    /// They would be its lead's to see through as they end, that failure counted, so Althar runs them again first.
    pub again: bool,
    /// Why they are the person's.
    pub why: Option<String>,
    /// Unreached for longer than the look that heard them has to tell the lead.
    untold: bool,
}

struct Link {
    id: String,
    snapshot: Value,
    created_at: String,
    ended_at: Option<String>,
    pushed_at: Option<String>,
    has_checks: bool,
    spoken_at: Option<String>,
}

/// What Althar noted of a pull request.
struct Said {
    kind: String,
    at: String,
    sha: Option<String>,
    outcome: Option<String>,
    failed: Option<i64>,
    how: Option<String>,
    why: Option<String>,
    id: Option<String>,
}

impl Said {
    fn is(&self, kind: &str) -> bool {
        self.kind == kind
    }

    fn fails(&self) -> bool {
        self.is("checks")
            && self.outcome.as_deref() == Some("failed")
            && self.failed.unwrap_or(1) > 0
    }

    fn of(&self, sha: Option<&str>) -> bool {
        self.sha.as_deref() == sha
    }

    fn named(&self, id: &str) -> bool {
        self.id.as_deref() == Some(id)
    }

    fn starts(&self, id: &str) -> bool {
        self.id.as_deref().is_some_and(|own| own.starts_with(id))
    }
}

/// All of a task's together, as its card says them.
pub fn fixing(facts: &Facts<'_>, task_id: &str) -> Result<Fixing, ReadError> {
    let mut all = Fixing::default();
    for one in fixing_each(facts, task_id)? {
        let untold = one.unreached && one.untold;
        all.running |= one.running;
        all.with_lead |= one.open && one.failing && !untold;
        all.untold |= untold;
        all.on_it |= one.open && !untold;
        all.failures_go |= one.goes;
        all.why = all.why.or(one.why);
    }
    Ok(all)
}

/// Each open pull request of an open task that Althar listens to (`fixesOf`).
pub fn fixing_each(facts: &Facts<'_>, task_id: &str) -> Result<Vec<FixingOn>, ReadError> {
    let links = rows(
        facts.connection,
        &format!(
            "SELECT l.id, l.snapshot, l.created_at,
              (SELECT ended_at FROM runs WHERE task_id = k.id AND (plan_id IS NOT NULL OR created_at <= l.created_at)
                ORDER BY created_at DESC, rowid DESC LIMIT 1) AS ended_at,
              (SELECT max(p.observed_at) FROM observations p WHERE p.subject_type = 'external_link' AND p.subject_id = l.id
                AND p.kind = 'pushed') AS pushed_at,
              (SELECT max(i.accepted_at) FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id JOIN threads h ON h.id = i.thread_id
                WHERE h.task_id = k.id AND a.kind = 'person') AS spoken_at,
              {HAS_CHECKS}
            FROM tasks k JOIN external_links l ON l.task_id = k.id AND l.kind = 'change'
            WHERE k.id = ?1 AND k.state = 'open' AND l.state = 'open' AND l.listening = 1"
        ),
        [task_id],
        |row| {
            Ok(Link {
                id: row.get(0)?,
                snapshot: parse(&row.get::<_, String>(1)?),
                created_at: row.get(2)?,
                ended_at: row.get(3)?,
                pushed_at: row.get(4)?,
                spoken_at: row.get(5)?,
                has_checks: row.get(6)?,
            })
        },
    )?;
    links.iter().map(|link| fixing_on(facts, link)).collect()
}

/// A run of failures counts, by commit, from the end of its plan's run, the person's last push, or the checks last passing,
/// whichever came last. It is its lead's to see through while it has tries left, unless its lead brought the latest failure
/// to the person, or the person stopped or interrupted it since that commit's checks were first seen: that failure doesn't
/// wake it again, one on a new commit does.
fn fixing_on(facts: &Facts<'_>, link: &Link) -> Result<FixingOn, ReadError> {
    let said = rows(
        facts.connection,
        "SELECT kind, observed_at AS at, json_extract(payload, '$.sha') AS sha, json_extract(payload, '$.outcome') AS outcome,
                  json_extract(payload, '$.failed') AS failed,
                  json_extract(payload, '$.how') AS how, json_extract(payload, '$.why') AS why, json_extract(payload, '$.id') AS ref
                FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1
                  AND kind IN ('checks', 'checks_running', 'taken', 'checks_handed', 'pushed', 'checks_stuck', 'checks_unreadable', 'checks_rerun',
                    'checks_waiting', 'checks_told')
                ORDER BY observed_at, rowid",
        [&link.id],
        |row| {
            Ok(Said {
                kind: row.get(0)?,
                at: row.get(1)?,
                sha: row.get(2)?,
                outcome: row.get(3)?,
                failed: row.get(4)?,
                how: row.get(5)?,
                why: row.get(6)?,
                id: row.get(7)?,
            })
        },
    )?;
    let head = text_or_none(&link.snapshot, "headSha");
    let null = Value::Null;
    let checks = link.snapshot.get("checks").unwrap_or(&null);
    let outcome = text_or_none(checks, "outcome").filter(|_| text_or_none(checks, "sha") == head);
    let start = (said.iter())
        .filter(|one| {
            (one.is("taken") && one.how.as_deref() == Some("pushed"))
                || (one.is("checks") && one.outcome.as_deref() == Some("passed"))
        })
        .map(|one| one.at.as_str())
        .fold(
            link.ended_at.as_deref().unwrap_or_default(),
            |latest, at| at.max(latest),
        );
    // Each commit's checks, when they first failed; those that failed since the count started, in that order.
    let mut failed_first: HashMap<&str, &str> = HashMap::new();
    let mut counted: Vec<&str> = Vec::new();
    for one in said.iter().filter(|one| one.fails()) {
        let Some(sha) = one.sha.as_deref() else {
            continue;
        };
        failed_first.entry(sha).or_insert(&one.at);
        if one.at.as_str() >= start && !counted.contains(&sha) {
            counted.push(sha);
        }
    }
    let first_of = |sha: &str| failed_first.get(sha).copied().unwrap_or_default();
    let latest = (counted.iter().copied()).reduce(|last, sha| {
        if first_of(sha) > first_of(last) {
            sha
        } else {
            last
        }
    });
    // When a commit was first seen: pushed by Althar, or its checks were. The one it opened with has no push said of it, so the
    // first seen counts from when it opened, or the run that opened it ended: a stop before Althar's first look at its checks is
    // after it too.
    let sayings = || {
        said.iter()
            .filter(|one| !one.is("taken") && one.sha.is_some())
    };
    let created_at = link.created_at.as_str();
    let opened_at = (link.ended_at.as_deref()).map_or(created_at, |ended| ended.max(created_at));
    let seen_from = |sha: &str| {
        let seen = sayings().find(|one| one.of(Some(sha)))?;
        let is_first = sayings().next().is_some_and(|one| std::ptr::eq(one, seen));
        let opens = is_first && !seen.is("pushed") && opened_at < seen.at.as_str();
        Some(if opens { opened_at } else { seen.at.as_str() })
    };
    // Stopped by the person once Althar pushed that commit, or its checks were under way: its failure is theirs.
    let since = latest.map(|latest| seen_from(latest).unwrap_or_else(|| first_of(latest)));
    // Run again by Althar after the checks they waited on passed, its head's checks are back in its hands: a hand-off before
    // that, or giving them up as stuck, was of the attempt it ran again.
    let back = head.and_then(|head| {
        let again = format!("rerun:{head}:after:");
        said.iter()
            .rev()
            .find(|one| one.is("checks_rerun") && one.starts(&again))
    });
    // Taken from Althar's hands: by the person, or by Althar giving its head's checks up as stuck before it ran them again.
    let takes = |one: &Said| {
        let how = one.how.as_deref();
        let before = back.is_some_and(|back| one.at <= back.at);
        one.is("taken") && how != Some("pushed") && !(how == Some("stuck") && before)
    };
    let taken_since = since.and_then(|since| {
        said.iter()
            .rev()
            .find(|one| takes(one) && one.at.as_str() >= since)
    });
    let handed_of = |sha: Option<&str>| {
        said.iter().rev().find(|one| {
            let still = sha != head || back.is_none_or(|back| one.at > back.at);
            one.is("checks_handed") && one.of(sha) && still
        })
    };
    let given = counted.len() as i64 > FIX_ROUNDS;
    let open = latest.is_some() && !given && taken_since.is_none() && handed_of(latest).is_none();
    let since_pushed = later(link.ended_at.as_deref(), link.pushed_at.as_deref());
    // Asked whatever they did, as for its hands: the card is worked out again then.
    let within = facts.is_within(since_pushed.as_deref(), APPEAR);
    let appearing = matches!(outcome, None | Some("none")) && link.has_checks && within;
    let failing = outcome == Some("failed")
        && checks
            .get("failed")
            .and_then(Value::as_i64)
            .is_some_and(|failed| failed > 0);
    let fails = |one: &&Said| one.fails() && one.at.as_str() >= start;
    let failed_since = latest
        .and_then(|_| said.iter().find(fails))
        .map(|one| &one.at);
    // Once its lead was told them, what came before is what it took up: a head someone else pushed counts from then, and an
    // ask from the failure after, the one it hasn't started on. An ask made while it was on them reached it with its next turn.
    let told = |one: &&Said| one.is("checks_told") && one.at.as_str() >= start;
    let told_at = said.iter().rev().find(told).map(|one| &one.at);
    let fixed_from =
        failed_since.map(|since| told_at.filter(|told| *told > since).unwrap_or(since));
    let asks_from = match told_at {
        None => failed_since,
        Some(told) => said
            .iter()
            .find(|one| one.fails() && one.at > *told)
            .map(|one| &one.at),
    };
    let others = fixed_from
        .map(|from| others_since(&said, from))
        .unwrap_or_default();
    // Its lead holding back from the run's failures for another agent at work on it, from the first time it did, for a while:
    // while it does, on its head's, they aren't its lead's yet, nor nobody's. The person speaking to the lead since ends it.
    let waits = |one: &&Said| one.is("checks_waiting") && one.at.as_str() >= start;
    let waited_from = said.iter().find(waits).map(|one| one.at.as_str());
    let spoken_at = link.spoken_at.as_deref();
    let spoke = waited_from.and_then(|from| spoken_at.filter(|at| *at >= from));
    let on_head = said.iter().filter(waits).any(|one| one.of(head));
    let waiting =
        failing && spoke.is_none() && on_head && facts.is_within(waited_from, OTHERS_WAIT);
    let failed_at = said
        .iter()
        .rev()
        .find(|one| one.is("checks") && one.outcome.as_deref() == Some("failed") && one.of(head))
        .filter(|_| failing && open && !waiting)
        .map(|one| one.at.as_str());
    let reached = failed_at
        .map(|at| reached(facts, link, at))
        .transpose()?
        .unwrap_or_default();
    let unreached = failed_at.is_some() && !reached.taken_up;
    let untold = unreached && {
        // Once the look that heard them, or the end of a wait for another agent, has had its moment to tell the lead.
        let ends = waited_from.and_then(date_parse).map(|from| {
            let whole = from + OTHERS_WAIT;
            spoke
                .and_then(date_parse)
                .map_or(whole, |spoke| whole.min(spoke))
        });
        let failed = failed_at.and_then(date_parse);
        failed.is_some_and(|failed| {
            !facts.is_before(ends.map_or(failed, |ends| ends.max(failed)) + TOLD)
        })
    };
    // What the lead commits once the person spoke may be for that, and waits for their push.
    let seen_at = head.and_then(|_| said.iter().find(|one| !one.is("pushed") && one.of(head)));
    let spoken = spoken_at.is_some_and(|at| seen_at.is_none_or(|seen| at >= seen.at.as_str()));
    // Whether checks that fail on its head now go to its lead once they end: tries left, not brought to the person, nor taken
    // from Althar's hands since that commit was first seen.
    let handed = handed_of(head);
    let head_at = head.and_then(seen_from);
    let taken_on_head =
        head_at.is_some_and(|seen| said.iter().any(|one| takes(one) && one.at.as_str() >= seen));
    let failing_words = || {
        let names = checks.get("failing").and_then(Value::as_array);
        let names: Vec<&str> = names
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        failing_words(&names)
    };
    let why = if !failing {
        gave_up(&said, head, outcome).map(|how| gave_up_line(how).to_owned())
    } else if let Some(handed) = handed {
        handed.why.clone()
    } else if given && latest == head {
        Some(format!("{} after {FIX_ROUNDS} fixes.", failing_words()))
    } else if let Some(taken) = taken_since.filter(|_| latest == head) {
        // Stopped by the person since they failed: theirs, and the card says so rather than only that they fail.
        let how = match taken.how.as_deref() {
            Some("stuck") => "and the checks ran too long for Althar to see through.",
            Some("unreadable") => "and Althar can't read the checks to see them through.",
            Some("interrupted") => "and you interrupted the lead.",
            _ => "and you stopped the lead.",
        };
        Some(format!("{}, {how} Tell it what to do.", failing_words()))
    } else {
        None
    };
    let goes = head.is_some() && !given && handed.is_none() && !taken_on_head;
    // A commit that fails is a try spent, once.
    let is_counted = head.is_some_and(|head| counted.contains(&head));
    Ok(FixingOn {
        link_id: link.id.clone(),
        failed: counted.len() as i64,
        given,
        open,
        stopped: taken_since.is_some(),
        failing,
        spoken,
        unreached,
        told_on: reached.waits_on.filter(|_| unreached),
        failed_since: failed_since.cloned(),
        asks_from: asks_from.cloned(),
        others,
        waited_from: waited_from.map(str::to_owned),
        spoke_since_wait: spoke.is_some(),
        waiting,
        running: open && (outcome == Some("running") || appearing),
        goes,
        again: goes && (is_counted || (counted.len() as i64) < FIX_ROUNDS),
        why,
        untold,
    })
}

/// The heads Althar didn't push, first seen after `from`: someone else's, as another agent's commits may be.
fn others_since(said: &[Said], from: &str) -> Vec<String> {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for one in said
        .iter()
        .filter(|one| one.is("checks") || one.is("checks_running"))
    {
        if let Some(sha) = one
            .sha
            .as_deref()
            .filter(|sha| !seen.iter().any(|(own, _)| own == sha))
        {
            seen.push((sha, &one.at));
        }
    }
    let ours = |sha: &str| said.iter().any(|one| one.is("pushed") && one.of(Some(sha)));
    let since = seen
        .into_iter()
        .filter(|(sha, at)| *at > from && !ours(sha));
    since.map(|(sha, _)| sha.to_owned()).collect()
}

/// Checks that still fail: the one by its name, or how many.
fn failing_words(failing: &[&str]) -> String {
    match failing {
        [] => "Checks still fail".to_owned(),
        [one] => format!("{one} still fails"),
        _ => format!("{} checks still fail", failing.len()),
    }
}

/// What became of the messages that told its lead its checks failed.
#[derive(Default)]
struct Reached {
    /// A turn took one up, or will: it waits for a session that runs.
    taken_up: bool,
    /// The thread one waits on, where no session runs there: it is told once one does.
    waits_on: Option<String>,
}

/// Whether its lead has the message that the checks on its head failed, sent since they did (`toldSince`): where it doesn't,
/// as after a look that ended before it told the lead, or where it waits for a lead that never started, nobody is on them.
fn reached(facts: &Facts<'_>, link: &Link, failed_at: &str) -> Result<Reached, ReadError> {
    let sent: Vec<(String, String)> = rows(
        facts.connection,
        "SELECT i.thread_id, i.state FROM observations o JOIN user_inputs i ON i.id = json_extract(o.payload, '$.inputId')
            WHERE o.subject_type = 'external_link' AND o.subject_id = ?1 AND o.kind = 'checks_sent' AND o.observed_at >= ?2
            ORDER BY o.observed_at",
        (&link.id, failed_at),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut waits = sent.iter().filter(|(_, state)| state == "queued");
    let waits_on = waits.next().map(|(thread, _)| thread.clone());
    // One that waits for a session that runs has reached it: its next turn takes it up, however long this one goes on.
    let running = waits_on.as_ref().is_some_and(|thread| {
        let sessions = facts.minding.now().sessions();
        sessions.iter().any(|on| on.thread_id == *thread)
    });
    Ok(Reached {
        taken_up: running || sent.iter().any(|(_, state)| state == "delivered"),
        waits_on: waits_on.filter(|_| !running),
    })
}

/// How Althar gave up on its head's checks, as running too long or unreadable, where they were in its hands then; not once
/// they passed, nor as stuck where they were run again since.
fn gave_up<'s>(said: &'s [Said], head: Option<&str>, outcome: Option<&str>) -> Option<&'s str> {
    let head = head.filter(|_| outcome != Some("passed"))?;
    let rerun = said
        .iter()
        .rev()
        .find(|one| one.is("checks_rerun") && one.of(Some(head)));
    let (stuck, unreadable) = (format!("stuck:{head}"), format!("unreadable:{head}"));
    let gave_up = said.iter().rev().find(|one| {
        (one.is("checks_stuck")
            && one.starts(&stuck)
            && rerun.is_none_or(|rerun| one.at > rerun.at))
            || (one.is("checks_unreadable") && one.named(&unreadable))
    })?;
    let hows = said
        .iter()
        .filter(|one| one.is("taken") && one.at >= gave_up.at);
    hows.filter_map(|one| one.how.as_deref())
        .find(|how| ["stuck", "unreadable"].contains(how))
}

fn gave_up_line(how: &str) -> &'static str {
    if how == "stuck" {
        "The checks ran too long for Althar to see them through. Tell the lead what to do."
    } else {
        "Althar can’t read the checks to see them through. Tell the lead what to do."
    }
}

/// Whether a pushed head's checks may still be registering, whoever pushed it (`checksAppearing`).
pub fn appearing(
    facts: &Facts<'_>,
    task_id: &str,
    url: &str,
    head: &str,
) -> Result<bool, ReadError> {
    let pushed = pushed_unread(facts.connection, (task_id, url, head), false, None)?;
    Ok(pushed.is_some_and(|pushed| facts.is_within(Some(&pushed), APPEAR)))
}

/// When a head whose checks may still show was pushed; none where they were found unreadable, or where its repository isn't
/// known to have any: from the checks heard on its pull requests, or `known`. One no push was recorded of is new from
/// `first_seen`, where that's said.
pub fn pushed_unread(
    connection: &Connection,
    (task_id, url, head): (&str, &str, &str),
    known: bool,
    first_seen: Option<String>,
) -> Result<Option<String>, ReadError> {
    let found: Option<(Option<String>, bool, bool)> = first(
        connection,
        &format!(
            "SELECT (SELECT min(p.observed_at) FROM observations p
        WHERE p.subject_type = 'external_link' AND p.subject_id = l.id AND p.kind = 'pushed'
          AND json_extract(p.payload, '$.sha') = ?3) AS pushed_at,
        EXISTS (SELECT 1 FROM observations u WHERE u.subject_type = 'external_link' AND u.subject_id = l.id
          AND u.kind = 'checks_unreadable' AND json_extract(u.payload, '$.id') = 'unreadable:' || ?3) AS unreadable,
        {HAS_CHECKS}
      FROM external_links l WHERE l.task_id = ?1 AND l.url = ?2 AND l.kind = 'change' LIMIT 1"
        ),
        (task_id, url, head),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(match found {
        Some((pushed, false, has)) if has || known => pushed.or(first_seen),
        _ => None,
    })
}

/// Whether Althar no longer sees the checks on a task's pull request's head through: they have run longer than it waits for
/// them, or it gave up on them so, or its host won't show them (ADR-041), when what it last read of them never changes.
pub fn ran_too_long(
    facts: &Facts<'_>,
    task_id: &str,
    head: Option<&str>,
) -> Result<bool, ReadError> {
    let Some(head) = head else {
        return Ok(false);
    };
    let said: Vec<(String, String, Value)> = rows(
        facts.connection,
        "SELECT o.kind, o.observed_at AS at, o.payload FROM observations o JOIN external_links l ON l.id = o.subject_id
          WHERE o.subject_type = 'external_link' AND l.task_id = ?1 AND l.kind = 'change'
            AND o.kind IN ('checks_running', 'checks_stuck', 'checks_unreadable', 'checks_rerun')",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, parse(&row.get::<_, String>(2)?))),
    )?;
    let of = |kind: &'static str| said.iter().filter(move |(own, _, _)| own == kind);
    // Run again since, its clock starts with that attempt, and an earlier attempt given up on as stuck is behind it.
    let rerun = of("checks_rerun")
        .filter(|(_, _, payload)| text(payload, "sha") == head)
        .map(|(_, at, _)| at)
        .max();
    let unreadable = format!("unreadable:{head}");
    let stuck = format!("stuck:{head}");
    if of("checks_unreadable").any(|(_, _, payload)| text(payload, "id") == unreadable)
        || of("checks_stuck").any(|(_, at, payload)| {
            text(payload, "id").starts_with(&stuck) && rerun.is_none_or(|rerun| at > rerun)
        })
    {
        return Ok(true);
    }
    let running = format!("running:{head}");
    let since = of("checks_running")
        .filter(|(_, _, payload)| text(payload, "id") == running)
        .map(|(_, at, _)| at)
        .min();
    let Some(since) = since else {
        return Ok(false);
    };
    let since = rerun.filter(|rerun| *rerun > since).unwrap_or(since);
    Ok(!facts.is_within(Some(since), STUCK_AFTER))
}

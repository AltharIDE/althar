//! What a step waits on outside Althar (packages/runtime/src/workflow/runs/externalWaits.ts): pull requests, a commit's checks,
//! or a time, as its lead asked with `wait_for`. A wait reads only the code hosts its project is connected to, never a command an
//! agent gave. It is kept on the held attempt (`althar_rt_store::external_waits`), so carrying it over a restart takes no agent.

mod observing;
mod polling;

use althar_connectors::model::{Check, CheckState};
use althar_domain::Timestamp;
use althar_kit::js::{date_parse, length, trim};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::pull_request_places::{Place, places_of};
use althar_rt_store::external_waits::{ChecksUntil, Condition, ExternalWait, Mode, Target, Until};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

pub(super) use self::observing::Observation;
use self::observing::Unseen;
pub(super) use self::polling::{EVERY, Outside, outside};
use super::service::Inner;
use super::tools::{in_a_line, refuses};

/// A wait lasts a day where its lead doesn't say, and a week at most, in seconds.
const A_DAY: i64 = 86_400;
const A_WEEK: i64 = 604_800;

/// How long its reason may be, and how many conditions it may have.
const REASON: usize = 240;
const CONDITIONS: usize = 16;

/// What the person told a thread, from a window or a paired device: how much in all, and how much its lead hasn't read.
///
/// It only grows, so it fences a host read against their newer words, even before those are handled. What releases a wait
/// (`release_external`) and what fences it count the same words: a wait fenced by words that never release it would never be
/// looked at again. A socket's message, though by the person's actor, is not their word: it waits for the lead's next turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Told {
    pub total: i64,
    pub queued: i64,
}

pub(super) fn told_by_person(connection: &Connection, thread_id: &str) -> Result<Told, ReadError> {
    let said = first(
        connection,
        "SELECT count(*) AS total, coalesce(sum(CASE WHEN u.state = 'queued' THEN 1 ELSE 0 END), 0) AS queued
            FROM user_inputs u JOIN actors a ON a.id = u.author_actor_id
            WHERE u.thread_id = ?1 AND a.kind = 'person' AND u.sender_kind IN ('window', 'paired_device')",
        [thread_id],
        |row| {
            Ok(Told {
                total: row.get(0)?,
                queued: row.get(1)?,
            })
        },
    )?;
    Ok(said.unwrap_or(Told {
        total: 0,
        queued: 0,
    }))
}

/// The time so many milliseconds from the epoch, as a wait keeps it.
fn time(millis: i64) -> Result<Timestamp, ActError> {
    Timestamp::from_millis(millis)
        .map_err(|error| ReadError::unreadable("a wait’s time", error).into())
}

/// No checks is unknown, never a build that passed.
pub(super) fn checks_ready(checks: &[Check], until: ChecksUntil) -> bool {
    let ready = |check: &Check| match until {
        ChecksUntil::ChecksComplete => {
            !matches!(check.state, CheckState::Queued | CheckState::Running)
        }
        ChecksUntil::ChecksPassed => matches!(
            check.state,
            CheckState::Passed | CheckState::Skipped | CheckState::Neutral
        ),
    };
    !checks.is_empty() && checks.iter().all(ready)
}

/// Whether every check of a commit's passed, or is one that says neither.
pub(crate) fn all_passed(checks: &[Check]) -> bool {
    checks_ready(checks, ChecksUntil::ChecksPassed)
}

/// Where a wait stands by what was seen of its conditions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Blocked,
    Ready,
    Waiting,
}

pub(super) fn outcome(mode: Mode, seen: &[Observation]) -> Outcome {
    if seen.iter().any(|one| one.blocked.is_some()) {
        return Outcome::Blocked;
    }
    let met = match mode {
        Mode::All => !seen.is_empty() && seen.iter().all(|one| one.met),
        Mode::Any => seen.iter().any(|one| one.met),
    };
    if met {
        Outcome::Ready
    } else {
        Outcome::Waiting
    }
}

/// Whether what couldn't be read leaves it open whether a wait that isn't met is: one of any conditions may be met unseen, and
/// one of all of them only while no other was seen not to be.
pub(super) fn undecided(mode: Mode, seen: &[Observation]) -> bool {
    let unread = |one: &Observation| one.error.is_some();
    seen.iter().any(unread) && (mode == Mode::Any || seen.iter().all(|one| one.met || unread(one)))
}

/// The one repository a condition names, by its name or its path on its host.
fn named<'a>(places: &'a [Result<Place, String>], repository: &str) -> Result<&'a Place, ActError> {
    let asked = trim(repository).to_lowercase();
    let mut named = places.iter().flatten().filter(|place| {
        place.name.to_lowercase() == asked || place.repository().to_lowercase() == asked
    });
    match (named.next(), named.next()) {
        (Some(place), None) => Ok(place),
        _ => Err(refuses(format!(
            "Name one connected repository of this project unambiguously: {repository}."
        ))),
    }
}

/// What a condition is of, as its lead asked for it.
fn target_of(
    asked: &Json,
    places: &[Result<Place, String>],
    deadline: i64,
) -> Result<Target, ActError> {
    let text = |name: &str| asked.text_of(name).unwrap_or_default();
    let kind = text("kind");
    if kind == "time" {
        let at = Timestamp::parse(text("at")).ok();
        let real = at.filter(|at| date_parse(at.as_str()).is_some_and(|at| at <= deadline));
        return match real {
            Some(at) => Ok(Target::Time { at }),
            None => Err(refuses(
                "The wake-up time must be a real time before the wait expires.",
            )),
        };
    }
    let number = match asked.get("number") {
        Some(Json::Number(number)) => *number as i64,
        _ => 0,
    };
    let of_a_pull = kind == "pull_request";
    if (of_a_pull && number < 1) || (!of_a_pull && trim(text("ref")).is_empty()) {
        return Err(refuses(
            "Give a positive pull request number or a nonempty branch or commit ref.",
        ));
    }
    let repository = text("repository").to_owned();
    let place = named(places, &repository)?;
    let (connection_id, path) = (place.connection_id.clone(), place.path.clone());
    Ok(match of_a_pull {
        true => Target::PullRequest {
            repository,
            number,
            until: match text("until") {
                "merged" => Until::Merged,
                "checks_complete" => Until::ChecksComplete,
                "checks_passed" => Until::ChecksPassed,
                _ => Until::Changed,
            },
            connection_id,
            path,
        },
        false => Target::Checks {
            repository,
            reference: text("ref").to_owned(),
            until: match text("until") {
                "checks_passed" => ChecksUntil::ChecksPassed,
                _ => ChecksUntil::ChecksComplete,
            },
            connection_id,
            path,
        },
    })
}

impl Inner {
    /// The wait a lead asks for, each repository it names resolved to one its project is connected to before any of it is kept.
    pub(super) async fn prepares_wait(
        &self,
        project_id: &str,
        asked: &Json,
    ) -> Result<ExternalWait, ActError> {
        let seconds = match asked.get("timeout_seconds") {
            Some(Json::Number(seconds)) => *seconds as i64,
            _ => A_DAY,
        };
        let reason = in_a_line(asked.text_of("reason").unwrap_or_default());
        let given: &[Json] = match asked.get("conditions") {
            Some(Json::List(given)) => given,
            _ => &[],
        };
        if !(1..=REASON).contains(&length(&reason)) || !(1..=CONDITIONS).contains(&given.len()) {
            return Err(refuses(
                "Give a short waiting reason and between 1 and 16 conditions.",
            ));
        }
        if !(1..=A_WEEK).contains(&seconds) {
            return Err(refuses(
                "A wait lasts between 1 second and 7 days; the default is 24 hours.",
            ));
        }
        let now = self.now_millis();
        let deadline = now + seconds * 1000;
        let only_times = (given.iter()).all(|one| one.text_of("kind") == Some("time"));
        let places = match only_times {
            true => Vec::new(),
            false => {
                let device = &self.instance.device_id;
                let places = places_of(
                    &self.reads,
                    &self.connections,
                    &self.git,
                    device,
                    project_id,
                );
                places.await?.places
            }
        };
        let mut conditions = Vec::new();
        for one in given {
            conditions.push(Condition {
                target: target_of(one, &places, deadline)?,
                seen: None,
                met: None,
            });
        }
        // What is waited on to change is looked at now, for what it is seen to change from. What may be so already is looked at
        // again once the wait is kept.
        for one in &mut conditions {
            let changes = matches!(
                one.target,
                Target::PullRequest {
                    until: Until::Changed,
                    ..
                }
            );
            if changes {
                one.seen = self.observes(one).await.map_err(Unseen::told)?.seen;
            }
        }
        Ok(ExternalWait {
            reason,
            conditions,
            mode: match asked.text_of("mode") {
                Some("all") => Mode::All,
                _ => Mode::Any,
            },
            words_read: None,
            since: time(now)?,
            deadline: time(deadline)?,
            next_check: time(now)?,
            last_check: None,
            failures: 0,
            error: None,
            unread_since: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(state: CheckState) -> Check {
        Check {
            id: "1".to_owned(),
            name: "build".to_owned(),
            state,
            url: None,
            workflow: None,
            started_at: None,
            completed_at: None,
            summary: None,
        }
    }

    #[test]
    fn missing_checks_never_pass_and_an_end_isn_t_a_success() {
        use ChecksUntil::{ChecksComplete, ChecksPassed};
        for until in [ChecksComplete, ChecksPassed] {
            assert!(!checks_ready(&[], until));
        }
        let failed = [check(CheckState::Passed), check(CheckState::Failed)];
        assert!(checks_ready(&failed, ChecksComplete));
        assert!(!checks_ready(&failed, ChecksPassed));
        let runs = [check(CheckState::Passed), check(CheckState::Running)];
        assert!(!checks_ready(&runs, ChecksComplete));
        let through = [check(CheckState::Skipped), check(CheckState::Neutral)];
        assert!(checks_ready(&through, ChecksPassed));
    }

    #[test]
    fn all_waits_for_every_condition_and_one_unread_never_counts() {
        let met = Observation {
            met: true,
            ..Observation::default()
        };
        let unread = Observation {
            error: Some("Rate limited".to_owned()),
            ..Observation::default()
        };
        let blocked = Observation {
            blocked: Some("Closed".to_owned()),
            ..Observation::default()
        };
        let unmet = Observation::default();
        for (mode, seen, open) in [
            (Mode::Any, [unmet.clone(), unread.clone()], true),
            (Mode::All, [met.clone(), unread.clone()], true),
            (Mode::All, [unmet.clone(), unread.clone()], false),
            (Mode::Any, [unmet.clone(), unmet], false),
        ] {
            assert_eq!(undecided(mode, &seen), open);
        }
        let both = [met.clone(), unread];
        assert_eq!(outcome(Mode::All, &both), Outcome::Waiting);
        assert_eq!(outcome(Mode::Any, &both), Outcome::Ready);
        assert_eq!(
            outcome(Mode::All, &[met.clone(), met.clone()]),
            Outcome::Ready
        );
        assert_eq!(outcome(Mode::Any, &[met, blocked]), Outcome::Blocked);
        assert_eq!(outcome(Mode::All, &[]), Outcome::Waiting);
    }
}

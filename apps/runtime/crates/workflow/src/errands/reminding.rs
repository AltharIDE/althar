//! What the shared watch of the news does of errands that wait (`remind`, packages/runtime/src/connections/errands/
//! errands.ts): one that waits for something Althar can't watch is held, and one that has waited long with nothing new says
//! so, once. No session or agent's place is held meanwhile.

use althar_kit::js::date_parse;
use althar_record::{Ledger, Writing, set};
use althar_rt_place::errands::notes::{UNWATCHED_REASON, still_note};
use althar_rt_place::errands::step_words::unwatched;
use althar_rt_read::standing::errands::{TaskWaits, awaits_a_task, task_waits};
use althar_rt_store::ActError;
use althar_rt_store::reads::rows;
use serde_json::Value;

use super::kept::{State, Step, errand_of, steps_of};
use super::watched::{WATCHED, once};
use super::{move_to, said_of, say, seen_in};

/// How long an open errand waits with nothing new before it says so, once: what it waits for may never come.
const QUIET: i64 = 3 * 86_400_000;
const QUIET_WORDS: &str = "three days";

/// How long a check an errand needs may be missing before that is said.
const MISSING: i64 = 60 * 60_000;

fn kind(wait: &Value) -> &str {
    wait.get("kind").and_then(Value::as_str).unwrap_or_default()
}

/// Whether a check a step needs has been missing for long.
fn is_missing(wait: &Value, now: i64) -> bool {
    let since = wait.get("since").and_then(Value::as_str);
    kind(wait) == "required-check-missing"
        && (since.and_then(date_parse)).is_some_and(|since| now - since >= MISSING)
}

/// Reminds of a project's open errands. Held, its hold's own line said why and what the person can do: nothing says it again.
pub(crate) async fn remind(
    ledger: &Ledger,
    system_id: &str,
    project_id: &str,
) -> Result<(), ActError> {
    let (system, project) = (system_id.to_owned(), project_id.to_owned());
    let reminding = move |writing: &Writing<'_>| {
        let open: Vec<(String, String, Option<String>)> = seen_in(writing, |connection| {
            let open = "SELECT id, news_at, reminded_at FROM errands WHERE project_id = ?1 AND state = 'open'";
            rows(connection, open, [&project], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
        })?;
        for (id, news_at, reminded_at) in open {
            let its = seen_in(writing, |connection| {
                Ok((errand_of(connection, &id)?, steps_of(connection, &id)?))
            })?;
            let (Some(row), mut steps) = its else {
                continue;
            };
            steps.retain(|step| !step.done);
            let waits = || steps.iter().flat_map(|step| &step.waits);
            let unknown = once(waits().map(kind).filter(|kind| !WATCHED.contains(kind)));
            if !unknown.is_empty() {
                let reason = format!(
                    "{UNWATCHED_REASON} {}. Watched kinds: {}. Keep this errand again with watched waits on the person’s fresh word.",
                    unknown.join(", "),
                    WATCHED.join(", ")
                );
                let plain = unwatched(&said_of(&steps), &WATCHED);
                let why = (Some(reason.as_str()), plain.as_ref());
                move_to(writing, &row, State::Paused, why, &system)?;
                continue;
            }
            // Said once while it stays open, and never again: a check it needs missing an hour, or nothing new for days. What
            // it then becomes (done, closed, held) says itself, by its own line.
            let now = writing.millis();
            let missing = waits().any(|wait| is_missing(wait, now));
            let quiet = date_parse(&news_at).is_none_or(|news| now - news >= QUIET);
            if reminded_at.is_some() || !(missing || quiet) {
                continue;
            }
            if let Some(next) = steps.first()
                && goes_on(writing, &row.project_id, next)?
            {
                continue;
            }
            let quiet = (!missing).then_some(QUIET_WORDS);
            let note = still_note(false, None, &said_of(&steps), None, quiet);
            say(writing, &row, &note, false)?;
            let at = writing.timestamp()?;
            writing.change(&row.id, &set!("errands"; "reminded_at" => at))?;
        }
        Ok::<_, ActError>(())
    };
    ledger.write(None, reminding).await
}

/// Whether its next step isn't one to remind of: what it waits for of its task has come, so its thread is told to take it, or
/// can't any more, so it is held for that.
fn goes_on(writing: &Writing<'_>, project_id: &str, next: &Step) -> Result<bool, ActError> {
    let waits = &next.waits;
    if !awaits_a_task(waits) {
        return Ok(false);
    }
    let stands = seen_in(writing, |connection| {
        task_waits(connection, project_id, waits)
    })?;
    let all = |wait: &Value| awaits_a_task(std::slice::from_ref(wait));
    Ok(match stands {
        TaskWaits::Unreachable(_) => true,
        TaskWaits::Ready => waits.iter().all(all),
        TaskWaits::Waiting => false,
    })
}

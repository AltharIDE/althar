//! What a run needs before it starts: its last one over, room under the limits every automation keeps, and an agent on a plan
//! for its lead and its reviewer, each on another plan where theirs can't take it.

use althar_kit::clock::iso_of_millis;
use althar_kit::time::{Zone, instant_of, local_of};
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::limits::words::{Now, when_words};
use althar_rt_place::agents::accounts::limits::{Choice, Standing, Unable, Why, WorkStands};
use althar_rt_read::automations::{Automation, all_paused};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::super::Definition;
use super::super::definition::Step;
use super::Inner;
use super::occurrences::Cause;

/// Runs a day, across every automation, at most: past that, a slot is skipped.
const RUNS_A_DAY: i64 = 24;

/// An automation's pull requests open at once, at most, as Dependabot keeps its: past that, a run is skipped.
const OPEN_AT_ONCE: i64 = 5;

/// What a skipped run says where no agent could take it: the reason's end, which says it was this and not another skip.
pub(super) const NO_OTHER: &str = "no other plan had room";

/// Where a run stands before it starts.
pub(super) enum Placed {
    /// It runs as its automation says.
    AsPlanned,
    /// A step runs on another plan, and the line that says so.
    Instead(Box<Definition>, String),
    /// It can't: why, and the agent that couldn't, where no other could take its place.
    Not(String, Option<Unable>),
}

/// Whether a run of it is still going: starting, or its task under way.
pub(super) fn is_going(connection: &Connection, automation_id: &str) -> Result<bool, ReadError> {
    let going = "SELECT 1 FROM automation_occurrences WHERE automation_id = ?1 AND state IN ('starting', 'running') LIMIT 1";
    Ok(first(connection, going, [automation_id], |_| Ok(()))?.is_some())
}

/// One count; nought where there is none.
fn count(
    connection: &Connection,
    sql: &str,
    given: impl althar_record::rusqlite::Params,
) -> Result<i64, ReadError> {
    Ok(first(connection, sql, given, |row| row.get(0))?.unwrap_or(0))
}

/// Why no run may start now, whichever agent has room.
fn held(
    connection: &Connection,
    automation_id: &str,
    (cause, ends_up): (Cause, bool),
    midnight: &str,
) -> Result<Option<String>, ReadError> {
    if is_going(connection, automation_id)? {
        return Ok(Some("Its last run was still going.".to_owned()));
    }
    if cause == Cause::Schedule && all_paused(connection)? {
        return Ok(Some("Every automation was paused.".to_owned()));
    }
    if ends_up {
        let open = "SELECT count(DISTINCT x.id) FROM automation_occurrences o
          JOIN tasks k ON k.id = o.task_id JOIN external_links x ON x.task_id = k.id AND x.kind = 'change'
          WHERE o.automation_id = ?1 AND k.state = 'open' AND x.state = 'open'";
        if count(connection, open, [automation_id])? >= OPEN_AT_ONCE {
            return Ok(Some(format!(
                "{OPEN_AT_ONCE} of its pull requests were open."
            )));
        }
    }
    let today = "SELECT count(*) FROM automation_occurrences
      WHERE subject = '' AND fired_at >= ?1 AND state NOT IN ('skipped', 'missed')";
    if count(connection, today, [midnight])? >= RUNS_A_DAY {
        return Ok(Some(format!(
            "Automations had run {RUNS_A_DAY} times today."
        )));
    }
    Ok(None)
}

/// When the day began where the computer is, as the store writes a time.
fn midnight(now: i64, zone: &Zone) -> String {
    let day = local_of(now, zone).date();
    let begins = althar_kit::time::Slot::new(day.year(), day.month(), day.day(), 0, 0);
    iso_of_millis(begins.map_or(now, |begins| instant_of(begins, zone)))
}

impl Inner {
    /// Whether a run of `row` can start now, and as what.
    pub(super) async fn admits(
        &self,
        row: &Automation,
        definition: &Definition,
        cause: Cause,
    ) -> Result<Placed, ActError> {
        let midnight = midnight(self.now(), &self.zone());
        let (id, asks) = (row.id.clone(), (cause, definition.end().is_some()));
        let held = move |connection: &Connection| held(connection, &id, asks, &midnight);
        if let Some(why) = self.reads.run(Lane::Background, held).await? {
            return Ok(Placed::Not(why, None));
        }
        self.placed(&row.project_id, definition).await
    }

    /// What stops an agent, as the line says it.
    pub(super) fn reason(&self, unable: &Unable) -> String {
        let agent = &unable.agent;
        match unable.why {
            Why::Off => format!("{agent} is turned off"),
            Why::SignedOut => format!("{agent} is signed out"),
            Why::Out => {
                let face = self.limits.base().face();
                let now = Now {
                    at: self.now(),
                    face: &face,
                };
                let until = when_words(unable.until.as_deref().unwrap_or_default(), now);
                format!("{agent} is out of usage until {until}")
            }
            Why::Refused => format!("{} refused its sign-in", signs_in(unable)),
        }
    }

    /// What a skipped run says when no plan could take it: why, and what would make it run. Never to sign in to an agent
    /// turned off.
    pub(super) fn unable_words(&self, unable: &Unable) -> String {
        let then = match unable.why {
            Why::Out | Why::Off => "It runs again once a plan has room.".to_owned(),
            Why::SignedOut | Why::Refused => {
                format!("Sign in to {} in Settings.", signs_in(unable))
            }
        };
        format!("{}, and {NO_OTHER}. {then}", self.reason(unable))
    }

    /// Where a step of a run stands: as it is, on another plan with the line saying so, or on none.
    async fn stands(
        &self,
        project_id: &str,
        (step, word): (&Step, &str),
        other: Option<&Step>,
    ) -> Result<Result<Option<(Step, String)>, Unable>, ActError> {
        let stands = self.limits.standing(WorkStands {
            planned: choice(step),
            project_id,
            other: other.map(choice),
            reviewing: false,
        });
        let (to, because) = match stands.await? {
            Standing::Fine => return Ok(Ok(None)),
            Standing::Unable(unable) => return Ok(Err(unable)),
            Standing::Instead { to, because } => (to, because),
        };
        let named = self.limits.named(&to.agent_id, to.model.as_deref(), None);
        let named = named.await?;
        let with = named
            .model
            .map_or_else(String::new, |model| format!(" with {model}"));
        let differs = match to.other_model {
            true => ", a different model: no other agent had room on its own",
            false => "",
        };
        let line = format!(
            "{}, so its {word} ran on {}{with}{differs}.",
            self.reason(&because),
            named.agent
        );
        let step = Step {
            agent_id: to.agent_id,
            model: to.model,
            effort: None,
        };
        Ok(Ok(Some((step, line))))
    }

    /// Where a run's lead and reviewer stand.
    pub(super) async fn placed(
        &self,
        project_id: &str,
        definition: &Definition,
    ) -> Result<Placed, ActError> {
        let not = |unable: Unable| Placed::Not(self.unable_words(&unable), Some(unable));
        let lead = definition.lead();
        let led = match self.stands(project_id, (&lead, "lead"), None).await? {
            Ok(led) => led,
            Err(unable) => return Ok(not(unable)),
        };
        let leading = led.as_ref().map_or(&lead, |(step, _)| step).clone();
        let reviewer = definition.review();
        let reviewed = match &reviewer {
            None => None,
            Some(step) => {
                let stands = self.stands(project_id, (step, "review"), Some(&leading));
                match stands.await? {
                    Ok(reviewed) => reviewed,
                    Err(unable) => return Ok(not(unable)),
                }
            }
        };
        let lines: Vec<&str> = [&led, &reviewed]
            .into_iter()
            .flatten()
            .map(|(_, line)| line.as_str())
            .collect();
        if lines.is_empty() {
            return Ok(Placed::AsPlanned);
        }
        let line = lines.join(" ");
        let reviewing = reviewed.map(|(step, _)| step);
        let instead = definition.on(&leading, reviewing.as_ref());
        Ok(Placed::Instead(Box::new(instead), line))
    }
}

/// Whose sign-in an agent needs, as the person knows it.
pub(super) fn signs_in(unable: &Unable) -> &str {
    unable.provider.as_deref().unwrap_or(&unable.agent)
}

fn choice(step: &Step) -> Choice<'_> {
    Choice {
        agent_id: &step.agent_id,
        model: step.model.as_deref(),
    }
}

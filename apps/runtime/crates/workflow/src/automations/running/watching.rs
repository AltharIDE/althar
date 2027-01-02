//! The runs under way: one whose task ended says how it went, and one that has worked its minutes is stopped. A run of the
//! review kind made something once its review is drafted, and failed where its lead went before drafting one: nothing else
//! would finish it, since a review has no run of steps.

use althar_domain::kinds;
use althar_kit::js::date_parse;
use althar_record::rusqlite::{Connection, Row};
use althar_record::{Envelope, fields};
use althar_rt_read::automations::Automation;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError};

use super::super::Definition;
use super::super::definition::MINUTES;
use super::Inner;
use super::limits::Placed;
use super::occurrences::Went;
use super::starting::Before;
use crate::changes::lead_stopped::{Stopped, StoppedOf};

pub(super) const REVIEW_STOPPED: &str = "Its review was stopped before its lead drafted one.";

/// When the computer slept, as far as this launch saw: no agent works meanwhile, and nobody answers one.
#[derive(Default)]
pub(super) struct Slept(Vec<(i64, i64)>);

impl Slept {
    pub(super) fn keep(&mut self, from: i64, to: i64) {
        self.0.push((from, to));
    }

    /// How long the computer was awake between two times, in milliseconds.
    fn awake(&self, from: i64, to: i64) -> i64 {
        let asleep = |(since, until): &(i64, i64)| (to.min(*until) - from.max(*since)).max(0);
        to - from - self.0.iter().map(asleep).sum::<i64>()
    }
}

/// Each run under way, with how its task and its lead stand, and its turns.
const UNDER_WAY: &str = "SELECT o.id, o.automation_id, o.task_id, k.project_id, k.state,
    (SELECT r.state FROM runs r WHERE r.task_id = k.id ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1),
    EXISTS (SELECT 1 FROM review_drafts d WHERE d.task_id = k.id),
    EXISTS (SELECT 1 FROM external_links x WHERE x.task_id = k.id AND x.kind = 'review'),
    (SELECT s.state FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
      WHERE h.task_id = k.id AND h.kind = 'task' ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1),
    (SELECT t.state FROM turn_deliveries t JOIN threads h ON h.id = t.thread_id
      WHERE h.task_id = k.id AND h.kind = 'task' ORDER BY t.requested_at DESC, t.rowid DESC LIMIT 1),
    (SELECT t.ended_at FROM turn_deliveries t JOIN threads h ON h.id = t.thread_id
      WHERE h.task_id = k.id AND h.kind = 'task' ORDER BY t.requested_at DESC, t.rowid DESC LIMIT 1),
    EXISTS (SELECT 1 FROM user_inputs i JOIN threads h ON h.id = i.thread_id
      WHERE h.task_id = k.id AND h.kind = 'task' AND i.state = 'queued'),
    EXISTS (SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions x ON x.id = n.execution_id
      JOIN runs r ON r.id = x.run_id
      WHERE r.task_id = k.id AND r.state = 'running'
        AND n.node_key = 'review' AND a.state IN ('admitted', 'running', 'waiting_attention', 'held')),
    EXISTS (SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions x ON x.id = n.execution_id
      JOIN runs r ON r.id = x.run_id
      WHERE r.task_id = k.id AND r.state = 'running'
        AND n.node_key = 'publish' AND a.state IN ('admitted', 'running')),
    (SELECT json_group_array(json_array(t.delivered_at, t.ended_at))
      FROM turn_deliveries t JOIN threads h ON h.id = t.thread_id WHERE h.task_id = k.id AND t.delivered_at IS NOT NULL),
    d.name, d.prompt, d.parts
  FROM automation_occurrences o JOIN tasks k ON k.id = o.task_id
  JOIN automation_definitions d ON d.automation_id = o.automation_id AND d.number = o.definition
  WHERE o.state = 'running'";

/// A run under way.
struct UnderWay {
    id: String,
    automation_id: String,
    task_id: String,
    project_id: String,
    task: String,
    run: Option<String>,
    has_drafts: bool,
    reviews: bool,
    lead: Option<String>,
    turn: Option<String>,
    /// When its lead's latest turn was over.
    over_at: Option<i64>,
    has_queued: bool,
    /// Its lead's work is done, and its review is what runs on, or its publishing.
    is_in_review: bool,
    is_publishing: bool,
    /// When each turn of its agents was given, and when it ended.
    turns: Vec<(i64, Option<i64>)>,
    definition: Option<Definition>,
}

/// A task's turns, as SQLite writes them in one text.
fn turns(text: &str) -> Vec<(i64, Option<i64>)> {
    let turns: Vec<(String, Option<String>)> = serde_json::from_str(text).unwrap_or_default();
    let times = turns.iter().filter_map(|(given, ended)| {
        let ended = ended.as_deref().and_then(date_parse);
        Some((date_parse(given)?, ended))
    });
    times.collect()
}

fn under_way(connection: &Connection) -> Result<Vec<UnderWay>, ReadError> {
    rows(connection, UNDER_WAY, [], |row: &Row<'_>| {
        let over_at: Option<String> = row.get(10)?;
        let (name, prompt, parts): (String, String, String) =
            (row.get(15)?, row.get(16)?, row.get(17)?);
        Ok(UnderWay {
            id: row.get(0)?,
            automation_id: row.get(1)?,
            task_id: row.get(2)?,
            project_id: row.get(3)?,
            task: row.get(4)?,
            run: row.get(5)?,
            has_drafts: row.get(6)?,
            reviews: row.get(7)?,
            lead: row.get(8)?,
            turn: row.get(9)?,
            over_at: over_at.as_deref().and_then(date_parse),
            has_queued: row.get(11)?,
            is_in_review: row.get(12)?,
            is_publishing: row.get(13)?,
            turns: turns(&row.get::<_, String>(14)?),
            definition: Definition::stored(&name, &prompt, &parts),
        })
    })
}

impl UnderWay {
    fn minutes(&self) -> f64 {
        self.definition
            .as_ref()
            .map_or(MINUTES, Definition::minutes)
    }

    /// How long its agents have worked, in milliseconds.
    fn worked(&self, at: i64, slept: &Slept) -> i64 {
        let turn = |(given, ended): &(i64, Option<i64>)| slept.awake(*given, ended.unwrap_or(at));
        self.turns.iter().map(turn).sum()
    }

    /// Whether so many milliseconds are more than it may work.
    fn is_past(&self, millis: i64) -> bool {
        millis as f64 > self.minutes() * 60_000.0
    }

    /// How it went, where it is over.
    fn went(&self, at: i64, slept: &Slept) -> Option<(Went, Option<&'static str>)> {
        let failed = |why| Some((Went::Failed, Some(why)));
        if self.task == "abandoned" {
            return failed("Its task was abandoned.");
        }
        if !self.reviews {
            return match self.run.as_deref() {
                Some("succeeded") => Some((Went::Made, None)),
                Some("failed") => failed("Its task failed."),
                Some("cancelled" | "suspended") => failed("Its task was stopped."),
                _ => None,
            };
        }
        if self.has_drafts {
            return Some((Went::Made, None));
        }
        if self.task == "done" {
            return Some((Went::Nothing, Some("Its lead drafted no review.")));
        }
        // Its lead went before drafting one: stopped (by the person, or Althar closing), or its agent ended.
        match self.lead.as_deref() {
            Some("completed" | "cancelled") => return failed(REVIEW_STOPPED),
            Some("lost" | "failed") => {
                return failed("Its lead stopped before it drafted a review.");
            }
            _ => {}
        }
        // A turn that failed may be taken over, as after a usage limit, and one the person stopped from the composer is theirs
        // to carry on: only one left so, with nothing waiting, for as long as the run may work ends it.
        let over_for = self.over_at.map(|over| slept.awake(over, at));
        let is_quiet = !self.has_queued && over_for.is_some_and(|over| self.is_past(over));
        match self.turn.as_deref().filter(|_| is_quiet) {
            Some("failed") => failed("Its lead’s last turn failed before it drafted a review."),
            Some("interrupted") => failed(REVIEW_STOPPED),
            _ => None,
        }
    }

    /// Whether its task was made, but Althar stopped before its plan started.
    fn waits_to_start(&self) -> bool {
        !self.reviews && self.run.is_none() && self.task == "draft"
    }
}

impl Inner {
    /// Looks at every run under way.
    pub(super) async fn watch(&self, slept: &Slept) {
        let read = async { Ok(self.reads.run(Lane::Background, under_way).await?) };
        let going = self.went("Automations.watch", read).await;
        for one in going.unwrap_or_default() {
            let watching = Box::pin(self.watch_one(&one, slept));
            self.went("Automations.watch", watching).await;
        }
    }

    async fn watch_one(&self, one: &UnderWay, slept: &Slept) -> Result<(), ActError> {
        let at = self.now();
        if let Some((went, why)) = one.went(at, slept) {
            return self.end(&one.id, went, why).await;
        }
        if one.waits_to_start() {
            return self.start_left(one).await;
        }
        if !one.is_past(one.worked(at, slept)) {
            return Ok(());
        }
        // Its lead's work is done and its review is what runs on: the review is what stops, not the task. It goes on without one
        // and ends as it was to, its work published, not stopped with it kept from the person.
        if one.is_in_review {
            let skipping = async {
                let said = self.system_says("task.skip_review", &one.task_id).await?;
                self.runs.skip_review(&one.task_id, said).await
            };
            self.went("Automations.skipReview", skipping).await;
            return Ok(());
        }
        // Its work being published, as after a review it went on without, isn't cut short: it ends on its own, or waits on the
        // person.
        if one.is_publishing {
            return Ok(());
        }
        self.stop(&one.task_id).await;
        let why = format!("Stopped after {} minutes of work.", one.minutes());
        self.end(&one.id, Went::Failed, Some(&why)).await
    }

    /// Starts the plan of a run whose task was made just before Althar stopped.
    async fn start_left(&self, one: &UnderWay) -> Result<(), ActError> {
        let Some(definition) = &one.definition else {
            return Ok(());
        };
        let id = one.automation_id.clone();
        let read = move |connection: &Connection| Automation::there(connection, &id);
        let row = self.reads.run(Lane::Background, read).await?;
        let of = (one.project_id.as_str(), one.task_id.as_str());
        let _one = self.admitting.lock().await;
        if row.is_none() {
            return self.planned(of, definition, Before::Starts).await;
        }
        match self.placed(&one.project_id, definition).await? {
            Placed::AsPlanned => self.planned(of, definition, Before::Starts).await,
            Placed::Instead(instead, line) => {
                self.keep_line(&one.id, line).await?;
                self.planned(of, &instead, Before::IsReplaced).await
            }
            Placed::Not(why, _) => {
                self.stop(&one.task_id).await;
                self.end(&one.id, Went::Skipped, Some(&why)).await
            }
        }
    }

    /// Stops a run's task; one that couldn't be is logged, as its run ends all the same.
    async fn stop(&self, task_id: &str) {
        let stopping = async {
            let stop = self.system_says("task.stop", task_id).await?;
            self.course.stop(stop, task_id).await
        };
        self.went("Automations.stop", stopping).await;
        self.changes
            .lead_stopped(StoppedOf::Task(task_id), Stopped::Stopped)
            .await;
    }

    /// A command of Althar's own on a task.
    async fn system_says(
        &self,
        command_type: &'static str,
        task_id: &str,
    ) -> Result<Envelope, ActError> {
        let instance = self.instance.clone();
        let payload = fields! { "taskId" => task_id };
        let saying = self.ledger.write(None, move |writing| {
            Ok(Envelope {
                command_id: writing.id::<kinds::Command>()?,
                command_type,
                actor_id: instance.system_id,
                on_behalf_of: None,
                device_id: instance.device_id,
                aggregate_id: None,
                payload,
            })
        });
        saying.await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_asleep_is_no_time_at_work() {
        let mut slept = Slept::default();
        slept.keep(100, 200);
        slept.keep(300, 350);
        assert_eq!(slept.awake(0, 100), 100);
        assert_eq!(slept.awake(150, 400), 150);
        assert_eq!(slept.awake(0, 400), 250);
        assert_eq!(slept.awake(120, 180), 0);
        assert_eq!(slept.awake(200, 300), 100);
    }

    #[test]
    fn a_task_worked_as_long_as_its_turns_the_one_under_way_too() {
        let read = r#"[["2026-12-01T09:00:00.000Z","2026-12-01T09:01:00.000Z"],["2026-12-01T09:05:00.000Z",null]]"#;
        let started = date_parse("2026-12-01T09:00:00.000Z").unwrap();
        let ended = started + 60_000;
        let again = started + 300_000;
        assert_eq!(turns(read), [(started, Some(ended)), (again, None)]);
    }
}

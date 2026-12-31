//! The runs under way: one whose task ended says how it went, and one that has worked its minutes is stopped. A run of the
//! review kind made something once its review is drafted, and failed where its lead went before drafting one: nothing else
//! would finish it, since a review has no run of steps.

use althar_domain::kinds;
use althar_kit::clock::iso_of_millis;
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

const REVIEW_STOPPED: &str = "Its review was stopped before its lead drafted one.";

/// Each run under way, with how its task, its lead and its lead's latest turn stand, and how long its agents have worked, by
/// the time asked with. Turns are stamped by the runtime's own clock, so how long a run worked is read by it too.
const UNDER_WAY: &str = "SELECT o.id, o.automation_id, o.task_id, k.project_id, k.state,
    (SELECT r.state FROM runs r WHERE r.task_id = k.id ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1),
    EXISTS (SELECT 1 FROM review_drafts d WHERE d.task_id = k.id),
    EXISTS (SELECT 1 FROM external_links x WHERE x.task_id = k.id AND x.kind = 'review'),
    (SELECT s.state FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
      WHERE h.task_id = k.id AND h.kind = 'task' ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1),
    (SELECT t.state FROM turn_deliveries t JOIN threads h ON h.id = t.thread_id
      WHERE h.task_id = k.id AND h.kind = 'task' ORDER BY t.requested_at DESC, t.rowid DESC LIMIT 1),
    (SELECT (julianday(?1) - julianday(t.ended_at)) * 86400000 FROM turn_deliveries t JOIN threads h ON h.id = t.thread_id
      WHERE h.task_id = k.id AND h.kind = 'task' ORDER BY t.requested_at DESC, t.rowid DESC LIMIT 1),
    EXISTS (SELECT 1 FROM user_inputs i JOIN threads h ON h.id = i.thread_id
      WHERE h.task_id = k.id AND h.kind = 'task' AND i.state = 'queued'),
    EXISTS (SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions x ON x.id = n.execution_id
      JOIN runs r ON r.id = x.run_id
      WHERE r.task_id = k.id AND r.state = 'running'
        AND ((n.node_key = 'review' AND a.state IN ('admitted', 'running', 'waiting_attention', 'held'))
          OR (n.node_key = 'publish' AND a.state IN ('admitted', 'running')))),
    (SELECT sum((julianday(coalesce(t.ended_at, ?1)) - julianday(t.delivered_at)) * 86400000)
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
    /// Since when its lead's latest turn is over, in milliseconds.
    over_for: Option<f64>,
    has_queued: bool,
    /// Its lead's work is done, and its review or its publishing is what runs on.
    is_past_its_lead: bool,
    worked: Option<f64>,
    definition: Option<Definition>,
}

fn under_way(connection: &Connection, at: &str) -> Result<Vec<UnderWay>, ReadError> {
    rows(connection, UNDER_WAY, [at], |row: &Row<'_>| {
        let (name, prompt, parts): (String, String, String) =
            (row.get(14)?, row.get(15)?, row.get(16)?);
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
            over_for: row.get(10)?,
            has_queued: row.get(11)?,
            is_past_its_lead: row.get(12)?,
            worked: row.get(13)?,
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

    /// How it went, where it is over.
    fn went(&self) -> Option<(Went, Option<&'static str>)> {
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
        let is_quiet = !self.has_queued && self.over_for.unwrap_or(0.0) > self.minutes() * 60_000.0;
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
    pub(super) async fn watch(&self) {
        let at = iso_of_millis(self.now());
        let read = move |connection: &Connection| under_way(connection, &at);
        let read = async { Ok(self.reads.run(Lane::Background, read).await?) };
        let going = self.went("Automations.watch", read).await;
        for one in going.unwrap_or_default() {
            let watching = Box::pin(self.watch_one(&one));
            self.went("Automations.watch", watching).await;
        }
    }

    async fn watch_one(&self, one: &UnderWay) -> Result<(), ActError> {
        if let Some((went, why)) = one.went() {
            return self.end(&one.id, went, why).await;
        }
        if one.waits_to_start() {
            return self.start_left(one).await;
        }
        let minutes = one.minutes();
        // Its review, or its work being published, isn't cut short: it ends on its own, or waits on the person.
        if one.worked.unwrap_or(0.0) <= minutes * 60_000.0 || one.is_past_its_lead {
            return Ok(());
        }
        self.stop(&one.task_id).await;
        let why = format!("Stopped after {minutes} minutes of work.");
        self.end(&one.id, Went::Failed, Some(&why)).await
    }

    /// Starts the plan of a run whose task was made just before Althar stopped.
    async fn start_left(&self, one: &UnderWay) -> Result<(), ActError> {
        let Some(definition) = &one.definition else {
            return Ok(());
        };
        let id = one.automation_id.clone();
        let read = move |connection: &Connection| Automation::standing(connection, &id);
        let row = self.reads.run(Lane::Background, read).await?;
        let of = (one.project_id.as_str(), one.task_id.as_str());
        let _one = self.admitting.lock().await;
        if row.is_none_or(|row| row.state == "deleted") {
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
            let stop = self.stops(task_id).await?;
            self.course.stop(stop, task_id).await
        };
        self.went("Automations.stop", stopping).await;
        self.changes
            .lead_stopped(StoppedOf::Task(task_id), Stopped::Stopped)
            .await;
    }

    async fn stops(&self, task_id: &str) -> Result<Envelope, ActError> {
        let instance = self.instance.clone();
        let payload = fields! { "taskId" => task_id };
        let saying = self.ledger.write(None, move |writing| {
            Ok(Envelope {
                command_id: writing.id::<kinds::Command>()?,
                command_type: "task.stop",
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

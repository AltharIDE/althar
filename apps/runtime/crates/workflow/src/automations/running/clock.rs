//! The clock of the automations: it looks at each one on, on this computer, starts what came, once, and says what was missed.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::Scope;
use althar_kit::time::{comes_at, next_to_come, stagger_of};
use althar_record::rusqlite::Connection;
use althar_rt_read::automations::{Automation, all_paused};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};

use super::super::Definition;
use super::Inner;
use super::hearing::Heard;
use super::limits::Placed;
use super::occurrences::{self, Cause, Went};
use super::starting::{LATE, Run};
use super::watching::Slept;

/// How long at most between two looks.
const TICK: i64 = 30_000;

/// How long a computer that slept has to settle before what came meanwhile starts.
const SETTLE: i64 = 2 * 60_000;

/// The least between two looks.
const SOONEST: i64 = 1_000;

/// When the clock last looked, to tell a computer that slept; and until when a run that came while it did waits.
struct Looked {
    at: i64,
    settled: i64,
    slept: Slept,
    heard: Heard,
}

/// A run an earlier launch left starting, with no task.
struct Left {
    id: String,
    automation_id: String,
    cause: Cause,
    slot: String,
    due: i64,
    has_subject: bool,
}

fn left(connection: &Connection) -> Result<Vec<Left>, ReadError> {
    let sql = "SELECT id, automation_id, cause, due_at, subject <> '', slot FROM automation_occurrences
        WHERE state = 'starting' AND task_id IS NULL";
    rows(connection, sql, [], |row| {
        let due: String = row.get(3)?;
        Ok(Left {
            id: row.get(0)?,
            automation_id: row.get(1)?,
            cause: Cause::of(&row.get::<_, String>(2)?),
            due: althar_kit::js::date_parse(&due).unwrap_or_default(),
            has_subject: row.get(4)?,
            slot: row.get(5)?,
        })
    })
}

pub(super) fn begin(inner: Arc<Inner>, scope: &Scope) {
    let background = inner.background.clone();
    background.run("Automations.clock", scope, move |looping| async move {
        // It looks first, then waits: what wakes it meanwhile is its work already.
        looping.claim(&inner.wake);
        let mut looked = Looked {
            at: inner.now(),
            settled: inner.now() + SETTLE,
            slept: Slept::default(),
            heard: Heard::new(),
        };
        looping.round(Box::pin(inner.recover())).await;
        loop {
            let mut next = 0;
            let round = looping.round(Box::pin(async {
                next = inner.look(&mut looked).await;
                inner.watch(&looked.slept).await;
            }));
            round.await;
            let wait = (next - inner.now()).clamp(SOONEST, TICK);
            let wait = Duration::from_millis(wait.unsigned_abs());
            if looping.take_within(&inner.wake, wait).await.is_err() {
                return;
            }
        }
    });
}

impl Inner {
    /// Looks at every automation on, on this computer: one whose time came starts, once; one the computer slept through starts
    /// once it has settled, if there is still time for it, or is missed. When the clock should look again.
    async fn look(&self, looked: &mut Looked) -> i64 {
        let at = self.now();
        // Asleep, the clock didn't look: what came meanwhile waits for the computer to settle.
        if at - looked.at > 3 * TICK + 60_000 {
            looked.settled = at + SETTLE;
            looked.slept.keep(looked.at, at);
        }
        // Set back, the clock is long in coming to when it was to settle.
        if at < looked.at {
            looked.settled = looked.settled.min(at + SETTLE);
        }
        looked.at = at;
        let device = self.instance.device_id.clone();
        let read = move |connection: &Connection| Automation::on_device(connection, &device);
        let read = async { Ok(self.reads.run(Lane::Background, read).await?) };
        let on = self.went("Automations.look", read).await;
        let mut next = at + TICK;
        for row in on.unwrap_or_default() {
            let due = Box::pin(self.look_at(&row, at, looked));
            if let Some(due) = self.went("Automations.look", due).await {
                next = next.min(due);
            }
        }
        next
    }

    /// Looks at one: when to look at it again.
    async fn look_at(
        &self,
        row: &Automation,
        at: i64,
        looked: &mut Looked,
    ) -> Result<i64, ActError> {
        let settled = looked.settled;
        let again = at + TICK;
        let definition = row.definition().and_then(|kept| Definition::of(&kept));
        let Some(definition) = definition else {
            return Ok(again);
        };
        if let (Some(event), Some(since)) = (definition.event(), &row.since) {
            let of = (row, &definition, since.as_str());
            let heard = &mut looked.heard;
            return Box::pin(self.listen(of, &event, (at, settled), heard)).await;
        }
        let Some(schedule) = definition.timed().filter(|_| row.since.is_some()) else {
            return Ok(again);
        };
        let (zone, stagger) = (self.zone(), stagger_of(&row.id));
        let coming = next_to_come(&schedule, at, &zone, stagger);
        let coming = comes_at(coming, &zone, stagger);
        let Some(came) = occurrences::came(row, &schedule, at, &zone) else {
            return Ok(coming);
        };
        let (id, slot) = (row.id.clone(), came.slot.clone());
        let had = move |connection: &Connection| {
            let had = "SELECT 1 FROM automation_occurrences WHERE automation_id = ?1 AND slot = ?2 AND subject = ''";
            first(connection, had, [&id, &slot], |_| Ok(()))
        };
        if self.reads.run(Lane::Background, had).await?.is_some() {
            return Ok(coming);
        }
        let is_late = at - came.comes > LATE;
        if at > came.time + came.window || (is_late && definition.skips_late()) {
            let (row, system) = (row.clone(), self.instance.system_id.clone());
            let missing = self.ledger.write(None, move |writing| {
                occurrences::miss(writing, &system, (&row, &came), &zone)
            });
            missing.await?;
            return Ok(coming);
        }
        // Come while the computer slept: it waits for the computer to settle, then runs once.
        if is_late && at < settled {
            return Ok(settled);
        }
        let slot = Some(came.slot.as_str());
        let of = (Cause::Schedule, slot);
        let found = Box::pin(self.reads_first(row, &definition, Cause::Schedule)).await?;
        self.fire(row, &definition, of, came.time, found)
            .await?;
        Ok(coming)
    }

    /// What an earlier launch left starting: started again where its automation is still on, else failed.
    async fn recover(&self) {
        let read = async { Ok(self.reads.run(Lane::Background, left).await?) };
        let left = self.went("Automations.recover", read).await;
        for one in left.unwrap_or_default() {
            let starting = Box::pin(self.start_again(&one));
            self.went("Automations.recover", starting).await;
        }
    }

    async fn start_again(&self, one: &Left) -> Result<(), ActError> {
        let id = one.automation_id.clone();
        let read = move |connection: &Connection| {
            let row = Automation::there(connection, &id)?;
            Ok((row, all_paused(connection)?))
        };
        let (row, is_paused) = self.reads.run(Lane::Background, read).await?;
        let Some(row) = row.filter(|row| row.state == "on" && !one.has_subject) else {
            let why = "Althar stopped before its task started.";
            return self.end(&one.id, Went::Failed, Some(why)).await;
        };
        let definition = super::super::defined(&row)?;
        // One on an event hadn't kept what its look found as seen: its next look finds it again.
        if definition.hears() {
            let why = "Althar stopped before it started; its next look finds the same again.";
            return self.end(&one.id, Went::Skipped, Some(why)).await;
        }
        if one.cause == Cause::Schedule && is_paused {
            let why = "Every automation was paused.";
            return self.end(&one.id, Went::Skipped, Some(why)).await;
        }
        // Where its agent can't take it now, it starts on another plan, or is skipped, as when it fired.
        let instead = match self.placed(&row.project_id, &definition).await? {
            Placed::AsPlanned => None,
            Placed::Not(why, _) => return self.end(&one.id, Went::Skipped, Some(&why)).await,
            Placed::Instead(instead, line) => {
                self.keep_line(&one.id, line).await?;
                Some(instead)
            }
        };
        let runs = instead.as_deref().unwrap_or(&definition);
        // Read before it takes its turn to start, as a host may be slow and every other run waits for that turn.
        let found = Box::pin(self.runs_on(&row, runs, one.cause)).await?;
        let _one = self.admitting.lock().await;
        let run = Run {
            id: &one.id,
            cause: one.cause,
            slot: &one.slot,
            due: one.due,
        };
        self.work(&row, runs, run, found).await
    }

    /// Keeps the line saying a run went to another plan.
    pub(super) async fn keep_line(&self, id: &str, line: String) -> Result<(), ActError> {
        let id = id.to_owned();
        let keeping = self.ledger.write(None, move |writing| {
            occurrences::keep_line(writing, &id, &line)
        });
        keeping.await
    }
}

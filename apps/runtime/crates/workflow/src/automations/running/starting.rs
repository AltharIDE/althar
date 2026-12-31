//! A run started: kept once for its slot, skipped where something stops it, else its task made, its plan held and then
//! started, so it waits its place among the agents at work as any task does.

use althar_kit::errors::{DraftChangedWhat, ErrorCode};
use althar_kit::js;
use althar_kit::js::pattern::Pattern;
use althar_kit::time::{Zone, local_of};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Writing, fields};
use althar_rt_place::projects::tasks::NewTask;
use althar_rt_read::automations::Automation;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::super::definition::Step;
use super::super::{Definition, cards, defined, load, refused};
use super::Inner;
use super::limits::Placed;
use super::occurrences::{self, Begins, Cause, Kept, Occurrence, Slot, Went};
use crate::plans::{On, Proposal};

const TITLE_LENGTH: usize = 60;

/// How far past its time, and its stagger, a run counts as late: one the computer slept through, or Althar was closed for.
pub(super) const LATE: i64 = 5 * 60_000;

const NOT_STARTED: &str = "Althar couldn’t start its task.";

/// A time of day where the computer is, as the store says it: 9:00.
pub(super) fn clock_of(at: i64, zone: &Zone) -> String {
    let time = local_of(at, zone).datetime();
    format!("{}:{:02}", time.hour(), time.minute())
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec",
];

/// A day as a title says it: 23 Oct.
fn day_of(at: i64, zone: &Zone) -> String {
    let day = local_of(at, zone).date();
    let month = usize::try_from(day.month() - 1).unwrap_or_default();
    format!("{} {}", day.day(), MONTHS.get(month).unwrap_or(&""))
}

/// A run's title: its automation's name, cut at a word, and the day it was due.
pub fn title_of(name: &str, at: i64, zone: &Zone) -> String {
    let after = format!(", {}", day_of(at, zone));
    let whole = format!("{name}{after}");
    if js::length(&whole) <= TITLE_LENGTH {
        return whole;
    }
    let cut = js::slice_to(name, TITLE_LENGTH - js::length(&after) - 1);
    let cut = Pattern::new(r"\s+\S*$").without_first(&cut);
    format!("{cut}…{after}")
}

/// What a run's lead is told: what the automation asks, that this is a run of it, when it was due, and that nobody watches.
pub fn brief_of(definition: &Definition, due: i64, at: i64, zone: &Zone) -> String {
    let late = match at - due > LATE {
        true => format!(
            "; it is {}, since the computer was asleep or Althar was closed",
            clock_of(at, zone)
        ),
        false => String::new(),
    };
    let whose = format!(
        "This is a run of the automation “{}”, which runs {} on the person's computer. It was due at {}{late}.",
        definition.name(),
        definition.schedule_in_line(),
        clock_of(due, zone)
    );
    let may = if definition.allows_everything() {
        "Nobody is watching it run: decide what you can yourself rather than asking. Its task allows everything but pushing to the default branch, which is never allowed."
    } else {
        "Nobody is watching it run: decide what you can yourself rather than asking, since what you ask waits for the person. Pushing to the default branch is never allowed."
    };
    let empty = "If there is nothing to do, say so in your report and change nothing.";
    [js::trim(definition.prompt()), "---", &whose, may, empty].join("\n\n")
}

/// A command id made from an occurrence's, so asking again for the same occurrence is the same command.
fn command_of(occurrence_id: &str) -> String {
    let suffix = occurrence_id
        .split_once('_')
        .map_or(occurrence_id, |(_, suffix)| suffix);
    format!("cmd_{suffix}")
}

/// A run's lead and reviewer as its plan names them.
fn steps_of(definition: &Definition) -> Vec<Json> {
    let step = |key: &str, one: Step| {
        fields! {
            "key" => key,
            "agentId" => one.agent_id,
            "model" => one.model,
            "effort" if one.effort,
            "skipped" => false,
        }
    };
    let review = definition.review().map(|review| step("review", review));
    let lead = step("implement", definition.lead());
    std::iter::once(lead).chain(review).collect()
}

/// A run's task, as far as an earlier start of it came: its state, and its latest plan, by its id and state.
struct Drafted {
    state: String,
    plan: Option<(String, String)>,
}

fn drafted(connection: &Connection, task_id: &str) -> Result<Option<Drafted>, ReadError> {
    let sql = "SELECT k.state, p.id, p.state FROM tasks k
        LEFT JOIN task_plans p ON p.id = (SELECT id FROM task_plans WHERE task_id = k.id ORDER BY proposed_at DESC, rowid DESC LIMIT 1)
        WHERE k.id = ?1";
    first(connection, sql, [task_id], |row| {
        let plan: (Option<String>, Option<String>) = (row.get(1)?, row.get(2)?);
        Ok(Drafted {
            state: row.get(0)?,
            plan: plan.0.zip(plan.1),
        })
    })
}

/// Whether a plan an earlier start of a run left is the one it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Before {
    /// It is: its steps were chosen then.
    Starts,
    /// A new one replaces it, as the run was placed again since.
    IsReplaced,
}

impl Inner {
    /// Fires a run: kept once, skipped where something stops it, else its work started. The person who asked for one is told
    /// why it can't, rather than a skip kept.
    pub(super) async fn fire(
        &self,
        row: &Automation,
        definition: &Definition,
        (cause, slot): (Cause, Option<&str>),
        due: i64,
    ) -> Result<(), ActError> {
        let _one = self.admitting.lock().await;
        let (begins, reason, unable, instead) = match self.admits(row, definition, cause).await? {
            Placed::AsPlanned => (Begins::Starting, None, None, None),
            Placed::Instead(instead, line) => (Begins::Starting, Some(line), None, Some(instead)),
            Placed::Not(why, _) if cause == Cause::Now => return Err(refused(why)),
            Placed::Not(why, unable) => (Begins::Skipped, Some(why), unable, None),
        };
        let system = self.instance.system_id.clone();
        let (read, slot) = (row.clone(), slot.map(str::to_owned));
        let keeping = self.ledger.write(None, move |writing| {
            let one = Occurrence {
                row: &read,
                cause,
                slot: slot.as_deref().map_or(Slot::Pressed, Slot::At),
                due,
                begins,
                reason: reason.as_deref(),
            };
            let kept = occurrences::record(writing, &system, &one)?;
            // Its cards' next time has moved on.
            cards::refresh(writing, &read.id)?;
            Ok::<_, ActError>(kept)
        });
        let id = match keeping.await? {
            Kept::As(id) => id,
            // What they pressed changed or went as it waited its turn: they look again.
            Kept::Moved if cause == Cause::Now => return Err(changed()),
            Kept::Had | Kept::Moved => return Ok(()),
        };
        if begins == Begins::Skipped {
            return self.ask_after_two_skips(row, definition, unable).await;
        }
        let runs = instead.as_deref().unwrap_or(definition);
        self.work(&row.project_id, runs, &id, due).await?;
        self.withdraw_ask(&row.id, &id).await
    }

    /// A run's work, started; one that couldn't be is a run that failed.
    pub(super) async fn work(
        &self,
        project_id: &str,
        definition: &Definition,
        occurrence_id: &str,
        due: i64,
    ) -> Result<(), ActError> {
        let starting = Box::pin(self.start_task(project_id, definition, occurrence_id, due));
        match self.went("Automations.start", starting).await {
            Some(()) => Ok(()),
            None => {
                self.end(occurrence_id, Went::Failed, Some(NOT_STARTED))
                    .await
            }
        }
    }

    /// Starts a task from the prompt for an occurrence: drafted, its plan held, then started, so it waits its place.
    async fn start_task(
        &self,
        project_id: &str,
        definition: &Definition,
        occurrence_id: &str,
        due: i64,
    ) -> Result<(), ActError> {
        let system = self.instance.system_id.clone();
        let envelope = Envelope {
            command_id: command_of(occurrence_id),
            command_type: "task.create",
            actor_id: system.clone(),
            on_behalf_of: None,
            device_id: self.instance.device_id.clone(),
            aggregate_id: None,
            payload: fields! { "occurrence" => occurrence_id },
        };
        let zone = self.zone();
        let title = title_of(definition.name(), due, &zone);
        let task = NewTask {
            description: Some(brief_of(definition, due, self.now(), &zone)),
            draft: true,
            request: Some(definition.prompt().to_owned()),
            plain: definition.end().is_none(),
            ..NewTask::called(envelope, project_id, &title)
        };
        let id = occurrence_id.to_owned();
        let made = self.tasks.create_also(None, task, move |writing, made| {
            occurrences::link_task(writing, &id, &made.task_id, &system)
        });
        let made: Result<_, ActError> = made.await;
        self.planned((project_id, &made?.task_id), definition, Before::Starts)
            .await
    }

    /// A run's task, planned and started: once, however often it is asked. One whose plan was kept, held, but Althar stopped
    /// before it started, or before its run was made, starts that plan.
    pub(super) async fn planned(
        &self,
        (project_id, task_id): (&str, &str),
        definition: &Definition,
        before: Before,
    ) -> Result<(), ActError> {
        let (id, system) = (task_id.to_owned(), &self.instance.system_id);
        let read = move |connection: &Connection| drafted(connection, &id);
        let task = self.reads.run(Lane::Background, read).await?;
        let Some(task) = task.filter(|task| task.state == "draft") else {
            return Ok(());
        };
        if let Some((plan_id, state)) = task.plan.filter(|_| before == Before::Starts) {
            if matches!(state.as_str(), "proposed" | "accepted") {
                Box::pin(self.plans.start(&plan_id, system, On::AsPlaced)).await?;
            }
            return Ok(());
        }
        let proposal = Proposal {
            project_id: project_id.to_owned(),
            task_id: task_id.to_owned(),
            steps: steps_of(definition),
            actor_id: system.clone(),
            here: definition.end().is_none(),
            end: definition.end().map(str::to_owned),
            held: true,
            ..Proposal::default()
        };
        let plan_id = self.plans.propose(proposal).await?;
        Box::pin(self.plans.start(&plan_id, system, On::AsPlaced)).await?;
        Ok(())
    }

    /// The person's press: runs one once now, with every limit a run has, on or not yet, as they saw it. A card that asks shows
    /// only its name, so it runs only what the card asked of.
    pub(super) async fn run_now(
        &self,
        automation_id: &str,
        item_id: Option<&str>,
        seen: Option<i64>,
    ) -> Result<(), ActError> {
        let (id, item) = (automation_id.to_owned(), item_id.map(str::to_owned));
        let reading = move |writing: &Writing<'_>| {
            let asks = cards::asks(writing, item.as_deref())?;
            let row = load(writing, &id)?;
            let is_seen = match asks {
                cards::Asks::Nothing => seen.is_none_or(|seen| seen == row.revision),
                cards::Asks::About(revision) => revision == row.revision,
                cards::Asks::Unapproved => false,
            };
            if is_seen { Ok(row) } else { Err(changed()) }
        };
        let row = self.ledger.write(None, reading).await?;
        let definition = defined(&row)?;
        definition.runs_here()?;
        self.fire(&row, &definition, (Cause::Now, None), self.now())
            .await?;
        let (id, item) = (automation_id.to_owned(), item_id.map(str::to_owned));
        let answering = self.ledger.write(None, move |writing| {
            cards::answered(writing, item.as_deref())?;
            cards::refresh(writing, &id)
        });
        answering.await
    }
}

/// What they pressed isn't what they saw any more.
fn changed() -> ActError {
    let what = DraftChangedWhat::Automation;
    ErrorCode::DraftChanged { what }.into()
}

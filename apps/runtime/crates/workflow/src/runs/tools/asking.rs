//! The lead ends its turn waiting on the person's answer, its step still open (`wait_for_person`): the call says what it asks,
//! the task waits in Needs you, and the person's answer starts the lead again where it stopped. Never a step done, so no
//! review runs and the task isn't ready.

use althar_domain::AggregateType;
use althar_kit::js::{is_space, trim};
use althar_record::json::Json;
use althar_record::{Fact, Writing, fields};
use althar_rt_place::scratch::{BuildsAs, builds_as};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance};
use althar_tools::access::Access;

use super::{Tools, refuses};
use crate::runs::record::{Run, current_run};
use crate::runs::steps::Now;
use crate::runs::stuck_info::{On, StepKind, StuckInfo};

const TASK_ALREADY: &str = "This is a task already, so there is nothing to wait for: carry on.";
const BECOMES_ONE: &str = "There is nothing to wait for: call install_dependencies or run_project, and this becomes a task by itself.";

/// What there is to say to a lead that waits only to be made a task, where there is no wait to keep.
fn needs_no_wait(builds: BuildsAs) -> Option<&'static str> {
    match builds {
        BuildsAs::Task => Some(TASK_ALREADY),
        BuildsAs::Becomes => Some(BECOMES_ONE),
        BuildsAs::Never => None,
    }
}

/// Says in the record that an aside's lead, on no step, waits only to be made a task (`asideFact`).
fn waits_to_be_task(
    writing: &Writing<'_>,
    instance: &Instance,
    task_id: &str,
) -> Result<(), ActError> {
    let task: Option<(String, i64)> = writing.read(|connection| {
        let task = "SELECT project_id, revision FROM tasks WHERE id = ?1";
        let row = first(connection, task, [task_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        });
        row.map_err(ActError::from)
    })?;
    let Some((project_id, revision)) = task else {
        return Ok(());
    };
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.waits_to_be_task",
        payload: fields! {},
        actor_id: &instance.system_id,
        command_id: None,
    })?;
    Ok(())
}

/// A line of words, each run of space in it one.
fn in_a_line(words: &str) -> String {
    let words = words.split(is_space).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// The step a lead's wait would hold.
enum At {
    Step(Box<(Run, Now, Option<String>)>),
    /// What it is told instead: nothing is held.
    Told(&'static str),
    NoStep,
}

impl Tools {
    pub(super) async fn wait_for_person(
        self,
        access: Access,
        given: Json,
    ) -> Result<String, ActError> {
        let asked = in_a_line(trim(given.text_of("question").unwrap_or_default()));
        if asked.is_empty() {
            return Err(refuses(
                "Ask the person a question in a line, so they know what you need before you end your turn.",
            ));
        }
        let Some(task_id) = access.task_id else {
            return Err(refuses(
                "Only a task’s lead waits on the person: the coordinator talks with them in its thread.",
            ));
        };
        let to_be_task = given.get("make_it_a_task") == Some(&Json::Bool(true));
        let (task, instance) = (task_id.clone(), self.runs.instance.clone());
        let thread_id = access.thread_id;
        // One waiting to be made a task is looked at in one transaction with what it keeps, here and as its call is kept: the
        // person's press comes before it, and there is nothing to wait for, or after, and finds it.
        let at = self.write(move |writing| {
            let (said, run) = writing.read::<_, ActError>(|connection| {
                let said = match to_be_task {
                    true => needs_no_wait(builds_as(connection, &task)?),
                    false => None,
                };
                Ok((said, current_run(connection, &task)?))
            })?;
            if let Some(said) = said {
                return Ok(At::Told(said));
            }
            let Some(run) = run else {
                // After its plan, a turn is a conversation (a task is a conversation plus parts): its question is its answer, and
                // the person's reply is the next turn.
                if !to_be_task {
                    return Ok(At::Told("No step is open, so there is nothing to hold: ask your question in your answer and end your turn. The person’s reply comes to you as your next turn."));
                }
                waits_to_be_task(writing, &instance, &task)?;
                return Ok(At::Told("Say in your answer that they make it a task with Make it a task over the composer, and end your turn: once they press it, you carry on by yourself."));
            };
            writing.read::<_, ActError>(|connection| {
                let agent = "SELECT agent_id FROM provider_sessions WHERE thread_id = ?1
                    ORDER BY started_at DESC, rowid DESC LIMIT 1";
                let agent = first(connection, agent, [&thread_id], |row| row.get(0))?;
                let at = run.running(connection, &["implement", "settle"])?;
                Ok(at.map_or(At::NoStep, |now| At::Step(Box::new((run, now, agent)))))
            })
        });
        let (run, now, agent) = match at.await? {
            At::Step(on) => *on,
            At::Told(said) => return Ok(said.to_owned()),
            At::NoStep => {
                return Err(refuses(
                    "No step is waiting on you, so there is nothing to wait on the person for.",
                ));
            }
        };
        let on = On {
            step: StepKind::of(&now.key).unwrap_or(StepKind::Implement),
            round: now.iteration,
            agent_id: agent.as_deref(),
        };
        let asks = StuckInfo::new(on, "waiting_on_person", Some(&asked));
        let asks = asks.with("toBeTask", to_be_task);
        let asked = self.runs.stuck(&run, Some(&now.attempt.id), asks).await?;
        // The person's press, or its own work, may have made it a task just before.
        if to_be_task && !asked {
            let builds = self.read(move |connection| builds_as(connection, &task_id));
            if let Some(said) = needs_no_wait(builds.await?) {
                return Ok(said.to_owned());
            }
        }
        Ok("Althar has your question. Your step waits in the person’s Needs you; their answer starts you again. End your turn now.".to_owned())
    }
}

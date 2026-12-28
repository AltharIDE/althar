//! What a coordinator session is told after its role, from Althar's records rather than the agent's memory
//! (packages/runtime/src/sessions/briefs/handover.ts): the project, the person's own instructions, its notes, what its
//! repositories tell agents, its open tasks and those finished last, its errands, and the conversation. Every session gets
//! it, a fresh one on opening the project as much as one recovering a lost session. After compaction the agent already has
//! the conversation, so it gets the project record on its own.

pub mod conversation;
pub mod finished;
pub mod open_tasks;
pub mod overview;

use althar_kit::js::{length, slice_to};
use althar_record::rusqlite::Connection;
use althar_rt_place::errands::{LinesOf, lines};
use althar_rt_place::instructions;
use althar_rt_place::policy::rules::ProjectRules;
use althar_rt_store::notes::notes_of;
use althar_rt_store::{ActError, Instance, ReadError};

use conversation::{Recent, conversation};
use finished::recently_finished;
use open_tasks::{OpenTasks, open_tasks};
use overview::{notes_section, project_overview};

/// The line a session recovering a lost session is told first, after its role.
pub const TOOK_OVER: &str = "You are taking over this conversation from an earlier session of yours, which was lost: Althar started \
    you fresh, from its records of the project rather than the whole conversation. Earlier messages are below \
    in short; for anything they don't say, read it with read_thread (without a task, it reads this \
    conversation), read_task, or the code, rather than guess. Carry the conversation on from where it stands.";

fn cut(text: &str, most: usize) -> String {
    if length(text) > most {
        format!("{}…", slice_to(text, most))
    } else {
        text.to_owned()
    }
}

/// What the store has of a project's record.
pub struct Kept {
    overview: String,
    persons: Option<String>,
    notes: String,
    tasks: Option<OpenTasks>,
    finished: String,
    errands: Vec<String>,
    conversation: Vec<String>,
}

/// Which record is read.
#[derive(Clone, Debug)]
pub struct Of {
    pub project_id: String,
    pub thread_id: String,
    /// How much of the conversation it carries; none after compaction.
    pub recent: Option<Recent>,
}

/// A part Althar can't read says so, and the session starts without it: its tools read the same again.
fn or_said<T, E: std::fmt::Display>(part: Result<T, E>, what: &str) -> Option<T> {
    part.inspect_err(
        |error| tracing::warn!(%error, "Could not read {what} for the coordinator's brief"),
    )
    .ok()
}

/// Everything of the record the store has, all of one moment. `rules` are the project's, as they were just read.
pub fn kept(
    connection: &Connection,
    instance: &Instance,
    of: &Of,
    rules: Result<ProjectRules, ActError>,
) -> Result<Kept, ReadError> {
    let project_id = of.project_id.as_str();
    let overview = or_said(rules, "the project's rules").and_then(|rules| {
        or_said(
            project_overview(connection, instance, project_id, &rules),
            "the project",
        )
    });
    Ok(Kept {
        overview: overview.unwrap_or_else(|| {
            "Althar couldn't read the project just now: project_overview reads it.".to_owned()
        }),
        persons: instructions::in_brief(connection, project_id)?,
        notes: notes_section(&notes_of(connection, project_id)?),
        tasks: or_said(
            open_tasks(connection, instance, project_id),
            "the open tasks",
        ),
        finished: or_said(
            recently_finished(connection, project_id),
            "the tasks finished last",
        )
        .unwrap_or_else(|| "Althar couldn't read the tasks finished last just now.".to_owned()),
        errands: lines(connection, LinesOf::Project(project_id))?,
        conversation: match of.recent {
            None => Vec::new(),
            Some(recent) => conversation(connection, &of.thread_id, recent)?,
        },
    })
}

impl Kept {
    /// Its open tasks, to be said with what git says of their branches; none where they couldn't be read.
    pub fn open_tasks(&self) -> Option<&OpenTasks> {
        self.tasks.as_ref()
    }

    /// The record's sections, with what its repositories tell agents and its open tasks in words.
    pub fn sections(self, repositories: Option<String>, tasks: Option<String>) -> Vec<String> {
        let errands = if self.errands.is_empty() {
            "None.".to_owned()
        } else {
            self.errands.join("\n")
        };
        let parts = [
            Some(format!(
                "The project, as project_overview gives it:\n\n{}",
                self.overview
            )),
            self.persons,
            Some(self.notes),
            repositories,
            Some(tasks.unwrap_or_else(|| {
                "Althar couldn't read the open tasks just now: list_tasks reads them.".to_owned()
            })),
            Some(self.finished),
            Some(format!(
                "Open errands (only their recorded next steps may act in a news turn):\n{errands}"
            )),
        ];
        (parts.into_iter().flatten())
            .chain(self.conversation)
            .collect()
    }
}

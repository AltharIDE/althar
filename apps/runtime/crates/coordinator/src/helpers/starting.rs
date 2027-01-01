//! A helper started on one of its task's changes (`start`, packages/runtime/src/coordinator/helpers.ts): in that change's
//! worktree, or in a copy of its own of it.

use std::path::Path;

use althar_domain::kinds;
use althar_kit::js;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{fields, set};
use althar_rt_sessions::sessions::Asked;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::copies::Copied;
use super::{AT_WORK_OR_WAITING, Helpers, IN_A_LIFE, NOT_STARTED, at_the_most, working};

/// A helper as its lead asks for one.
#[derive(Clone, Debug, Default)]
pub struct Start {
    pub task_id: String,
    pub name: String,
    pub brief: String,
    pub agent_id: String,
    pub model: Option<String>,
    /// Its model as people know it.
    pub model_name: String,
    pub effort: Option<String>,
    /// The change it is handed, by its name; the task's first where none is named.
    pub change: Option<String>,
    /// In a copy of its own of the change's worktree, not in it.
    pub in_copy: bool,
    /// In a copy, what it changes is kept as a commit for its lead to bring in.
    pub writes: bool,
}

/// The change a helper is handed, and the run its thread is part of.
struct Handed {
    folder_id: String,
    project_id: String,
    name: Option<String>,
    path: String,
    execution_id: String,
}

impl Start {
    fn copied(&self) -> bool {
        self.in_copy || self.writes
    }
}

/// A change as a lead is told of it.
pub(super) fn change_words(name: Option<&str>) -> String {
    name.map_or_else(
        || "the task’s change".to_owned(),
        |name| format!("“{name}”"),
    )
}

/// The change it is handed; or why it isn't, in words for its lead.
fn handed(
    connection: &Connection,
    device_id: &str,
    asked: &Start,
) -> Result<Result<Handed, String>, ReadError> {
    let task_id = asked.task_id.as_str();
    let at_work = working(connection, task_id)?;
    if at_work.len() >= AT_WORK_OR_WAITING {
        return Ok(Err(at_the_most(&at_work)));
    }
    let life = "SELECT count(*) FROM helpers WHERE task_id = ?1";
    let life: Option<i64> = first(connection, life, [task_id], |row| row.get(0))?;
    if life.unwrap_or_default() >= IN_A_LIFE {
        return Ok(Err(format!(
            "This task has had {IN_A_LIFE} helpers, its most: do the rest yourself, or tell the person."
        )));
    }
    let change = asked.change.as_deref();
    let folder = first(
        connection,
        "SELECT id, project_id, name, path FROM folders
          WHERE task_id = ?1 AND device_id = ?2 AND access = 'write' AND state = 'ready'
            AND reviewing IS NULL AND (?3 IS NULL AND name IS NULL OR lower(name) = lower(coalesce(?3, '')))
          ORDER BY created_at LIMIT 1",
        (task_id, device_id, change),
        |row| {
            Ok(Handed {
                folder_id: row.get(0)?,
                project_id: row.get(1)?,
                name: row.get(2)?,
                path: row.get(3)?,
                execution_id: String::new(),
            })
        },
    )?;
    let Some(folder) = folder else {
        return Ok(Err(match change {
            None => "This task has no worktree to hand a helper: take one with add_part first."
                .to_owned(),
            Some(change) => {
                format!("This task has no change \"{change}\" here: start_change starts one.")
            }
        }));
    };
    // The only one writing there until it reports; one in a copy of its own writes beside it.
    if !asked.copied()
        && let Some(busy) = writing_in(connection, &folder.folder_id)?
    {
        return Ok(Err(format!(
            "Helper \"{busy}\" works on {} already: hand this one another change, or wait for it.",
            change_words(folder.name.as_deref())
        )));
    }
    let run = "SELECT e.id FROM runs r JOIN workflow_executions e ON e.run_id = r.id
        WHERE r.task_id = ?1 ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1";
    let Some(execution_id) = first(connection, run, [task_id], |row| row.get(0))? else {
        return Ok(Err(
            "This task has never run, so it has nothing to hand a helper yet.".to_owned(),
        ));
    };
    Ok(Ok(Handed {
        execution_id,
        ..folder
    }))
}

/// The helper at work in a change's worktree itself, by its name; none where none is.
pub(super) fn writing_in(
    connection: &Connection,
    folder_id: &str,
) -> Result<Option<String>, ReadError> {
    let busy = "SELECT name FROM helpers WHERE folder_id = ?1 AND state = 'working' AND copy_path IS NULL LIMIT 1";
    first(connection, busy, [folder_id], |row| row.get(0))
}

impl Helpers {
    /// Starts a helper on one of the task's changes, the first unless named: what the lead is told, or why not.
    pub async fn start(&self, asked: Start) -> Result<String, ActError> {
        let name = js::slice_to(js::trim(&asked.name), 60);
        let name = if name.is_empty() {
            "Helper".to_owned()
        } else {
            name
        };
        let brief = js::trim(&asked.brief).to_owned();
        if brief.is_empty() {
            return Ok("Give the helper its brief: what to do, whole. It reads nothing of your conversation.".to_owned());
        }
        let (device_id, looked) = (self.parts().instance.device_id.clone(), asked.clone());
        let handed = self.read(move |connection| handed(connection, &device_id, &looked));
        let handed = match handed.await? {
            Ok(handed) => handed,
            Err(why) => return Ok(why),
        };
        let words = change_words(handed.name.as_deref());
        let making = self.parts().ledger.making();
        let (id, thread_id) = (making.id_as("hlp")?, making.id::<kinds::Thread>()?);
        let copy = if asked.copied() {
            // On a worker, the change is its branch as the worker pushes it now, which the workspace's copy then has.
            let back = &self.parts().work_back;
            if let Some(unpushed) = back.from_worker(&asked.task_id, None).await? {
                return Ok(format!(
                    "Althar couldn't copy {words} for the helper: {}",
                    unpushed.words
                ));
            }
            match Box::pin(self.copy_for(Path::new(&handed.path), &id)).await {
                Ok(copy) => Some(copy),
                Err(error) => {
                    tracing::warn!(%error, "Could not make a helper's copy");
                    return Ok(format!(
                        "Althar couldn't make a copy of {words} for the helper. Try again, or hand it the change itself."
                    ));
                }
            }
        } else {
            None
        };
        let made = (id.as_str(), thread_id.as_str(), name.as_str(), brief);
        self.keeps_started(&asked, &handed, made, copy.as_ref())
            .await?;
        let on = format!(
            "{} {words}",
            if copy.is_none() { "on" } else { "in a copy of" }
        );
        let model = &asked.model_name;
        if let Some(lead) = self.lead_thread_of(&asked.task_id).await? {
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("Helper · {name}, {on} ({model})."),
                "description" => Json::Null,
                // A row of the work's own, opening in place to what the helper does.
                "step" => fields! {
                    "kind" => "helper",
                    "name" => name.as_str(),
                    "branch" => format!("{on}, {model}"),
                    "toward" => Json::Null,
                    "thread" => thread_id.as_str(),
                },
            );
            self.say(&handed.project_id, &lead, said).await?;
        }
        let started = Box::pin(self.begins(&asked, &thread_id)).await;
        self.touch(&asked.task_id).await?;
        if let Err(error) = started {
            tracing::warn!(%error, "A helper couldn't start");
            self.ended(&id, "failed", Some(NOT_STARTED)).await?;
            return Ok(format!(
                "Helper \"{name}\" couldn't start on {model}: its agent didn't start. Start it again on another model, as you judge."
            ));
        }
        Ok(match copy {
            Some(_) => format!(
                "Started \"{name}\" on {model}, in a copy of its own of {words} as it stands now: {}. Its result comes to you as a new turn when it ends. Don't wait or poll for it, and don't say what it will find: carry on, or end your turn.",
                match asked.writes {
                    true =>
                        "what it changes there is kept as a commit, which its result names for you to bring in",
                    false => "what it changes there is thrown away",
                }
            ),
            None => format!(
                "Started \"{name}\" on {model}, in the worktree of {words}. Its result comes to you as a new turn when it ends. Don't wait or poll for it, don't write in that worktree meanwhile, and don't say what it will find: carry on with work it doesn't touch, or end your turn."
            ),
        })
    }

    async fn keeps_started(
        &self,
        asked: &Start,
        handed: &Handed,
        (id, thread_id, name, brief): (&str, &str, &str, String),
        copy: Option<&Copied>,
    ) -> Result<(), ActError> {
        let at = self.parts().ledger.making().timestamp()?;
        let (key, _) = id.split_at(id.len().saturating_sub(12));
        let node_key = format!("helper:{}", &id[key.len()..]);
        let thread = set!("threads";
            "id" => thread_id.to_owned(),
            "project_id" => handed.project_id.clone(),
            "kind" => "step".to_owned(),
            "task_id" => asked.task_id.clone(),
            "execution_id" => handed.execution_id.clone(),
            "node_key" => node_key,
            "created_at" => at.clone(),
        );
        let helper = set!("helpers";
            "id" => id.to_owned(),
            "task_id" => asked.task_id.clone(),
            "project_id" => handed.project_id.clone(),
            "thread_id" => thread_id.to_owned(),
            "folder_id" => handed.folder_id.clone(),
            "name" => name.to_owned(),
            "brief" => brief,
            "agent_id" => asked.agent_id.clone(),
            "model" => asked.model.clone(),
            "state" => "working".to_owned(),
            "started_at" => at,
            "copy_path" if copy.map(|copy| copy.path.clone()),
            "snapshot" if copy.map(|copy| copy.commit.clone()),
            "writes" if copy.map(|_| i64::from(asked.writes)),
        );
        self.write(move |writing| {
            writing.insert(&thread)?;
            Ok(writing.insert(&helper)?)
        })
        .await
    }

    async fn begins(&self, asked: &Start, thread_id: &str) -> Result<(), SessionError> {
        let starts = Asked {
            thread_id: thread_id.to_owned(),
            agent_id: asked.agent_id.clone(),
            model: asked.model.clone(),
            effort: asked.effort.clone(),
            account_id: None,
        };
        let started = self.sessions().start(starts).await;
        started.map_err(|failed| failed.error)?;
        let begin = self.message(thread_id, "Begin with what you were asked.", None)?;
        self.sessions().send(begin).await?;
        Ok(())
    }
}

//! The rows of what comes in: a task with its thread and its one folder, and a conversation as its thread's history. Each is
//! written in its caller's transaction, whole or not at all.

use std::path::PathBuf;

use althar_domain::{AggregateType, BroughtKind, OtherTool, TaskState, kinds};
use althar_record::json::Json;
use althar_record::states::tasks::new_task;
use althar_record::{Change, Fact, Writing, fields, set};
use althar_rt_place::elsewhere::conversations::{Conversation, Message, Role};
use althar_rt_place::projects::names::{free_slug, slugify};
use althar_rt_store::items::{At, Content};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::search_rows::index_task;
use althar_rt_store::{ActError, content};

use super::words::{agent_name, date_words, plural};
use super::{Bound, Project};

/// The most messages one conversation brings in: its latest, with a line saying how many earlier ones were left out.
const MOST: usize = 1_200;

/// Where a task's folder is.
pub(super) enum Folder {
    /// Another tool's worktree, where it is, on the branch it has; one with none yet has its branch named only.
    Theirs {
        id: String,
        path: String,
        branch: Option<String>,
        tool: OtherTool,
        /// How the project names its tasks' branches.
        rule: Option<String>,
    },
    /// An aside's copy of the default branch, made only once the person writes to it, under this folder.
    Copy(PathBuf),
}

/// A task made of what is brought in.
pub(super) struct Making {
    pub project: Project,
    pub binding: Bound,
    pub title: String,
    pub description: String,
    pub request: Option<String>,
    pub actor_id: String,
    pub device_id: String,
    pub folder: Folder,
    pub base_commit: Option<String>,
}

/// A task as it was made.
#[derive(Clone, Debug)]
pub(super) struct Made {
    pub task_id: String,
    pub thread_id: String,
}

/// What is kept as brought in, by its key, so it is found again and never made twice.
pub(super) struct Kept<'a> {
    pub key: &'a str,
    pub kind: BroughtKind,
    pub tool: OtherTool,
    pub task_id: Option<&'a str>,
    pub binding_id: Option<&'a str>,
}

pub(super) fn keeps(
    writing: &Writing<'_>,
    project_id: &str,
    kept: &Kept<'_>,
) -> Result<(), ActError> {
    writing.insert(&set!("brought_in";
        "project_id" => project_id.to_owned(),
        "key" => kept.key.to_owned(),
        "kind" => kept.kind.as_str().to_owned(),
        "tool" => kept.tool.as_str().to_owned(),
        "task_id" if kept.task_id.map(str::to_owned),
        "binding_id" if kept.binding_id.map(str::to_owned),
        "created_at" => writing.timestamp()?,
    ))?;
    Ok(())
}

impl Making {
    /// Makes the task, its thread and its one folder.
    pub fn write(&self, writing: &Writing<'_>) -> Result<Made, ActError> {
        let at = writing.timestamp()?;
        let (project, binding) = (&self.project, &self.binding);
        let (task_id, thread_id) = (writing.id::<kinds::Task>()?, writing.id::<kinds::Thread>()?);
        let taken: Vec<String> = writing.read(|connection| {
            let slugs = "SELECT slug FROM tasks WHERE project_id = ?1";
            rows(connection, slugs, [&project.id], |row| row.get(0)).map_err(ActError::from)
        })?;
        let slug = free_slug(&slugify(&self.title, "task"), &taken);
        let is_aside = matches!(self.folder, Folder::Copy(_));
        let columns = set!("tasks";
            "id" => task_id.clone(),
            "project_id" => project.id.clone(),
            "title" => self.title.clone(),
            "description" => self.description.clone(),
            "request" if self.request.clone(),
            "slug" => slug.clone(),
            "shelf" if is_aside.then(|| "scratch".to_owned()),
            "created_by_actor_id" => self.actor_id.clone(),
            "created_at" => at.clone(),
        );
        new_task(writing, TaskState::Open, columns, "Elsewhere.makeTask")?;
        writing.insert(&set!("threads";
            "id" => thread_id.clone(),
            "project_id" => project.id.clone(),
            "kind" => "task".to_owned(),
            "task_id" => task_id.clone(),
            "created_at" => at.clone(),
        ))?;
        writing.insert(&set!("task_repository_requirements";
            "id" => writing.id::<kinds::TaskRequirement>()?,
            "project_id" => project.id.clone(),
            "task_id" => task_id.clone(),
            "binding_id" => binding.id.clone(),
            "access" => "write".to_owned(),
            "base_ref" => binding.base.clone(),
        ))?;
        self.folder(writing, &task_id, &slug, &at)?;
        let said = |kind, payload: Json| {
            writing.record(&Fact {
                project_id: Some(&project.id),
                aggregate_type: AggregateType::Task,
                aggregate_id: &task_id,
                revision: 1,
                kind,
                payload,
                actor_id: &self.actor_id,
                command_id: None,
            })
        };
        let repositories = Json::List(vec![binding.slug.as_str().into()]);
        said(
            "task.created",
            fields! { "title" => self.title.as_str(), "repositories" => repositories, "brought" => true },
        )?;
        if is_aside {
            said("task.shelved", fields! { "shelf" => "scratch" })?;
        }
        Ok(Made { task_id, thread_id })
    }

    fn folder(
        &self,
        writing: &Writing<'_>,
        task_id: &str,
        slug: &str,
        at: &str,
    ) -> Result<(), ActError> {
        use althar_rt_place::policy::conventions::branch_for;

        let named = |rule: Option<&str>| branch_for(rule, None, slug);
        let (id, path, branch, branched, made_by) = match &self.folder {
            Folder::Theirs {
                id,
                path,
                branch,
                tool,
                rule,
            } => {
                // Detached, as Codex makes them: its branch is named now and made where its lead first writes.
                let on = branch.clone().unwrap_or_else(|| named(rule.as_deref()));
                (id.clone(), path.clone(), on, branch.is_some(), Some(*tool))
            }
            Folder::Copy(root) => {
                let path = root
                    .join(&self.project.slug)
                    .join(slug)
                    .join(&self.binding.slug);
                let path = path.to_string_lossy().into_owned();
                let id = writing.id::<kinds::Folder>()?;
                (id, path, named(None), false, None)
            }
        };
        // As a setup with nothing to run is recorded: done, so it never runs in a folder another tool set up.
        let set_up = made_by.map(|_| {
            fields! {
                "at" => at,
                "command" => Json::Null,
                "code" => Json::Null,
                "timedOut" => false,
                "last" => Json::Null,
            }
            .text()
        });
        writing.insert(&set!("folders";
            "id" => id,
            "project_id" => self.project.id.clone(),
            "task_id" => task_id.to_owned(),
            "binding_id" => self.binding.id.clone(),
            "device_id" => self.device_id.clone(),
            "access" => "write".to_owned(),
            "path" => path,
            "base_ref" => self.binding.base.clone().unwrap_or_else(|| "main".to_owned()),
            "base_commit" if self.base_commit.clone(),
            "branch" => branch,
            "state" => "ready".to_owned(),
            "created_at" => at.to_owned(),
            "branched_at" if branched.then(|| at.to_owned()),
            "made_by" if made_by.map(|tool| tool.as_str().to_owned()),
            "setup" if set_up,
        ))?;
        Ok(())
    }
}

/// An item in a thread, at the time it was said there: after what the thread has, in the order it is brought in.
pub(super) fn add_at(
    writing: &Writing<'_>,
    place: &At,
    content: &Content,
    at: &str,
    input_id: Option<&str>,
) -> Result<(), ActError> {
    let id = writing.id::<kinds::ThreadItem>()?;
    let sequence = next_in(writing, "thread_items", &place.thread_id)?;
    writing.insert(&set!("thread_items";
        "id" => id.clone(),
        "project_id" => place.project_id.clone(),
        "thread_id" => place.thread_id.clone(),
        "sequence" => sequence,
        "kind" => content.kind().as_str().to_owned(),
        "user_input_id" => input_id.map(str::to_owned),
        "content" => content.stored(),
        "created_at" => at.to_owned(),
    ))?;
    writing.notify(&Change {
        project_id: Some(&place.project_id),
        aggregate_type: AggregateType::ThreadItem,
        aggregate_id: &id,
        revision: 1,
    })?;
    Ok(())
}

fn next_in(writing: &Writing<'_>, table: &str, thread_id: &str) -> Result<i64, ActError> {
    let next = match table {
        "user_inputs" => {
            "SELECT coalesce(max(sequence), 0) + 1 FROM user_inputs WHERE thread_id = ?1"
        }
        _ => "SELECT coalesce(max(sequence), 0) + 1 FROM thread_items WHERE thread_id = ?1",
    };
    let next = writing.read(|connection| {
        first(connection, next, [thread_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    Ok(next.unwrap_or(1))
}

/// A conversation, whole, into a task's thread, after a line saying where it came from; recorded as brought in. One brought in
/// before stays as it is.
pub(super) fn brings_history(
    writing: &Writing<'_>,
    (project_id, made): (&str, &Made),
    (key, conversation): (&str, &Conversation),
    actor_id: &str,
    all: &[Message],
) -> Result<(), ActError> {
    let taken: Option<i64> = writing.read(|connection| {
        let taken = "SELECT 1 FROM brought_in WHERE project_id = ?1 AND key = ?2";
        first(connection, taken, [project_id, key], |row| row.get(0)).map_err(ActError::from)
    })?;
    if taken.is_some() {
        return Ok(());
    }
    let left = all.len().saturating_sub(MOST);
    let messages = &all[left..];
    let place = At::of(project_id, &made.thread_id);
    let agent = conversation.agent;
    // One with nothing said in it is kept as brought in, so it isn't offered again, with nothing in the thread.
    if let Some(oldest) = messages.first() {
        let begun = conversation
            .started_at
            .clone()
            .or_else(|| oldest.at.clone());
        let mut at = match begun {
            Some(at) => at,
            None => writing.timestamp()?,
        };
        let by_person = messages
            .iter()
            .filter(|one| one.role == Role::Person)
            .count();
        let mut said: Vec<String> = Vec::new();
        said.extend(conversation.started_at.as_deref().and_then(date_words));
        said.push(plural(
            i64::try_from(by_person).unwrap_or(i64::MAX),
            "prompt",
        ));
        if left > 0 {
            said.push(format!("the {left} earliest left out"));
        }
        let came = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => format!("From {}: “{}”", agent_name(agent), conversation.title),
            "description" => said.join(" · "),
            "role" => "brought",
            "brought" => fields! {
                "agent" => agent.as_str(),
                "id" => conversation.id.as_str(),
                "cwd" => conversation.cwd.as_str(),
            },
        );
        add_at(writing, &place, &came, &at, None)?;
        for message in messages {
            // Each at its own time, never before the one before it: the thread reads in the order it was said.
            if let Some(later) = message.at.as_ref().filter(|later| **later > at) {
                at.clone_from(later);
            }
            if message.role == Role::Agent {
                let reply = content!(AgentMessage; "text" => message.text.as_str(), "brought" => agent.as_str());
                add_at(writing, &place, &reply, &at, None)?;
                continue;
            }
            let input_id = writing.id::<kinds::UserInput>()?;
            writing.insert(&set!("user_inputs";
                "id" => input_id.clone(),
                "project_id" => project_id.to_owned(),
                "thread_id" => made.thread_id.clone(),
                "sequence" => next_in(writing, "user_inputs", &made.thread_id)?,
                "command_id" => writing.id::<kinds::Command>()?,
                "disposition" => "after_current".to_owned(),
                "body" => message.text.clone(),
                "author_actor_id" => actor_id.to_owned(),
                // Said and answered elsewhere: nothing waits to be sent.
                "state" => "delivered".to_owned(),
                "sender_kind" => "internal".to_owned(),
                "accepted_at" => at.clone(),
            ))?;
            let said = content!(UserMessage;
                "text" => message.text.as_str(),
                "sender" => fields! { "kind" => "internal" },
                "brought" => agent.as_str(),
            );
            add_at(writing, &place, &said, &at, Some(&input_id))?;
        }
    }
    let tool = OtherTool::from_word(agent.as_str()).unwrap_or(OtherTool::Hand);
    let kept = Kept {
        key,
        kind: BroughtKind::Conversation,
        tool,
        task_id: Some(&made.task_id),
        binding_id: None,
    };
    keeps(writing, project_id, &kept)?;
    // What the person said there is what the task is found by, as what they say here is.
    index_task(writing, &made.task_id)
}

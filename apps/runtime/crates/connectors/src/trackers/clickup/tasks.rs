//! ClickUp's tasks as they are read, with their workspaces' types and their parents, and who the account is.

use std::sync::{Arc, PoisonError};

use althar_kit::js::trim;

use super::answers::{Known, Task, Types, User, Workspace, Workspaces, said};
use super::{ClickUp, ReadTypes, named, not_found};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{Account, Issue, ParentSaid};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How long a workspace's task types are kept: five minutes.
const TYPES_KEPT: i64 = 5 * 60_000;

shape! {
    pub(super) struct Me { user: User }
    struct TaskType { id: Num, name: String }

    /// A workspace's task types, beside ClickUp's own Task.
    struct TaskTypes { custom_items: Vec<TaskType> }
}

althar_kit::js::patterns! {
    /// A custom task id, DEV-12, rather than ClickUp's own.
    CUSTOM = new(r"^[A-Za-z][A-Za-z0-9]*-\d+$");
}

impl ClickUp {
    pub(super) async fn account(&self) -> Result<Account, ConnectorFailed> {
        let Me { user } = self.get("/user").await?;
        Ok(user.account())
    }

    pub(super) async fn workspaces(&self) -> Result<Vec<Workspace>, ConnectorFailed> {
        let Workspaces { teams } = self.get("/team").await?;
        Ok(teams)
    }

    async fn task_by_id(&self, id: &str, team: Option<&str>) -> Result<Task, ConnectorFailed> {
        let of = team.map(|team| format!("&custom_task_ids=true&team_id={team}"));
        let of = of.unwrap_or_default();
        self.get(&format!("/task/{id}?include_markdown_description=true{of}"))
            .await
    }

    /// A task by its ref: ClickUp's id; a custom id with its workspace (`<workspace>/DEV-12`, as a link carries it); or a custom
    /// id alone, asked of each of the account's workspaces in turn.
    pub(super) async fn read_task(&self, reference: &str) -> Result<Task, ConnectorFailed> {
        let typed = trim(reference);
        let mut parts = typed.split('/');
        if let (Some(workspace), Some(custom)) = (parts.next(), parts.next()) {
            if !CUSTOM.test(custom) {
                return Err(not_found("task", typed));
            }
            let workspace = named(workspace, "workspace")?;
            return self.task_by_id(custom, Some(workspace)).await;
        }
        if !CUSTOM.test(typed) {
            return self.task_by_id(named(typed, "task")?, None).await;
        }
        for team in self.workspaces().await? {
            let workspace = named(&team.id, "workspace")?;
            let custom = encode_component(typed);
            match self.task_by_id(&custom, Some(workspace)).await {
                Err(refused) if matches!(refused.reason, Reason::NotFound | Reason::Rejected) => {}
                found => return found,
            }
        }
        Err(not_found("task", typed))
    }

    async fn read_types(&self, team: &str) -> Result<Types, ConnectorFailed> {
        let team = named(team, "workspace")?;
        let answer: TaskTypes = self.get(&format!("/team/{team}/custom_item")).await?;
        let types = answer.custom_items.into_iter();
        Ok(types.map(|kind| (kind.id, kind.name)).collect())
    }

    /// A workspace's task types by id, read at most every five minutes; none where they can't be read (a plan without them).
    pub(super) async fn types_of(&self, team: &str) -> Result<Option<Arc<Types>>, ConnectorFailed> {
        let kept = || self.types.lock().unwrap_or_else(PoisonError::into_inner);
        let now = self.http.now();
        let had = kept().get(team).cloned();
        if let Some(had) = had.filter(|had| now - had.at < TYPES_KEPT) {
            return Ok(had.types);
        }
        named(team, "workspace")?;
        let types = self.read_types(team).await.ok().map(Arc::new);
        let read = ReadTypes {
            at: now,
            types: types.clone(),
        };
        kept().insert(team.to_owned(), read);
        Ok(types)
    }

    /// Tasks as issues, with their workspaces' types, and the parents among them.
    pub(super) async fn issues_of(&self, tasks: &[Task]) -> Result<Vec<Issue>, ConnectorFailed> {
        let mut types: Vec<(&String, Option<Arc<Types>>)> = Vec::new();
        for team in tasks.iter().filter_map(|task| said(&task.team_id)) {
            if types.iter().all(|(known, _)| *known != team) {
                types.push((team, self.types_of(team).await?));
            }
        }
        let parents = tasks.iter().map(|task| (task.id.clone(), task.as_parent()));
        let parents: Vec<(String, ParentSaid)> = parents.collect();
        let issue = |task: &Task| {
            let team = said(&task.team_id);
            let types = types.iter().find(|(known, _)| Some(*known) == team);
            task.issue(Known {
                types: types.and_then(|(_, types)| types.as_deref()),
                parents: &parents,
            })
        };
        Ok(tasks.iter().map(issue).collect())
    }

    /// A task as an issue, with its type and, where it is a subtask, its parent's key and title, read for it.
    pub(super) async fn issue(&self, reference: &str) -> Result<Issue, ConnectorFailed> {
        let task = self.read_task(reference).await?;
        let mut parents = Vec::new();
        if let Some(parent) = said(&task.parent) {
            let found = self.read_task(parent).await.ok();
            parents.extend(found.map(|found| (parent.clone(), found.as_parent())));
        }
        let types = match said(&task.team_id) {
            None => None,
            Some(team) => self.types_of(team).await?,
        };
        Ok(task.issue(Known {
            types: types.as_deref(),
            parents: &parents,
        }))
    }
}

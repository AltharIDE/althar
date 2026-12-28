//! ClickUp's tasks as they are found and listed: by key, on a list, or in every workspace the account is in.

use althar_kit::js::trim;

use super::answers::Task;
use super::{CLICKUP_TRACKING, ClickUp, PRODUCT, named};
use crate::dates::date_parse;
use crate::errors::{ConnectorFailed, Reason};
use crate::http::together;
use crate::model::{
    Asked, Issue, IssuePage, IssueQuery, IssueState, Mine, cant_find, in_issue_state, page_at,
};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// A page of tasks is a hundred; ten of them are read before the rest is left unread, and the log says so.
const PAGE: usize = 100;
const PAGES: usize = 10;

/// How many of the account's tasks are listed where it isn't said.
const MINE: usize = 50;

shape! {
    struct Tasks { tasks: Vec<Task>, last_page?: Option<bool> }
}

impl ClickUp {
    /// The tasks a list of ClickUp's gives, a page of a hundred at a time, newest change first: a list's, or a workspace's. What
    /// it narrows by itself is asked of it; the rest is Althar's, after.
    async fn tasks_at(
        &self,
        path: &str,
        query: &IssueQuery,
        me: Option<&str>,
    ) -> Result<Vec<Task>, ConnectorFailed> {
        let mut filters = vec![
            "order_by=updated".to_owned(),
            "subtasks=true".to_owned(),
            "include_markdown_description=true".to_owned(),
            format!("include_closed={}", query.state != IssueState::Open),
        ];
        filters.extend(me.map(|me| format!("assignees[]={}", encode_component(me))));
        let labels = query.labels.iter().flatten().map(|label| trim(label));
        let labels = labels.filter(|label| !label.is_empty());
        filters.extend(labels.map(|label| format!("tags[]={}", encode_component(label))));
        let since = query.updated_since.as_deref().and_then(date_parse);
        filters.extend(since.map(|since| format!("date_updated_gt={}", since - 1)));
        let filters = filters.join("&");
        let mut tasks = Vec::new();
        for page in 0..PAGES {
            let answer: Tasks = self.get(&format!("{path}?page={page}&{filters}")).await?;
            let last = answer.tasks.len() < PAGE || answer.last_page == Some(Some(true));
            tasks.extend(answer.tasks);
            if last {
                return Ok(tasks);
            }
        }
        tracing::warn!("ClickUp: read {PAGES} pages of {path}, and left the rest unread");
        Ok(tasks)
    }

    /// The tasks of every workspace the account is in, so many workspaces at once.
    async fn tasks_everywhere(
        &self,
        at_once: usize,
        query: &IssueQuery,
        me: Option<&str>,
    ) -> Result<Vec<Task>, ConnectorFailed> {
        let teams = self.workspaces().await?;
        let mut asking: Vec<Asked<'_, Vec<Task>>> = Vec::new();
        for team in &teams {
            asking.push(Box::pin(async move {
                let team = named(&team.id, "workspace")?;
                let path = format!("/team/{team}/task");
                self.tasks_at(&path, query, me).await
            }));
        }
        Ok(together(at_once, asking).await?.concat())
    }

    /// The tasks keys name, each read by its key, on a list where one is asked: a key no task has is left out.
    async fn keyed_tasks(
        &self,
        keys: &[String],
        container: Option<&str>,
    ) -> Result<Vec<Task>, ConnectorFailed> {
        let mut each: Vec<&str> = Vec::new();
        for key in keys.iter().map(|key| trim(key)) {
            if !key.is_empty() && !each.contains(&key) {
                each.push(key);
            }
        }
        let mut asking: Vec<Asked<'_, Option<Task>>> = Vec::new();
        for key in each {
            asking.push(Box::pin(async move {
                match self.read_task(key).await {
                    Err(refused) if refused.reason == Reason::NotFound => Ok(None),
                    task => task.map(Some),
                }
            }));
        }
        let found = together(4, asking).await?.into_iter().flatten();
        let there = |task: &Task| container.is_none_or(|list| task.list.id == list);
        Ok(found.filter(there).collect())
    }

    /// Tasks by key; else a list's; else every workspace's the account is in. Tags, the account's own and a moment since are asked
    /// of ClickUp; what it can't narrow by, Althar does (`IssueQuery::matches`), and pages through them by offset.
    pub(super) async fn find(&self, query: &IssueQuery) -> Result<IssuePage, ConnectorFailed> {
        let refused = CLICKUP_TRACKING.unfindable(query);
        if !refused.is_empty() {
            let refused: Vec<&str> = refused.iter().map(|filter| filter.as_str()).collect();
            let why = refused.join(" or ");
            let why = format!("Althar can’t find ClickUp tasks by {why}");
            return Err(cant_find(PRODUCT, why));
        }
        let me = if query.mine == Some(true) {
            Some(self.account().await?.id)
        } else {
            None
        };
        let me = me.as_deref();
        let keys = query.keys.as_deref().unwrap_or_default();
        let container = query.container.as_deref();
        let tasks = match container {
            _ if !keys.is_empty() => self.keyed_tasks(keys, container).await?,
            Some(list) => {
                let path = format!("/list/{}/task", named(list, "list")?);
                self.tasks_at(&path, query, me).await?
            }
            None => self.tasks_everywhere(2, query, me).await?,
        };
        // Each once, where it first came, as it last did.
        let mut issues: Vec<Issue> = Vec::new();
        for issue in self.issues_of(&tasks).await? {
            match issues.iter_mut().find(|had| had.id == issue.id) {
                Some(had) => *had = issue,
                None => issues.push(issue),
            }
        }
        issues.retain(|issue| query.matches(issue, me));
        Ok(page_at(&issues, query.cursor.as_deref(), query.limit))
    }

    /// The tasks assigned to the account, not done or cancelled, on its workspaces; on a list of that name where one is given.
    pub(super) async fn mine(&self, which: &Mine) -> Result<Vec<Issue>, ConnectorFailed> {
        let me = self.account().await?.id;
        let limit = which.limit.unwrap_or(MINE);
        let query = IssueQuery::of(IssueState::Open, limit);
        let tasks = self.tasks_everywhere(1, &query, Some(&me)).await?;
        let mut issues = self.issues_of(&tasks).await?;
        issues.retain(|issue| {
            in_issue_state(IssueState::Open, issue.status.category)
                && (which.container.is_none() || issue.container == which.container)
        });
        Ok(page_at(&issues, None, limit).issues)
    }
}

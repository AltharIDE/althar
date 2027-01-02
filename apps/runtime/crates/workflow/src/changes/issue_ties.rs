//! The issues a task comes from (`attach`, `allOfTask` and `started`, packages/runtime/src/connections/issues/issues.ts): tied
//! to it, on any tracker, and moved to their tracker's In Progress as its work begins, each once.

use althar_connectors::model::Started;
use althar_connectors::products::product_info;
use althar_domain::{AggregateType, kinds};
use althar_record::json::Json;
use althar_record::states::links::{Seen, keep_snapshot, seen as with_snapshot};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::connections::{IssueRead, Unread};
use althar_rt_read::project;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::search_rows::index_task;
use althar_rt_store::{ActError, Lane, ReadError, content};

use super::Changes;
use super::opening::{IssueLink, issues_of};
use super::records::{Snapshot, json_of};
use super::turns::Listening;
use crate::drafts::{Came, Pulled};
use crate::failed::Failed;
use crate::outward::Action;

/// An issue as its tie to a task keeps it: what a picker lists, without its words.
fn kept(read: &IssueRead) -> Json {
    let issue = &read.issue;
    let mut kept = fields! {
        "product" => read.product.as_str(),
        "ref" => issue.reference.as_str(),
        "key" => issue.key.as_str(),
        "title" => issue.title.as_str(),
        "url" => issue.url.as_str(),
        "status" => json_of(&issue.status),
        "priority" => json_of(&issue.priority),
        "container" => json_of(&issue.container),
        "updatedAt" => json_of(&issue.updated_at),
    };
    let made = json_of(&issue.created_at);
    if made != Json::Null {
        kept.set_before("createdAt", made, &[]);
    }
    kept
}

/// Ties a task to an issue as read: one it came from already is as its tracker has it now.
fn tie(
    writing: &Writing<'_>,
    actor_id: &str,
    (project_id, task_id): (&str, &str),
    read: &IssueRead,
) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    let (product, issue) = (read.product.as_str(), &read.issue);
    let had: Option<String> = writing.read(|connection| {
        let tied = "SELECT id FROM external_links WHERE task_id = ?1 AND kind = 'issue' AND product = ?2 AND external_id = ?3";
        let of = [task_id, product, &issue.reference];
        first(connection, tied, of, |row| row.get(0)).map_err(ActError::from)
    })?;
    if let Some(had) = had {
        let seen = Seen {
            snapshot: kept(read),
            set: set!("external_links"; "updated_at" => at),
            by: "Issues.attach",
        };
        keep_snapshot(writing, &had, seen)?;
        return touch_card(writing, task_id);
    }
    let id = writing.id::<kinds::ExternalLink>()?;
    let columns = set!("external_links";
        "id" => id.clone(),
        "project_id" => project_id.to_owned(),
        "task_id" => task_id.to_owned(),
        "connection_id" => read.connection_id.clone(),
        "product" => product.to_owned(),
        "kind" => "issue".to_owned(),
        "external_id" => issue.reference.clone(),
        "ref" => issue.reference.clone(),
        "key" => issue.key.clone(),
        "url" => issue.url.clone(),
    );
    writing.insert(
        &with_snapshot(columns, &kept(read))
            .with("created_at", at.clone())
            .with("updated_at", at),
    )?;
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::ExternalLink,
        aggregate_id: &id,
        revision: 1,
        kind: "external_link.issue_attached",
        payload: fields! { "key" => issue.key.as_str(), "url" => issue.url.as_str() },
        actor_id,
        command_id: None,
    })?;
    index_task(writing, task_id)?;
    touch_card(writing, task_id)
}

/// What kept an issue where it was, in a line: the tracker's own words where it gave some.
fn why_not(error: &Failed) -> String {
    use althar_kit::errors::ErrorCode;
    match error {
        Failed::Host(failed) => {
            let ends = |last: char| last == '.' || althar_kit::js::is_space(last);
            failed.message.trim_end_matches(ends).to_owned()
        }
        Failed::Act(ActError::Refused(code)) if **code == ErrorCode::OutwardUncertain => {
            "its answer was lost, so it may or may not have moved".to_owned()
        }
        _ => "something went wrong".to_owned(),
    }
}

/// A tie as its issue is moved by it.
struct Tied {
    issue: IssueLink,
    connection_id: String,
    thread_id: String,
    snapshot: Json,
}

impl Changes {
    /// An issue an agent or the person names, read for a task that is to come from it.
    pub async fn read_issue(&self, project_id: &str, named: &str) -> Result<IssueRead, Unread> {
        let listening = &self.0.listening;
        let project = project_id.to_owned();
        let bound = listening.reads.run(Lane::Background, move |connection| {
            project::tracker(connection, &project)
        });
        let bound = match bound.await {
            Ok(bound) => bound.map(|bound| bound.connection_id),
            // A project that isn't there has no tracker of its own, as one that says none.
            Err(ReadError::NotFound { .. }) => None,
            Err(error) => return Err(error.into()),
        };
        let read = (listening.connections).read_issue(named, project_id, bound.as_deref());
        read.await
    }

    /// Ties a task to an issue it comes from, beside any it came from already.
    pub async fn attach_issue(
        &self,
        (project_id, task_id): (&str, &str),
        read: IssueRead,
    ) -> Result<(), ActError> {
        let listening = &self.0.listening;
        let actor = listening.instance.person_id.clone();
        let (project, task) = (project_id.to_owned(), task_id.to_owned());
        let tying = move |writing: &Writing<'_>| tie(writing, &actor, (&project, &task), &read);
        listening.ledger.write(None, tying).await
    }

    /// Moves each issue a task came from to its tracker's In Progress, as the task's first step starts: apart, each once. Its
    /// thread says how that went; nothing it meets fails the task.
    pub fn issues_started(&self, task_id: &str) {
        let (inner, task_id) = (self.0.clone(), task_id.to_owned());
        let listening = &self.0.listening;
        let starting = async move {
            if let Err(error) = inner.listening.start_issues(&task_id).await {
                tracing::warn!(%error, "Could not move a task’s issue to In Progress");
            }
        };
        (listening.background).fork("Changes.issuesStarted", &listening.scope, starting);
    }
}

impl Listening {
    /// Moves a task's issues on with its pull request, as `seen` has it, which opened or merged: apart, as nothing it meets
    /// holds the pull request up.
    pub(super) fn issues_follow(&self, task_id: &str, came: Came, seen: &Snapshot) {
        let Some(drafts) = self.drafts.get().cloned() else {
            return;
        };
        let (policies, task_id) = (self.policies.clone(), task_id.to_owned());
        let pulled = Pulled {
            name: seen.name(),
            url: seen.url().to_owned(),
        };
        let following = async move {
            let moving = drafts.follow_pull_request(&policies, &task_id, (came, &pulled));
            if let Err(error) = moving.await {
                tracing::warn!(%error, "Could not move a task’s issues with its pull request");
            }
        };
        drop((self.background).fork("Changes.issuesFollow", &self.scope, following));
    }

    async fn start_issues(&self, task_id: &str) -> Result<(), Failed> {
        let task = task_id.to_owned();
        let links = self.read(move |connection| issues_of(connection, &task));
        // Each on its own: one its tracker refuses leaves the others to move.
        for link in links.await? {
            if let Err(error) = Box::pin(self.start_issue(task_id, link)).await {
                tracing::warn!(%error, "Could not move one of a task’s issues to In Progress");
            }
        }
        Ok(())
    }

    /// A tie whose issue is to be moved: none where its rules leave issues be, or it was moved, or tried, before, as a task
    /// started again, by a plan after its first, leaves its issue to the person.
    async fn to_start(&self, task_id: &str, issue: IssueLink) -> Result<Option<Tied>, Failed> {
        let Some(connection_id) = issue.connection_id.clone() else {
            return Ok(None);
        };
        if !(self.policies.current(&issue.project_id).await?.rules).moves_issues() {
            return Ok(None);
        }
        let (task, id) = (task_id.to_owned(), issue.id.clone());
        let read = self.read(move |connection| {
            let before = "SELECT 1 FROM record_events WHERE aggregate_type = 'external_link' AND aggregate_id = ?1
              AND type IN ('external_link.issue_started', 'external_link.issue_start_failed') LIMIT 1";
            if first(connection, before, [&id], |_| Ok(()))?.is_some() {
                return Ok(None);
            }
            let thread = "SELECT t.id, x.snapshot FROM external_links x JOIN threads t ON t.task_id = x.task_id AND t.kind = 'task'
              WHERE x.id = ?1 AND x.task_id = ?2";
            first(connection, thread, [&id, &task], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
        });
        Ok(read.await?.map(|(thread_id, snapshot)| Tied {
            issue,
            connection_id,
            thread_id,
            snapshot: Json::parse(&snapshot).unwrap_or(Json::Null),
        }))
    }

    /// The issue moved, as it is now, not as it was when the task was drafted: one someone started meanwhile is left as it is.
    /// None on a tracker with no In Progress of its own.
    async fn moves_on(&self, tied: &Tied) -> Result<Option<Started>, Failed> {
        let (_, adapters) = self.connections.adapters(&tied.connection_id).await?;
        let Some(tracker) = adapters.tracker.filter(|it| it.capabilities().starts) else {
            return Ok(None);
        };
        let issue = tracker.issue(&tied.issue.reference).await?;
        let action = Action {
            project_id: tied.issue.project_id.clone(),
            subject: ("external_link", tied.issue.id.clone()),
            target: format!("{}:{}", tracker.product().as_str(), tied.issue.key),
            operation: "start_issue",
            key: format!("start_issue:{}", tied.issue.id),
            request: fields! { "from" => issue.status.name.as_str() },
            // Moving it again moves nothing: one already started is left as it is.
            retryable: true,
            again: None,
        };
        let started = self
            .outside
            .act(action, None, |_| true, tracker.start(&issue));
        Ok(Some(started.await?))
    }

    async fn start_issue(&self, task_id: &str, issue: IssueLink) -> Result<(), Failed> {
        let Some(tied) = self.to_start(task_id, issue).await? else {
            return Ok(());
        };
        let started = match self.moves_on(&tied).await {
            Ok(None) => return Ok(()),
            Ok(Some(started)) => Ok(started),
            Err(Failed::Act(ActError::Read(ReadError::NotFound { .. }))) => {
                let product = product_info(&tied.issue.product);
                let name = product.map_or("its tracker", |info| info.name);
                Err(format!("Althar isn’t connected to {name} any more"))
            }
            Err(error) => {
                if !matches!(error, Failed::Host(_)) {
                    tracing::warn!(%error, "Could not move an issue to In Progress");
                }
                Err(why_not(&error))
            }
        };
        let (system, task_id) = (self.instance.system_id.clone(), task_id.to_owned());
        let keeping = move |writing: &Writing<'_>| {
            keep_started(writing, &system, &tied, &started)?;
            touch_card(writing, &task_id)
        };
        Ok(self.ledger.write(None, keeping).await?)
    }
}

/// What became of an issue's move, on its tie, whose card shows it as it is now, and in its task's thread: one already
/// started, or past it, is left without a word.
fn keep_started(
    writing: &Writing<'_>,
    system_id: &str,
    tied: &Tied,
    started: &Result<Started, String>,
) -> Result<(), ActError> {
    let (issue, key) = (&tied.issue, tied.issue.key.as_str());
    let set = set!("external_links"; "updated_at" => writing.timestamp()?);
    let (revision, kind, payload, title) = match started {
        Ok(started) => {
            let status = json_of(&started.status);
            let mut snapshot = tied.snapshot.clone();
            snapshot.set_before("status", status.clone(), &[]);
            let seen = Seen {
                snapshot,
                set,
                by: "Issues.started",
            };
            let payload = fields! { "key" => key, "moved" => started.moved, "status" => status };
            let title = started
                .moved
                .then(|| format!("Moved {key} to {}", started.status.name));
            let revision = keep_snapshot(writing, &issue.id, seen)?;
            (revision, "external_link.issue_started", payload, title)
        }
        Err(why) => {
            let payload = fields! { "key" => key, "error" => why.as_str() };
            let title = format!("Couldn’t move {key} to In Progress: {why}");
            let revision = writing.change(&issue.id, &set)?;
            let kind = "external_link.issue_start_failed";
            (revision, kind, payload, Some(title))
        }
    };
    writing.record(&Fact {
        project_id: Some(&issue.project_id),
        aggregate_type: AggregateType::ExternalLink,
        aggregate_id: &issue.id,
        revision,
        kind,
        payload,
        actor_id: system_id,
        command_id: None,
    })?;
    if let Some(title) = title {
        let notice = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => title,
            "description" => Json::Null,
        );
        let at = At::of(&issue.project_id, &tied.thread_id);
        add_item(writing, &at, &notice)?;
    }
    Ok(())
}

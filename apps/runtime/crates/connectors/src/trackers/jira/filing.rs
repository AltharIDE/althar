//! An issue filed in one of Jira's projects, and the projects there are.

use althar_kit::clock::iso_of_millis;
use serde_json::{Value, json};

use super::Jira;
use super::choices::{IssueType, jira_label_of};
use super::jql::distinct;
use super::priorities::priority_for;
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Page, paged};
use crate::json::fields;
use crate::model::{
    Choice, Container, Issue, NewIssue, Priority, Status, StatusCategory, one_assignee,
};
use crate::shape::shape;

/// How many projects a page of Cloud's project search holds: its most.
const PROJECTS: usize = 100;

shape! {
    struct Project { id: String, key: String, name: String }
    struct Projects { values: Vec<Project>, last("isLast")?: bool }
    struct Filed { id: String, key: String }
}

althar_kit::js::patterns! {
    OF_LABELS = any_case(r"\blabels\b");
    OF_PRIORITY = any_case(r"\bpriority\b");
}

/// What an issue is filed with that its project's screen may not have.
struct Extras<'a> {
    labels: &'a [String],
    priority: Option<&'a String>,
}

impl Jira {
    /// A project, by its key, is where a Jira issue is filed: on Cloud, those with the latest issue first, a page at a time; Data
    /// Center lists them all at once.
    pub(super) async fn containers(&self) -> Result<Vec<Container>, ConnectorFailed> {
        let projects: Vec<Project> = if self.cloud {
            let pages = paged(0, |start: usize| async move {
                let Projects { values, last } = self
                    .get(&format!(
                        "/project/search?maxResults={PROJECTS}&orderBy=-lastIssueUpdatedTime&startAt={start}"
                    ))
                    .await?;
                let read = values.len();
                Ok(Page {
                    items: values,
                    next: (last != Some(true) && read >= PROJECTS).then_some(start + read),
                })
            });
            pages.await?
        } else {
            self.get("/project").await?
        };
        let container = |project: Project| Container {
            id: project.key.clone(),
            key: Some(project.key),
            name: project.name,
        };
        Ok(projects.into_iter().map(container).collect())
    }

    /// The type an issue Althar files is, by its id: a Task where the project has one, or else its first that isn't a sub-task,
    /// which needs a parent.
    async fn type_for(&self, project: &str) -> Result<String, ConnectorFailed> {
        let types: Vec<IssueType> = self.types_in(project).await?.filed().collect();
        let task = |one: &&IssueType| one.name.to_lowercase() == "task";
        let kind = types.iter().find(task).or(types.first());
        kind.map(|kind| kind.id.clone()).ok_or_else(|| {
            let message = format!(
                "The project {project} has no type of issue Althar can file: sub-tasks need a parent"
            );
            self.failed(Reason::Rejected, message)
        })
    }

    async fn file(&self, filing: &Value, with: &Extras<'_>) -> Result<Filed, ConnectorFailed> {
        let mut filing = filing.clone();
        if let Some(fields) = filing.as_object_mut() {
            if !with.labels.is_empty() {
                fields.insert("labels".to_owned(), json!(with.labels));
            }
            if let Some(id) = with.priority {
                fields.insert("priority".to_owned(), json!({ "id": id }));
            }
        }
        let filing = json!({ "fields": filing });
        self.call("POST", "/issue", Some(&filing)).await
    }

    pub(super) async fn create(
        &self,
        project: &str,
        draft: &NewIssue,
    ) -> Result<Issue, ConnectorFailed> {
        let given = draft.fields.clone().unwrap_or_default();
        // The type chosen, or else the one Althar files.
        let kind = match given.kind {
            Some(kind) => kind.id,
            None => self.type_for(project).await?,
        };
        let labels = draft.labels.iter().map(|label| jira_label_of(label));
        let labels = distinct(labels.filter(|label| !label.is_empty()));
        // A priority by the site's own name for it; a site with none of that level files it at its default.
        let priority = match draft.priority {
            None | Some(Priority::None) => None,
            Some(level) => {
                let priorities = self.priorities().await.unwrap_or_default();
                priority_for(&priorities, level).map(|one| one.id.clone())
            }
        };
        // What else it is filed with, of what `creates` holds; none given leaves the project's default.
        let assignee = one_assignee(given.assignee.as_ref().and_then(Option::as_ref));
        let by_id = |choice: &Choice| json!({ "id": choice.id });
        let version = given.milestone.iter().flatten().next();
        let components = given.components.filter(|all| !all.is_empty());
        let parent = given.parent.iter().flatten().next();
        let due = given.due.iter().flatten().next();
        let filing = fields([
            ("project", Some(json!({ "key": project }))),
            ("issuetype", Some(json!({ "id": kind }))),
            ("summary", Some(json!(draft.title))),
            (
                "description",
                (!draft.body.is_empty()).then(|| self.text_of(&draft.body)),
            ),
            (
                "assignee",
                assignee.map(|one| self.user_of(Some(one.id.as_str()))),
            ),
            (
                "fixVersions",
                version.map(|version| json!([by_id(version)])),
            ),
            (
                "components",
                components.map(|all| all.iter().map(by_id).collect()),
            ),
            ("parent", parent.map(|parent| json!({ "key": parent.key }))),
            ("duedate", due.map(|due| json!(due))),
        ]);
        let mut with = Extras {
            labels: &labels,
            priority: priority.as_ref(),
        };
        // Jira makes any label it is given, but a project whose screen has no labels refuses them, as one without priorities
        // refuses a priority: the issue is filed without what its screen refused.
        let filed = match self.file(&filing, &with).await {
            Err(refused) if refused.reason == Reason::Rejected => {
                let labels = OF_LABELS.test(&refused.message);
                let priority = OF_PRIORITY.test(&refused.message);
                let without =
                    (labels && !with.labels.is_empty()) || (priority && with.priority.is_some());
                if !without {
                    return Err(refused);
                }
                if labels {
                    with.labels = &[];
                }
                if priority {
                    with.priority = None;
                }
                self.file(&filing, &with).await?
            }
            filed => filed?,
        };
        // Filed: a failed read of it now is no reason to file it again, so it is what was sent.
        let now = self.http.now();
        if let Ok(issue) = self.issue(&filed.key).await {
            return Ok(issue);
        }
        let now = iso_of_millis(now);
        Ok(Issue {
            id: filed.id,
            url: self.page_of(&filed.key),
            reference: filed.key.clone(),
            key: filed.key,
            title: draft.title.clone(),
            body: draft.body.clone(),
            status: Status {
                name: "To Do".to_owned(),
                category: StatusCategory::Todo,
            },
            priority: None,
            assignees: Vec::new(),
            labels: with.labels.to_vec(),
            container: Some(project.to_owned()),
            updated_at: now.clone(),
            created_at: Some(now),
            project: None,
            milestone: None,
            cycle: None,
            parent: None,
            kind: None,
            due: None,
            estimate: None,
            components: None,
        })
    }
}

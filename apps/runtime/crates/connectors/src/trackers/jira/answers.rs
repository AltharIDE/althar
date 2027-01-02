//! What Jira answers with, and the same as Althar has it.

use serde_json::Value;

use super::Jira;
use super::priorities::level_of;
use super::text::{AdfNode, adf_of, markdown_of_adf, markdown_of_wiki, wiki_of};
use crate::dates::{date_parse, iso};
use crate::model::{
    self, Account, Choice, Issue, ParentSaid, Person, PrioritySaid, Status, StatusCategory,
};
use crate::shape::{Either, shape};

/// The fields an issue is read with.
pub(super) const FIELDS: &str = "summary,description,status,priority,assignee,labels,project,updated,created,resolution,fixVersions,components,parent,issuetype,duedate";

shape! {
    /// Someone on Jira Cloud.
    pub(super) struct CloudUser {
        id("accountId"): String,
        name("displayName")?: String,
        email("emailAddress")?: String,
        kind("accountType")?: String,
    }

    /// Someone on Data Center.
    pub(super) struct ServerUser { login("name"): String, key?: String, name("displayName")?: String }

    /// One of a project's versions, components or priorities, by its id and name.
    pub(super) struct Named { id: String, name: String }

    pub(super) struct Name { name: String }
    pub(super) struct CategoryKey { key: String }

    /// A status, and the category it is in.
    pub(super) struct StatusAnswer { name: String, category("statusCategory")?: CategoryKey }

    pub(super) struct ProjectName { key: String, name: String }
    pub(super) struct Summary { summary?: String }
    pub(super) struct ParentAnswer { key: String, fields?: Summary }

    pub(super) struct IssueFields {
        summary: String,
        description?: Option<Text>,
        status: StatusAnswer,
        priority?: Option<Name>,
        assignee?: Option<User>,
        labels?: Vec<String>,
        project?: ProjectName,
        updated: String,
        created?: String,
        resolution?: Option<Name>,
        versions("fixVersions")?: Option<Vec<Named>>,
        components?: Option<Vec<Name>>,
        parent?: Option<ParentAnswer>,
        kind("issuetype")?: Option<Name>,
        due("duedate")?: Option<String>,
    }

    pub(super) struct IssueAnswer { id: String, key: String, fields: IssueFields }

    pub(super) struct Transition {
        id: String,
        available("isAvailable")?: bool,
        to: StatusAnswer,
    }

    /// The transitions an issue's workflow offers it now, each into a status and its category.
    pub(super) struct Transitions { transitions: Vec<Transition> }
}

/// Someone on Jira Cloud, by account id; on Data Center, by user name and key.
pub(super) type User = Either<CloudUser, ServerUser>;

/// Text as each edition writes it: ADF on Cloud, wiki markup on Data Center.
pub(super) type Text = Either<String, AdfNode>;

althar_kit::js::patterns! {
    /// Resolutions that close an issue without its work done: Won't Do, Duplicate, Cannot Reproduce and their kind.
    UNDONE = any_case(r"\b(won['’]?t|duplicate|invalid|incomplete|cannot reproduce|can['’]?t reproduce|not an? (bug|problem|issue)|works (for me|as designed|as intended)|declined|rejected|abandoned|obsolete|out of date|auto closed|later|cancell?ed)\b");
    TRIAGE = any_case(r"triage");
    BACKLOG = any_case(r"backlog");
    /// A time's zone as Jira writes it, with no colon.
    ZONED = new(r"[+-]\d\d\d\d$");
}

/// A status's category, as every tracker's statuses fall into: Jira's three (`new`, `indeterminate`, `done`), with a backlog or
/// triage told by the status's name, and a done issue resolved as not done cancelled.
pub fn category_of(
    category: Option<&str>,
    status: &str,
    resolution: Option<&str>,
) -> StatusCategory {
    match category {
        Some("indeterminate") => StatusCategory::Started,
        Some("done") if resolution.is_some_and(|why| UNDONE.test(why)) => StatusCategory::Cancelled,
        Some("done") => StatusCategory::Done,
        _ if TRIAGE.test(status) => StatusCategory::Triage,
        _ if BACKLOG.test(status) => StatusCategory::Backlog,
        _ => StatusCategory::Todo,
    }
}

/// Jira's time (`2026-10-01T09:00:00.000+0200`) as the model's, in UTC, so it sorts with other trackers'.
pub(super) fn iso_of(at: &str) -> String {
    let parsed = if ZONED.test(at) {
        let hours = at.len().saturating_sub(2);
        let (before, minutes) = at.split_at_checked(hours).unwrap_or((at, ""));
        date_parse(&format!("{before}:{minutes}"))
    } else {
        date_parse(at)
    };
    parsed.and_then(iso).unwrap_or_else(|| at.to_owned())
}

/// What Althar knows someone by where Jira takes a person: Cloud's account id, Data Center's user name.
pub(super) fn taken_as(user: &User) -> &String {
    match user {
        Either::A(user) => &user.id,
        Either::B(user) => &user.login,
    }
}

pub(super) fn person_of(user: &User) -> Person {
    match user {
        Either::A(user) => Person {
            id: user.id.clone(),
            login: user.name.as_ref().unwrap_or(&user.id).clone(),
            name: user.name.clone(),
            bot: user.kind.as_deref() == Some("app"),
        },
        Either::B(user) => Person {
            id: user.key.as_ref().unwrap_or(&user.login).clone(),
            login: user.login.clone(),
            name: user.name.clone(),
            bot: false,
        },
    }
}

/// Who the credential signs in as: on Cloud by account id, and by email where Jira says it; on Data Center by user name.
pub(super) fn account_of(user: &User) -> Account {
    let person = person_of(user);
    let email = match user {
        Either::A(user) => user.email.clone(),
        Either::B(_) => None,
    };
    Account {
        id: person.id,
        login: email.unwrap_or(person.login),
        name: person.name,
        workspace: None,
    }
}

/// Someone an issue can be assigned to.
pub(super) fn assignee_of(user: &User) -> Choice {
    let person = person_of(user);
    let email = match user {
        Either::A(user) => user.email.clone(),
        Either::B(_) => None,
    };
    let name = person.name.as_ref().unwrap_or(&person.login);
    Choice {
        also: Some(std::iter::once(person.login.clone()).chain(email).collect()),
        ..Choice::new(taken_as(user), name)
    }
}

/// Text as Markdown, from either edition's.
pub(super) fn markdown_of(text: Option<&Text>) -> String {
    match text {
        None => markdown_of_wiki(""),
        Some(Either::A(wiki)) => markdown_of_wiki(wiki),
        Some(Either::B(doc)) => markdown_of_adf(doc),
    }
}

/// The project an issue is in, by its key: PROJ-123 is in PROJ. Jira's project keys have no hyphen.
pub(super) fn project_of(issue: &Issue) -> &str {
    let project = issue.reference.rsplit_once('-').map(|(project, _)| project);
    project.unwrap_or_default()
}

impl Jira {
    /// Markdown as the edition writes text.
    pub(super) fn text_of(&self, markdown: &str) -> Value {
        if self.cloud {
            adf_of(markdown)
        } else {
            Value::String(wiki_of(markdown))
        }
    }

    /// An issue's page on the site.
    pub(super) fn page_of(&self, key: &str) -> String {
        format!("{}/browse/{key}", self.site)
    }

    pub(super) fn issue_of(&self, answer: IssueAnswer) -> Issue {
        let IssueAnswer { id, key, fields } = answer;
        let category = fields.status.category.as_ref().map(|one| one.key.as_str());
        let resolution = fields.resolution.flatten().map(|one| one.name);
        // Its first fix version is its milestone: Jira lets an issue have several.
        let version = fields
            .versions
            .flatten()
            .unwrap_or_default()
            .into_iter()
            .next();
        let parent = fields.parent.flatten().map(|parent| ParentSaid {
            title: (parent.fields.and_then(|fields| fields.summary))
                .unwrap_or_else(|| parent.key.clone()),
            key: parent.key,
        });
        let components = fields.components.flatten().unwrap_or_default().into_iter();
        Issue {
            id,
            url: self.page_of(&key),
            reference: key.clone(),
            key,
            title: fields.summary,
            body: markdown_of(fields.description.iter().flatten().next()),
            status: Status {
                category: category_of(category, &fields.status.name, resolution.as_deref()),
                name: fields.status.name,
            },
            priority: fields.priority.flatten().map(|priority| PrioritySaid {
                level: level_of(&priority.name),
                name: priority.name,
            }),
            assignees: fields.assignee.iter().flatten().map(person_of).collect(),
            labels: fields.labels.unwrap_or_default(),
            container: fields.project.map(|project| project.name),
            updated_at: iso_of(&fields.updated),
            created_at: fields.created.as_deref().map(iso_of),
            project: None,
            milestone: Some(version.map(|Named { id, name }| model::Named { id, name })),
            cycle: None,
            parent: Some(parent),
            kind: Some(fields.kind.flatten().map(|kind| kind.name)),
            due: Some(fields.due.flatten()),
            estimate: None,
            components: Some(components.map(|component| component.name).collect()),
        }
    }
}

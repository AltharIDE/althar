//! Jira's issues as they are changed, commented on, linked to, and moved on as their task starts.

use althar_kit::js::trim;
use serde_json::{Value, json};

use super::answers::Transition;
use super::priorities::priority_for;
use super::{JIRA_TRACKING, Jira, issue_path};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::fields;
use crate::model::{
    AddRemove, Choice, Issue, IssueChange, IssueState, NewLink, Priority, Started, Status,
    StatusCategory, alike, in_issue_state, one_assignee, unstarted,
};

/// Who an issue of one assignee has after a change: the one added, in place of whoever had it; no one where it takes everyone
/// off, or takes off the one who has it; none where it leaves it as it is, taking off someone who hasn't it. A Data Center
/// choice is by user name, which a person is by login.
fn assigned_after<'a>(
    issue: &Issue,
    change: Option<&'a Option<AddRemove>>,
) -> Option<Option<&'a Choice>> {
    let Some(change) = change? else {
        return Some(None);
    };
    if let Some(one) = one_assignee(Some(change)) {
        return Some(Some(one));
    }
    let now = issue.assignees.first()?;
    let taken = |who: &Choice| who.id == now.id || who.id == now.login;
    change.remove.iter().any(taken).then_some(None)
}

/// An object with something in it.
fn something(value: Value) -> Option<Value> {
    let empty = value.as_object().is_none_or(serde_json::Map::is_empty);
    (!empty).then_some(value)
}

fn is_done(transition: &Transition) -> bool {
    let category = transition.to.category.as_ref();
    category.is_some_and(|category| category.key == "done")
}

/// The fields a change sets, and its labels and fix version added and taken off: null clears a field, none of its versions its
/// milestone.
struct Edit {
    fields: Option<Value>,
    update: Option<Value>,
}

impl Jira {
    /// Someone, by Cloud's account id or Data Center's user name.
    pub(super) fn user_of(&self, id: Option<&str>) -> Value {
        if self.cloud {
            json!({ "accountId": id })
        } else {
            json!({ "name": id })
        }
    }

    /// The id of the site's priority for a level.
    async fn priority_of(&self, level: Priority) -> Result<String, ConnectorFailed> {
        if level == Priority::None {
            let message = "A Jira issue always has a priority: name one";
            return Err(self.failed(Reason::Rejected, message));
        }
        let priorities = self.priorities().await?;
        let priority = priority_for(&priorities, level);
        let missing = || {
            let message = format!("This site has no {level} priority");
            self.failed(Reason::Rejected, message)
        };
        Ok(priority.ok_or_else(missing)?.id.clone())
    }

    fn edit_of(&self, issue: &Issue, wanted: &IssueChange, priority: Option<String>) -> Edit {
        // Jira's edit fails taking the parent off one that has none, so one read as having none is left as it is.
        let parent = wanted.parent.as_ref();
        let parent = parent.filter(|parent| parent.is_some() || issue.parent != Some(None));
        let description = wanted.description.as_ref().map(|text| {
            if trim(text).is_empty() {
                Value::Null
            } else {
                self.text_of(text)
            }
        });
        let by_id = |choice: &Choice| json!({ "id": choice.id });
        let components = wanted.components.as_ref();
        let components = components.map(|all| all.iter().map(by_id).collect());
        let set = fields([
            ("summary", wanted.title.as_ref().map(|title| json!(title))),
            ("priority", priority.map(|id| json!({ "id": id }))),
            ("description", description),
            ("duedate", wanted.due.as_ref().map(|due| json!(due))),
            (
                "fixVersions",
                matches!(wanted.milestone, Some(None)).then(|| json!([])),
            ),
            ("components", components),
            (
                "parent",
                parent.map(|parent| match parent {
                    None => Value::Null,
                    Some(parent) => json!({ "key": parent.key }),
                }),
            ),
            ("issuetype", wanted.kind.as_ref().map(by_id)),
        ]);
        let labels = wanted.labels.iter().flat_map(|labels| {
            let add = labels.add.iter().map(|label| json!({ "add": label.id }));
            let gone = labels
                .remove
                .iter()
                .map(|label| json!({ "remove": label.id }));
            add.chain(gone)
        });
        let labels: Vec<Value> = labels.collect();
        // A fix version is added beside those the issue has: an issue may be in several releases.
        let version = wanted.milestone.iter().flatten().next();
        let update = fields([
            ("labels", (!labels.is_empty()).then(|| json!(labels))),
            (
                "fixVersions",
                version.map(|version| json!([{ "add": by_id(version) }])),
            ),
        ]);
        Edit {
            fields: something(set),
            update: something(update),
        }
    }

    /// Moves an issue along its workflow, by a transition it was offered.
    async fn go(&self, issue: &Issue, into: &Transition) -> Result<(), ConnectorFailed> {
        let path = format!("{}/transitions", issue_path(&issue.reference));
        let by = json!({ "transition": { "id": into.id } });
        self.call::<Value>("POST", &path, Some(&by)).await?;
        Ok(())
    }

    /// A status, by the transition its workflow offers into it now; closed, by one into Done's category, Done itself first.
    async fn move_to(&self, issue: &Issue, target: Option<&str>) -> Result<(), ConnectorFailed> {
        let now = &issue.status;
        let there = match target {
            None => in_issue_state(IssueState::Closed, now.category),
            Some(target) => alike(&now.name, target),
        };
        if there {
            return Ok(());
        }
        let transitions = self.transitions_of(issue).await?;
        let mut each = transitions.iter();
        let into = match target {
            Some(target) => each.find(|each| alike(&each.to.name, target)),
            None => {
                let mut done = each.filter(|each| is_done(each));
                let itself = |each: &&Transition| each.to.name.to_lowercase() == "done";
                done.clone().find(itself).or_else(|| done.next())
            }
        };
        let into = into.ok_or_else(|| {
            let (from, to) = (&now.name, target.unwrap_or("Done"));
            let message = format!("Its workflow has no way from {from} into {to}");
            self.failed(Reason::Rejected, message)
        })?;
        self.go(issue, into).await
    }

    pub(super) async fn update(
        &self,
        issue: &Issue,
        wanted: &IssueChange,
    ) -> Result<Issue, ConnectorFailed> {
        if let Some(refused) = JIRA_TRACKING.unchangeable(wanted) {
            return Err(self.refusal_for(refused));
        }
        let path = issue_path(&issue.reference);
        let priority = match wanted.priority {
            None => None,
            Some(level) => Some(self.priority_of(level).await?),
        };
        let Edit {
            fields: set,
            update,
        } = self.edit_of(issue, wanted, priority);
        if let Some(edit) = something(fields([("fields", set), ("update", update)])) {
            self.call::<Value>("PUT", &path, Some(&edit)).await?;
        }
        // Its one assignee, in place of whoever had it; none takes them off.
        if let Some(assignee) = assigned_after(issue, wanted.assignee.as_ref()) {
            let user = self.user_of(assignee.map(|one| one.id.as_str()));
            let at = format!("{path}/assignee");
            self.call::<Value>("PUT", &at, Some(&user)).await?;
        }
        if wanted.status.is_some() || wanted.close {
            let target = wanted.status.as_ref().map(|status| status.name.as_str());
            self.move_to(issue, target).await?;
        }
        self.issue(&issue.reference).await
    }

    pub(super) async fn comment(&self, issue: &Issue, body: &str) -> Result<(), ConnectorFailed> {
        let path = format!("{}/comment", issue_path(&issue.reference));
        let said = json!({ "body": self.text_of(body) });
        self.call::<Value>("POST", &path, Some(&said)).await?;
        Ok(())
    }

    /// A remote link, by the link as its global id: linking the same pull request again changes the one link.
    pub(super) async fn link(&self, issue: &Issue, link: &NewLink) -> Result<(), ConnectorFailed> {
        let path = format!("{}/remotelink", issue_path(&issue.reference));
        let NewLink { url, title } = link;
        let link = json!({ "globalId": url, "object": { "url": url, "title": title } });
        self.call::<Value>("POST", &path, Some(&link)).await?;
        Ok(())
    }

    /// By the first transition the workflow offers it into a status of In Progress's category, as Jira lists them.
    pub(super) async fn start(&self, issue: &Issue) -> Result<Started, ConnectorFailed> {
        if !unstarted(issue.status.category) {
            return Ok(Started::left_as_it_is(issue));
        }
        let under_way = |each: &Transition| {
            let category = each.to.category.as_ref();
            category.is_some_and(|category| category.key == "indeterminate")
        };
        let into = self
            .transitions_of(issue)
            .await?
            .into_iter()
            .find(under_way);
        let into = into.ok_or_else(|| {
            let message = "Its workflow has no way into In Progress from here";
            self.failed(Reason::Rejected, message)
        })?;
        self.go(issue, &into).await?;
        Ok(Started {
            moved: true,
            status: Status {
                name: into.to.name,
                category: StatusCategory::Started,
            },
        })
    }
}

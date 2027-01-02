//! Whether a task does all of an issue it came from or a part of it (`setPart`, packages/runtime/src/connections/issues/
//! issues.ts), and its open pull requests, brought in line with that (`issuesChanged`, packages/runtime/src/workflow/changes/
//! changePublishing.ts): each says it in the words trackers read, where Althar wrote its description.

use althar_connectors::model::{ChangeEdit, ChangeState, NewLink};
use althar_domain::AggregateType;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::code_hosts::descriptions::{same_description, with_issues};
use althar_rt_place::code_hosts::pull_request_words::Issue;
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;

use super::Changes;
use super::opening::{IssueLink, is_there, issues_of};
use super::records::{Snapshot, links_of};
use super::redescribing::last_set;
use super::turns::Listening;
use crate::failed::Failed;

/// Which of the issues a task came from its switch is of.
#[derive(Clone, Debug)]
pub enum Whose {
    /// The first it was tied to.
    First,
    Each,
    /// The one this names: its key, its link, or its tie's id.
    Named(String),
}

/// Says whether a task does all of its issues, those `whose` says, or a part of each.
fn set_parts(
    writing: &Writing<'_>,
    actor_id: &str,
    (task_id, part_of, whose): (&str, bool, &Whose),
) -> Result<(), ActError> {
    let mut issues =
        writing.read(|connection| issues_of(connection, task_id).map_err(ActError::from))?;
    match whose {
        Whose::First => issues.truncate(1),
        Whose::Each => {}
        Whose::Named(named) => issues.retain(|issue| issue.is_named(named)),
    }
    let named = match whose {
        Whose::First => "",
        Whose::Each => task_id,
        Whose::Named(named) => named,
    };
    if issues.is_empty() {
        return Err(ActError::not_found("task issue", named));
    }
    // A key two trackers share names neither: switching both could close the wrong one as it merges.
    if matches!(whose, Whose::Named(_)) && issues.len() > 1 {
        return Err(ActError::not_found("one task issue", named));
    }
    issues.retain(|issue| issue.part_of != part_of);
    if issues.is_empty() {
        return Ok(());
    }
    let at = writing.timestamp()?;
    for issue in &issues {
        let set = set!("external_links"; "part_of" => part_of, "updated_at" => at.clone());
        let revision = writing.change(&issue.id, &set)?;
        writing.record(&Fact {
            project_id: Some(&issue.project_id),
            aggregate_type: AggregateType::ExternalLink,
            aggregate_id: &issue.id,
            revision,
            kind: "external_link.issue_part",
            payload: fields! { "key" => issue.key.as_str(), "partOf" => part_of },
            actor_id,
            command_id: None,
        })?;
    }
    touch_card(writing, task_id)
}

impl Changes {
    /// Says whether a task does all of an issue it came from or a part of it, as the person set it. Its open pull request says
    /// it after, in the words trackers read: the switch shows it at once.
    pub async fn set_issue_part(
        &self,
        task_id: &str,
        part_of: bool,
        named: Option<String>,
    ) -> Result<(), ActError> {
        let whose = named.map_or(Whose::First, Whose::Named);
        self.set_issue_parts(task_id, part_of, whose).await?;
        self.issues_changed(task_id);
        Ok(())
    }

    /// The same of those `whose` says, whose pull requests say nothing of it until told.
    pub async fn set_issue_parts(
        &self,
        task_id: &str,
        part_of: bool,
        whose: Whose,
    ) -> Result<(), ActError> {
        let listening = &self.0.listening;
        let (actor, task) = (listening.instance.person_id.clone(), task_id.to_owned());
        let setting =
            move |writing: &Writing<'_>| set_parts(writing, &actor, (&task, part_of, &whose));
        listening.ledger.write(None, setting).await
    }

    /// Brings a task's open pull requests in line with the issues it comes from, apart: each names them.
    pub fn issues_changed(&self, task_id: &str) {
        let (inner, task_id) = (self.0.clone(), task_id.to_owned());
        let following = async move {
            let listening = &inner.listening;
            let follows = listening.issues_changed(&task_id);
            if let Err(error) = listening.locks.with_lock(&task_id, follows).await {
                tracing::warn!(%error, "Could not bring a task’s pull requests in line with its issues");
            }
        };
        let listening = &self.0.listening;
        (listening.background).fork("Changes.issuesChanged", &listening.scope, following);
    }
}

impl Listening {
    /// Brings a task's open pull requests in line with its issues; one that can't be leaves the others so.
    async fn issues_changed(&self, task_id: &str) -> Result<(), Failed> {
        let task = task_id.to_owned();
        let read = self.read(move |connection| {
            Ok((issues_of(connection, &task)?, links_of(connection, &task)?))
        });
        let (issues, links) = read.await?;
        for link in links {
            let Some(seen) = link.seen().ok().filter(Snapshot::is_open) else {
                continue;
            };
            if link.connection_id.is_none() {
                continue;
            }
            let brought = Box::pin(self.bring_in_line(task_id, seen.url(), &issues));
            if let Err(error) = brought.await {
                tracing::warn!(%error, "Could not bring a pull request in line with its issues");
            }
        }
        Ok(())
    }

    async fn bring_in_line(
        &self,
        task_id: &str,
        url: &str,
        issues: &[IssueLink],
    ) -> Result<(), Failed> {
        let on = self.current(task_id, Some(url)).await?;
        let now = (on.host).change(&on.repository, on.seen.number(), false);
        let now = now.await?;
        if now.state != ChangeState::Open {
            return Ok(());
        }
        let (product, path) = (on.host.product(), on.seen.repository());
        let (link, page) = (on.link.clone(), url.to_owned());
        let last = self.read(move |connection| last_set(connection, &link, &page));
        // Only a description Althar wrote: someone's own, on one the task was attached to, stays theirs.
        if last.await?.is_some() {
            let named = issues.iter().map(|issue| Issue {
                key: issue.key.clone(),
                url: issue.url.clone(),
                same_host: is_there(issue, product, &path),
                part_of: issue.part_of,
            });
            let body = with_issues(&now.body, &named.collect::<Vec<_>>());
            if !same_description(&body, &now.body) {
                let edit = ChangeEdit {
                    body: Some(body),
                    ..ChangeEdit::default()
                };
                self.edit_on_host(&on, &now, &edit).await?;
            }
        }
        let link = NewLink {
            url: url.to_owned(),
            title: format!("{}: {}", on.seen.name(), now.title),
        };
        let elsewhere = issues
            .iter()
            .filter(|issue| !is_there(issue, product, &path));
        self.link_issues(&on.link.project_id, elsewhere, &link)
            .await
    }
}

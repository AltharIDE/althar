//! A card of changes to issues as an agent makes one (`make`, `entryOf`, `link`, `linkTool`, packages/runtime/src/workflow/tasks/
//! issueChanges.ts). So far the card that links a task's pull requests to the issues it came from, applied at once; what
//! changes an issue comes with its own tools.

use std::sync::Arc;

use althar_connectors::model::{Issue, Product, Tracker};
use althar_connectors::products::info_of;
use althar_domain::{AggregateType, kinds};
use althar_record::json::Json;
use althar_record::{Writing, fields, set};
use althar_rt_store::items::change_words::change_words;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_tools::access::Access;

use super::changes::{Entry, Row, written};
use super::{Drafts, Inner, record};
use crate::failed::Failed;

/// An issue as its tracker has it now.
struct Found {
    connection_id: String,
    product: Product,
    tracker: Arc<dyn Tracker>,
    issue: Issue,
}

impl Found {
    fn name(&self) -> &'static str {
        info_of(self.product).name
    }

    /// Its entry on a card, with nothing of it changed yet.
    fn entry(&self) -> Json {
        let issue = &self.issue;
        fields! {
            "connectionId" => self.connection_id.as_str(),
            "product" => self.product.as_str(),
            "tracker" => self.name(),
            "ref" => issue.reference.as_str(),
            "key" => issue.key.as_str(),
            "url" => issue.url.as_str(),
            "title" => issue.title.as_str(),
            "from" => issue.status.name.as_str(),
            "assignees" => self.tracker.capabilities().assignees.as_str(),
            "change" => fields! {},
            "applied" => Json::Null,
            "error" => Json::Null,
        }
    }
}

/// An issue a task came from, as its link names it.
struct Own {
    link_id: String,
    connection_id: Option<String>,
    reference: String,
    key: String,
}

/// A pull request of the task's.
struct Pull {
    url: String,
    key: String,
    title: Option<String>,
}

/// Whose word a card is made on, and in which thread it is shown.
struct By<'a> {
    project_id: &'a str,
    thread_id: &'a str,
    actor_id: &'a str,
    /// Who proposed it: `lead`, `coordinator`.
    word: &'static str,
    /// Applied at once, rather than from its card.
    direct: bool,
}

fn refused(words: impl Into<String>) -> Failed {
    Failed::Refused(words.into().into())
}

/// Keeps a card of these entries, and shows it in its thread: its id.
fn make(writing: &Writing<'_>, by: &By<'_>, entries: Vec<Entry>) -> Result<String, ActError> {
    let (id, at) = (writing.id::<kinds::IssueChange>()?, writing.timestamp()?);
    let words = {
        let said: Vec<_> = entries.iter().map(Entry::said).collect();
        change_words(&said)
    };
    writing.insert(&set!("issue_changes";
        "id" => id.clone(),
        "project_id" => by.project_id.to_owned(),
        "thread_id" => by.thread_id.to_owned(),
        "changes" => written(entries),
        "note" => None::<String>,
        "state" => "pending".to_owned(),
        "direct" => i64::from(by.direct),
        "proposed_by" => by.word.to_owned(),
        "proposed_by_actor_id" => by.actor_id.to_owned(),
        "created_at" => at.clone(),
        "updated_at" => at,
    ))?;
    let payload = fields! { "by" => by.word, "changes" => words };
    let of = (AggregateType::IssueChange, id.as_str(), 1);
    let who = (by.project_id, by.actor_id);
    record(writing, who, of, "issue_change.proposed", payload)?;
    let at = At::of(by.project_id, by.thread_id);
    add_item(writing, &at, &Row::load(writing, &id)?.card())?;
    Ok(id)
}

impl Drafts {
    /// `link_pull_request`: links the task's pull requests to each issue it came from, each at once, with the receipt Althar's
    /// own link of it as it opened has, so none is linked twice.
    pub(crate) async fn link_pull_requests(&self, access: &Access) -> Result<String, Failed> {
        let task = access.task_id.clone().unwrap_or_default();
        let read = self.0.reads.run(Lane::Background, move |connection| {
            let own = rows(
                connection,
                "SELECT id, connection_id, ref, key FROM external_links WHERE task_id = ?1 AND kind = 'issue'
            ORDER BY created_at, rowid",
                [&task],
                |row| {
                    Ok(Own {
                        link_id: row.get(0)?,
                        connection_id: row.get(1)?,
                        reference: row.get(2)?,
                        key: row.get(3)?,
                    })
                },
            )?;
            let pulls = rows(
                connection,
                "SELECT url, key, snapshot FROM external_links WHERE task_id = ?1 AND kind = 'change' ORDER BY created_at",
                [&task],
                |row| {
                    let kept: String = row.get(2)?;
                    let title = Json::parse(&kept).ok();
                    let title = title.as_ref().and_then(|kept| kept.text_of("title"));
                    Ok(Pull {
                        url: row.get(0)?,
                        key: row.get(1)?,
                        title: title.map(str::to_owned),
                    })
                },
            )?;
            Ok::<_, ReadError>((own, pulls))
        });
        let (own, pulls) = read.await?;
        if own.is_empty() {
            return Err(refused(
                "This task didn’t come from an issue, so it has none of its own to change. Name the one you mean, by its key or link, as issue.",
            ));
        }
        if let Some(gone) = own.iter().find(|one| one.connection_id.is_none()) {
            let key = &gone.key;
            return Err(refused(format!(
                "The tracker {key} is on isn’t connected to Althar any more."
            )));
        }
        if pulls.is_empty() {
            let keys: Vec<_> = own.iter().map(|one| one.key.as_str()).collect();
            let keys = keys.join(", ");
            return Err(refused(format!(
                "This task has no pull request yet. Althar links it to {keys} itself as it opens it."
            )));
        }
        let mut said = Vec::new();
        for issue in &own {
            for pull in &pulls {
                let (pulled, key) = (&pull.key, &issue.key);
                said.push(match self.link(access, issue, pull).await? {
                    None => format!("Linked {pulled} to {key}."),
                    Some(why) => format!("Couldn't link {pulled} to {key}: {why}"),
                });
            }
        }
        Ok(said.join(" "))
    }

    /// Links one to an issue, on a card of its own; why it couldn't, where its tracker or its connection said no.
    async fn link(
        &self,
        access: &Access,
        issue: &Own,
        pull: &Pull,
    ) -> Result<Option<String>, Failed> {
        let connection_id = issue.connection_id.as_deref().unwrap_or_default();
        let at = self.0.found(connection_id, &issue.reference).await?;
        if !at.tracker.capabilities().links {
            return Err(refused(format!(
                "{}'s issues take no links: a pull request that names {} in its title, branch or description is linked to it already.",
                at.name(),
                at.issue.key
            )));
        }
        let mut entry = at.entry();
        let title = pull.title.as_ref().unwrap_or(&pull.key);
        let title = format!("{}: {title}", pull.key);
        let link = fields! { "url" => pull.url.as_str(), "title" => title };
        entry.set_before("link", link, &[]);
        let receipt = format!("link_issue:{}:{}", issue.link_id, pull.url);
        entry.set_before("receipt", receipt, &[]);
        let system_id = self.0.instance.system_id.clone();
        let (project_id, thread_id) = (access.project_id.clone(), access.thread_id.clone());
        let actor_id = system_id.clone();
        let making = move |writing: &Writing<'_>| {
            let by = By {
                project_id: &project_id,
                thread_id: &thread_id,
                actor_id: &actor_id,
                word: "lead",
                direct: true,
            };
            make(writing, &by, vec![Entry::read(entry)])
        };
        let id = self.0.ledger.write(None, making).await?;
        self.applying(&system_id, &id, false).await?;
        let read = self.0.reads.run(Lane::Background, move |connection| {
            let sql = "SELECT state = 'applied', json_extract(changes, '$[0].error'), error FROM issue_changes WHERE id = ?1";
            first(connection, sql, [&id], |row| {
                let why: (Option<String>, Option<String>) = (row.get(1)?, row.get(2)?);
                Ok((row.get::<_, bool>(0)?, why.0.or(why.1)))
            })
        });
        let (applied, why) = read.await?.unwrap_or_default();
        Ok((!applied).then(|| why.unwrap_or_default()))
    }
}

impl Inner {
    /// An issue a link of a task's names, read from its tracker; refused in words where it can't be.
    async fn found(&self, connection_id: &str, reference: &str) -> Result<Found, Failed> {
        let adapters = self.connections.adapters(connection_id).await;
        let Ok((info, adapters)) = adapters else {
            return Err(refused(
                "The tracker that issue is on isn’t connected to Althar any more.",
            ));
        };
        let tracker = adapters.tracker;
        let tracker =
            tracker.ok_or_else(|| refused("That connection has no issues Althar can change."))?;
        let product = tracker.product();
        let issue = tracker.issue(reference).await.map_err(|failed| {
            let (name, said) = (info_of(product).name, failed.message);
            refused(format!("Althar couldn’t read it on {name}: {said}"))
        })?;
        Ok(Found {
            connection_id: info.id,
            product,
            tracker,
            issue,
        })
    }
}

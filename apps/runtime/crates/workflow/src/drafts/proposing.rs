//! A card of changes to issues as an agent makes one (`propose`, `comment`, `commentOnEach`, `link`, packages/runtime/src/
//! workflow/tasks/issueChanges.ts): each name read against its tracker as the change is proposed, so a card never asks the
//! person to apply what the tracker can't take. What can't be read is left off and said, and so is what is so already; the
//! rest goes ahead, so a batch is never all or nothing. A change waits on the person's card, or is applied at once, where its
//! agent says to; a comment and a link to a pull request apply at once.

use std::sync::Arc;

use althar_connectors::model::{Issue, Product, Tracker};
use althar_connectors::products::info_of;
use althar_domain::{AggregateType, kinds};
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, set};
use althar_rt_place::connections::IssueRead;
use althar_rt_place::issues::fields::{At as FieldsAt, Choices, Wanted};
use althar_rt_read::project;
use althar_rt_store::items::change_words::change_words;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_tools::access::Access;

use super::changes::{Entry, Row, written};
use super::{Drafts, Inner, record};
use crate::changes::records::json_of;
use crate::failed::Failed;

/// An issue as its tracker has it now.
pub(super) struct Found {
    pub connection_id: String,
    pub product: Product,
    pub tracker: Arc<dyn Tracker>,
    pub issue: Issue,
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

/// An issue to change: by its key or link, as an agent names it; as it was read just now; or by where it is, as a task's own
/// is kept.
#[derive(Clone, Debug)]
pub(super) enum Target {
    Named(String),
    Read(Box<IssueRead>),
    At {
        connection_id: String,
        reference: String,
    },
}

impl Target {
    /// What it is called where it can't be read.
    fn named(&self) -> &str {
        match self {
            Self::Named(named) => named,
            Self::Read(read) => &read.issue.reference,
            Self::At { reference, .. } => reference,
        }
    }
}

/// An issue a task came from, as its link names it.
pub(super) struct Own {
    pub link_id: String,
    pub connection_id: Option<String>,
    pub reference: String,
    pub key: String,
}

impl Own {
    pub fn target(&self) -> Target {
        Target::At {
            connection_id: self.connection_id.clone().unwrap_or_default(),
            reference: self.reference.clone(),
        }
    }
}

/// The issues a task came from, in the order they were tied to it.
fn own_of(connection: &Connection, task_id: &str) -> Result<Vec<Own>, ReadError> {
    rows(
        connection,
        "SELECT id, connection_id, ref, key FROM external_links WHERE task_id = ?1 AND kind = 'issue'
            ORDER BY created_at, rowid",
        [task_id],
        |row| {
            Ok(Own {
                link_id: row.get(0)?,
                connection_id: row.get(1)?,
                reference: row.get(2)?,
                key: row.get(3)?,
            })
        },
    )
}

/// A pull request of the task's.
struct Pull {
    url: String,
    key: String,
    title: Option<String>,
}

/// Whose word a card is made on, and in which thread it is shown.
#[derive(Clone, Debug)]
pub(super) struct By {
    pub project_id: String,
    pub thread_id: String,
    pub actor_id: String,
    /// Who proposed it: `lead`, `coordinator`, `althar`.
    pub word: &'static str,
    /// Applied at once, rather than from its card.
    pub direct: bool,
}

/// What a proposal made: its card, where anything was left to change, and what was left off or so already, a line each.
pub(super) struct Proposed {
    pub card: Option<Row>,
    pub left: Vec<String>,
    pub already: Vec<String>,
}

/// What a card's note says of a pull request that moved its issue: where it is, and its task's title.
pub(super) struct Why {
    pub url: String,
    pub task: String,
}

pub(super) fn refused(words: impl Into<String>) -> Failed {
    Failed::Refused(words.into().into())
}

/// Why an issue is left off a card: in the words that refused it, or that it couldn't be read.
fn left_off(target: &Target, error: Failed) -> String {
    match error {
        Failed::Refused(words) => words.into_owned(),
        _ => format!("{}: Althar couldn’t read it.", target.named()),
    }
}

/// Whether two of these entries are of one issue.
fn is_twice(entries: &[Json]) -> bool {
    let place = |entry: &Json| {
        let of = |name| entry.text_of(name).unwrap_or_default().to_owned();
        (of("connectionId"), of("ref"))
    };
    let mut places: Vec<_> = entries.iter().map(place).collect();
    places.sort_unstable();
    places.dedup();
    places.len() != entries.len()
}

/// Keeps a card of these entries, and shows it in its thread: its id.
fn make(
    writing: &Writing<'_>,
    by: &By,
    (entries, note): (Vec<Entry>, Option<&str>),
) -> Result<String, ActError> {
    let (id, at) = (writing.id::<kinds::IssueChange>()?, writing.timestamp()?);
    let words = {
        let said: Vec<_> = entries.iter().map(Entry::said).collect();
        change_words(&said)
    };
    let note = note.map(trim).filter(|note| !note.is_empty());
    writing.insert(&set!("issue_changes";
        "id" => id.clone(),
        "project_id" => by.project_id.clone(),
        "thread_id" => by.thread_id.clone(),
        "changes" => written(entries),
        "note" => note.map(str::to_owned),
        "state" => "pending".to_owned(),
        "direct" => i64::from(by.direct),
        "proposed_by" => by.word.to_owned(),
        "proposed_by_actor_id" => by.actor_id.clone(),
        "created_at" => at.clone(),
        "updated_at" => at,
    ))?;
    let payload = fields! { "by" => by.word, "changes" => words };
    let of = (AggregateType::IssueChange, id.as_str(), 1);
    let who = (by.project_id.as_str(), by.actor_id.as_str());
    record(writing, who, of, "issue_change.proposed", payload)?;
    let at = At::of(&by.project_id, &by.thread_id);
    add_item(writing, &at, &Row::load(writing, &id)?.card())?;
    Ok(id)
}

impl Drafts {
    /// `link_pull_request`: links the task's pull requests to each issue it came from, each at once, with the receipt Althar's
    /// own link of it as it opened has, so none is linked twice.
    pub(crate) async fn link_pull_requests(&self, access: &Access) -> Result<String, Failed> {
        let own = self.own_issues(access).await?;
        let task = access.task_id.clone().unwrap_or_default();
        let pulls = self.0.reads.run(Lane::Background, move |connection| {
            rows(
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
            )
        });
        let pulls = pulls.await?;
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

    /// The issues a lead's task came from, in the order they were tied to it, or why it has none.
    pub(super) async fn own_issues(&self, access: &Access) -> Result<Vec<Own>, Failed> {
        let task = access.task_id.clone().unwrap_or_default();
        let own = (self.0.reads).run(Lane::Background, move |connection| {
            own_of(connection, &task)
        });
        let own = own.await?;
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
        Ok(own)
    }

    /// Links one to an issue, on a card of its own; why it couldn't, where its tracker or its connection said no.
    async fn link(
        &self,
        access: &Access,
        issue: &Own,
        pull: &Pull,
    ) -> Result<Option<String>, Failed> {
        let at = self.0.found(&access.project_id, &issue.target()).await?;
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
        let by = By {
            project_id: access.project_id.clone(),
            thread_id: access.thread_id.clone(),
            actor_id: self.0.instance.system_id.clone(),
            word: "lead",
            direct: true,
        };
        let card = self.carded(by, vec![entry], None).await?;
        Ok(why_not(&card))
    }

    /// Makes a card, and applies it at once where it doesn't wait on the person: it as it then stands.
    async fn carded(
        &self,
        by: By,
        entries: Vec<Json>,
        note: Option<String>,
    ) -> Result<Row, Failed> {
        let (direct, actor) = (by.direct, by.actor_id.clone());
        let making = move |writing: &Writing<'_>| {
            let entries = entries.into_iter().map(Entry::read).collect();
            make(writing, &by, (entries, note.as_deref()))
        };
        let id = self.0.ledger.write(None, making).await?;
        if direct {
            self.applying(&actor, &id, false).await?;
        }
        let read = (self.0.reads).run(Lane::Background, move |connection| {
            Ok(Row::read(connection, &id))
        });
        Ok(read.await??)
    }

    /// Proposes changes to issues, as one card in the thread they are proposed in, or applies them at once. Each on its own:
    /// one that can't be read, or has nothing left to change, leaves the others to go ahead. No card where nothing is left.
    pub(super) async fn propose(
        &self,
        by: By,
        issues: Vec<(Target, Wanted)>,
        (note, why): (Option<String>, Option<Why>),
    ) -> Result<Proposed, Failed> {
        if issues.is_empty() {
            return Err(refused("Name at least one issue to change."));
        }
        let read = Choices::default();
        let (mut entries, mut left, mut already) = (Vec::new(), Vec::new(), Vec::new());
        for (target, wanted) in &issues {
            let at = match self.0.found(&by.project_id, target).await {
                Ok(at) => at,
                Err(error) => {
                    left.push(left_off(target, error));
                    continue;
                }
            };
            let issue = &at.issue;
            let fields = FieldsAt {
                tracker: &*at.tracker,
                issue: Some(issue),
                container: "",
                // A code host's issue is `owner/repo#12`: a parent's `#7` is in its repository.
                repository: (issue.reference.rsplit_once('#')).map(|(path, _)| path.to_owned()),
                read: &read,
                connection_id: &at.connection_id,
            };
            let fields = fields.read(wanted).await;
            let key = &issue.key;
            left.extend(fields.left.iter().map(|why| format!("{key}: {why}.")));
            already.extend(fields.already.iter().map(|what| format!("{key}: {what}")));
            if fields.change.fields().is_empty() {
                continue;
            }
            let mut entry = at.entry();
            entry.set_before("change", json_of(&fields.change), &[]);
            if let Some(Why { url, task }) = &why {
                let why = fields! { "url" => url.as_str(), "task" => task.as_str() };
                entry.set_before("why", why, &[]);
            }
            entries.push(entry);
        }
        if is_twice(&entries) {
            return Err(refused(
                "Name each issue once, with everything that changes on it.",
            ));
        }
        let card = match entries.is_empty() {
            true => None,
            false => Some(self.carded(by, entries, note).await?),
        };
        Ok(Proposed {
            card,
            left,
            already,
        })
    }

    /// Comments on an issue at once, and says so in the thread, as a line.
    pub(super) async fn comment(&self, by: By, target: &Target, body: &str) -> Result<Row, Failed> {
        let body = said_in(body)?;
        let at = self.0.found(&by.project_id, target).await?;
        let mut entry = at.entry();
        entry.set_before("comment", body, &[]);
        self.carded(by, vec![entry], None).await
    }

    /// Comments the same on several issues, on one card, at once. Each that can't be read is left off and said.
    pub(super) async fn comment_on_each(
        &self,
        by: By,
        targets: &[Target],
        body: &str,
    ) -> Result<(Option<Row>, Vec<String>), Failed> {
        let body = said_in(body)?;
        let (mut entries, mut left) = (Vec::new(), Vec::new());
        for target in targets {
            match self.0.found(&by.project_id, target).await {
                Ok(at) => {
                    let mut entry = at.entry();
                    entry.set_before("comment", body, &[]);
                    entries.push(entry);
                }
                Err(error) => left.push(left_off(target, error)),
            }
        }
        if is_twice(&entries) {
            return Err(refused("Name each issue once."));
        }
        let card = match entries.is_empty() {
            true => None,
            false => Some(self.carded(by, entries, None).await?),
        };
        Ok((card, left))
    }
}

/// A comment's words; refused where there are none.
fn said_in(body: &str) -> Result<&str, Failed> {
    match trim(body) {
        "" => Err(refused("Write the comment: it is empty.")),
        body => Ok(body),
    }
}

/// Why the one issue on a card didn't apply; none where it did.
pub(super) fn why_not(card: &Row) -> Option<String> {
    if card.state == althar_domain::IssueChangeState::Applied {
        return None;
    }
    let its = card.entries.first().and_then(Entry::why_not);
    let why = its.or(card.error.as_deref());
    Some(why.unwrap_or_default().to_owned())
}

impl Inner {
    /// The connection of the tracker a project is bound to, where it is bound to one.
    pub(super) async fn bound(&self, project_id: &str) -> Result<Option<String>, ReadError> {
        let id = project_id.to_owned();
        let bound = (self.reads).run(Lane::Background, move |connection| {
            project::tracker(connection, &id)
        });
        Ok(bound.await?.map(|bound| bound.connection_id))
    }

    /// An issue as its tracker has it now, with where it is; refused in words where it can't be read.
    pub(super) async fn found(&self, project_id: &str, target: &Target) -> Result<Found, Failed> {
        let read = match target {
            Target::Named(named) => {
                let bound = self.bound(project_id).await?;
                let read = (self.connections).read_issue(named, project_id, bound.as_deref());
                let read = read.await.map_err(|_| {
                    refused(format!(
                        "Althar can’t find {named} on a connected tracker, or in the project’s repository."
                    ))
                });
                Some(read?)
            }
            Target::Read(read) => Some((**read).clone()),
            Target::At { .. } => None,
        };
        let (connection_id, reference) = match (target, &read) {
            (_, Some(read)) => (&read.connection_id, &read.issue.reference),
            (
                Target::At {
                    connection_id,
                    reference,
                },
                _,
            ) => (connection_id, reference),
            _ => return Err(refused("Althar can’t find that issue.")),
        };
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
        let issue = match read {
            Some(read) => read.issue,
            None => tracker.issue(reference).await.map_err(|failed| {
                let (name, said) = (info_of(product).name, failed.message);
                refused(format!("Althar couldn’t read it on {name}: {said}"))
            })?,
        };
        Ok(Found {
            connection_id: info.id,
            product,
            tracker,
            issue,
        })
    }
}

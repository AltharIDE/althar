//! A task attached to a pull request, kept: from no run, as the person attached it. The pull request is recorded on the folder
//! whose work goes there, and listened to; what the task followed before in that repository isn't any more.

use althar_connectors::model::{ChangeRequest, Product};
use althar_domain::{AggregateType, kinds};

use althar_record::rusqlite::Connection;
use althar_record::states::links::{Seen, keep_snapshot, seen as with_snapshot};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::cards::{off_scratch, touch_card};
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::search_rows::index_task;
use althar_rt_store::{ActError, Instance, ReadError, content};

use super::super::records::Snapshot;
use super::starting::Started;
use super::{Row, Task};
use crate::course::letting_go::release_holds;

/// Whose write it is.
const BY: &str = "changePublishing.attach";

pub(super) struct Keeping {
    pub task: Task,
    pub row: Row,
    pub instance: Instance,
    /// Who attached it.
    pub actor_id: String,
    /// Found where the task's pull request on its fork closed: the line says where this one is, and why it is this one.
    pub upstream: bool,
    pub connection_id: String,
    pub product: Product,
    pub prefix: String,
    pub now: ChangeRequest,
    pub snapshot: Snapshot,
    /// The head its branch is on.
    pub tip: String,
    pub started: Started,
    /// The repository by its name, where the task writes in several folders.
    pub place: Option<String>,
}

impl Keeping {
    /// Those the folder's work went to before, listened to still, but this one.
    fn followed(&self, connection: &Connection) -> Result<Vec<(String, String)>, ReadError> {
        rows(
            connection,
            "SELECT DISTINCT l.id, l.project_id FROM external_links l JOIN repository_changes c ON c.pull_request_url = l.url
            WHERE l.task_id = ?1 AND l.kind = 'change' AND l.listening = 1 AND l.url <> ?2
              AND c.folder_id = ?3",
            [&self.task.id, &self.now.url, &self.row.folder_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    }

    fn fact<'a>(
        &'a self,
        aggregate_type: AggregateType,
        (id, revision): (&'a str, i64),
        kind: &'static str,
        payload: althar_record::json::Json,
    ) -> Fact<'a> {
        Fact {
            project_id: Some(&self.task.project_id),
            aggregate_type,
            aggregate_id: id,
            revision,
            kind,
            payload,
            actor_id: &self.actor_id,
            command_id: None,
        }
    }

    fn change(&self, writing: &Writing<'_>, at: &str) -> Result<(), ActError> {
        let url = self.now.url.as_str();
        let set_id = writing.id::<kinds::ChangeSet>()?;
        writing.insert(&set!("change_sets";
            "id" => set_id.clone(),
            "project_id" => self.task.project_id.clone(),
            "task_id" => self.task.id.clone(),
            "run_id" => None::<String>,
            "state" => "published".to_owned(),
            "created_at" => at.to_owned(),
        ))?;
        writing.record(&self.fact(
            AggregateType::ChangeSet,
            (&set_id, 1),
            "change_set.attached",
            fields! { "url" => url },
        ))?;
        let state = if self.now.draft { "draft" } else { "ready" };
        writing.insert(&set!("repository_changes";
            "id" => writing.id::<kinds::RepositoryChange>()?,
            "project_id" => self.task.project_id.clone(),
            "change_set_id" => set_id,
            "binding_id" => self.row.binding_id.clone(),
            "folder_id" => self.row.folder_id.clone(),
            "base_commit" => self.started.base.clone(),
            "head_commit" => self.tip.clone(),
            "branch" => self.row.branch.clone(),
            "pull_request_url" => url.to_owned(),
            "pull_request_state" => state.to_owned(),
            "created_at" => at.to_owned(),
            "updated_at" => at.to_owned(),
        ))?;
        Ok(())
    }

    /// Its link, which its host is listened to by, and its revision: the one the task had of it before, where it had one.
    fn link(&self, writing: &Writing<'_>, at: &str) -> Result<(String, i64), ActError> {
        let (now, product) = (&self.now, self.product.as_str());
        let existing: Option<String> = writing.read(|connection| {
            first(
                connection,
                "SELECT id FROM external_links WHERE task_id = ?1 AND kind = 'change' AND product = ?2 AND external_id = ?3",
                (&self.task.id, product, &now.id),
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        if let Some(existing) = existing {
            let seen = Seen {
                snapshot: self.snapshot.json().clone(),
                set: set!("external_links";
                    "connection_id" => self.connection_id.clone(),
                    "listening" => 1,
                    "cursor" => None::<String>,
                    "updated_at" => at.to_owned(),
                ),
                by: BY,
            };
            let revision = keep_snapshot(writing, &existing, seen)?;
            return Ok((existing, revision));
        }
        let id = writing.id::<kinds::ExternalLink>()?;
        let number = format!("{}{}", self.prefix, now.number);
        let columns = set!("external_links";
            "id" => id.clone(),
            "project_id" => self.task.project_id.clone(),
            "task_id" => self.task.id.clone(),
            "connection_id" => self.connection_id.clone(),
            "product" => product.to_owned(),
            "kind" => "change".to_owned(),
            "external_id" => now.id.clone(),
            "ref" => format!("{}{number}", self.snapshot.repository().join("/")),
            "key" => number,
            "url" => now.url.clone(),
        );
        let columns = with_snapshot(columns, self.snapshot.json());
        writing.insert(
            &columns
                .with("listening", 1)
                .with("created_at", at.to_owned())
                .with("updated_at", at.to_owned()),
        )?;
        Ok((id, 1))
    }

    /// The folder on the head: its base where that moved, and its branch where it had none.
    fn branched(&self, writing: &Writing<'_>, at: &str) -> Result<(), ActError> {
        let (row, base) = (&self.row, &self.started.base);
        if !self.started.rebased && row.branched {
            return Ok(());
        }
        let mut set = set!("folders"; "base_commit" => base.clone());
        if !row.branched {
            set = set.with("branched_at", at.to_owned());
        }
        let revision = writing.change(&row.folder_id, &set)?;
        writing.record(&self.fact(
            AggregateType::Folder,
            (&row.folder_id, revision),
            "folder.branched",
            fields! {
                "from" => row.branch.as_str(),
                "to" => row.branch.as_str(),
                "base" => base.clone(),
                "onto" => self.tip.as_str(),
                "attached" => self.now.url.as_str(),
            },
        ))?;
        Ok(())
    }

    /// Keeps it, giving its link's id.
    pub fn keep(&self, writing: &Writing<'_>) -> Result<String, ActError> {
        let followed =
            writing.read(|connection| self.followed(connection).map_err(ActError::from))?;
        let (at, now) = (writing.timestamp()?, &self.now);
        self.change(writing, &at)?;
        let (id, revision) = self.link(writing, &at)?;
        writing.record(&self.fact(
            AggregateType::ExternalLink,
            (&id, revision),
            "external_link.change_attached",
            fields! {
                "url" => now.url.as_str(),
                "number" => now.number.0,
                "source" => now.source.as_str(),
                "branch" => self.row.branch.as_str(),
                "started" => self.started.again,
            },
        ))?;
        for (link_id, project_id) in &followed {
            let set = set!("external_links"; "listening" => 0, "updated_at" => at.clone());
            let revision = writing.change(link_id, &set)?;
            let stopped = self.fact(
                AggregateType::ExternalLink,
                (link_id, revision),
                "external_link.stopped_listening",
                fields! { "attached" => now.url.as_str() },
            );
            writing.record(&Fact {
                project_id: Some(project_id),
                ..stopped
            })?;
        }
        // Nothing of it goes by a Ship, so nothing is held for one.
        if self.snapshot.is("guarded") {
            release_holds(
                writing,
                &self.instance,
                &self.task.id,
                Some(&self.row.folder_id),
            )?;
        }
        self.branched(writing, &at)?;
        index_task(writing, &self.task.id)?;
        let place = self.place.as_ref().map(|name| format!(" in {name}"));
        let went_to = self.upstream.then(|| {
            let path = self.snapshot.repository().join("/");
            format!(" on {path}, from the same branch")
        });
        let title = format!(
            "Following {}{}{}: {}",
            self.snapshot.name(),
            place.unwrap_or_default(),
            went_to.unwrap_or_default(),
            now.title
        );
        let said = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => title,
        );
        let to = At::of(&self.task.project_id, &self.task.thread_id);
        add_item(writing, &to, &said)?;
        // A chat on Scratch that follows a pull request now moves to the board.
        off_scratch(writing, &self.instance, &self.task.id)?;
        touch_card(writing, &self.task.id)?;
        Ok(id)
    }
}

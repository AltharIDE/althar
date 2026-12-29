//! What follows once a task's pull request merged: what was stacked on it goes where it went, and what waited for it has it
//! (`retargetAbove`, `bringInWaiting`, packages/runtime/src/workflow/changes/changeHost.ts). Each is done outside Althar
//! first and written after, and doing it again does nothing more: a stop between the two leaves it to the next look, which
//! takes up a merge whose look never ended.

use std::path::Path;

use althar_connectors::model::ChangeEdit;
use althar_domain::AggregateType;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::heard::{line, show};
use super::keeping::{keep_seen, nothing_else};
use super::records::{Link, Snapshot, json_of, links_of};
use super::turns::Listening;
use crate::failed::Failed;
use crate::outward::Action;

/// A folder of a merged change's, or beside one.
struct Folder {
    id: String,
    project_id: String,
    path: String,
    name: String,
    toward: Option<String>,
}

/// What merged, and what is stacked on it: where it went, and each folder above with the pull request of it that still goes
/// into the merged one's branch.
struct Stack {
    branch: String,
    toward: Option<String>,
    above: Vec<(Folder, Option<String>)>,
}

const FOLDER: &str = "w.id, w.project_id, w.path, coalesce(w.name, w.branch), w.toward";

fn folder(row: &althar_record::rusqlite::Row<'_>) -> althar_record::rusqlite::Result<Folder> {
    Ok(Folder {
        id: row.get(0)?,
        project_id: row.get(1)?,
        path: row.get(2)?,
        name: row.get(3)?,
        toward: row.get(4)?,
    })
}

fn stack_of(connection: &Connection, task_id: &str, url: &str) -> Result<Option<Stack>, ReadError> {
    let below: Option<(String, String, String, Option<String>)> = first(
        connection,
        "SELECT w.id, w.binding_id, w.branch, w.toward FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            WHERE c.pull_request_url = ?1 AND w.task_id = ?2 ORDER BY c.created_at DESC LIMIT 1",
        [url, task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let Some((id, binding_id, branch, toward)) = below else {
        return Ok(None);
    };
    let on_it = format!(
        "SELECT {FOLDER} FROM folders w WHERE w.task_id = ?1 AND w.binding_id = ?2 AND w.toward = ?3 AND w.reviewing IS NULL
            AND w.state <> 'cleaned' AND w.id <> ?4"
    );
    let folders: Vec<Folder> = rows(
        connection,
        &on_it,
        [task_id, &binding_id, &branch, &id],
        folder,
    )?;
    let mut above = Vec::new();
    for one in folders {
        let open: Option<String> = first(
            connection,
            "SELECT l.url FROM repository_changes c JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change'
                WHERE c.folder_id = ?1 AND l.state = 'open' AND json_extract(l.snapshot, '$.target') = ?2
                ORDER BY l.created_at DESC LIMIT 1",
            [&one.id, &branch],
            |row| row.get(0),
        )?;
        above.push((one, open));
    }
    Ok(Some(Stack {
        branch,
        toward,
        above,
    }))
}

impl Listening {
    /// Once a change's pull request merges, each change of the task stacked on it goes into what the merged one went into (a
    /// task is a conversation plus parts, "Starting and splitting"): its folder works toward that from here, and its open pull
    /// request, which went into the merged one's branch, is pointed there on its host, said in the thread. One its host won't
    /// point elsewhere is said too, and the person points it.
    pub(super) async fn retarget_above(
        &self,
        link: &Link,
        merged: &Snapshot,
    ) -> Result<(), Failed> {
        let (task, url) = (link.task_id.clone(), merged.url().to_owned());
        let stack = self
            .read(move |connection| stack_of(connection, &task, &url))
            .await?;
        let Some(stack) = stack else {
            return Ok(());
        };
        let into = merged.target().map(str::to_owned).or(stack.toward.clone());
        for (one, open) in stack.above {
            let mut pointed = None;
            let mut said = None;
            if let (Some(into), Some(open)) = (&into, open) {
                match self.point(link, merged, &open, into).await {
                    Ok((its, snapshot)) => {
                        said = Some(format!(
                            "{} goes into {into} now, as {} merged.",
                            snapshot.name(),
                            merged.name()
                        ));
                        pointed = Some((its, snapshot));
                    }
                    Err(error) => {
                        tracing::warn!(error = %error, "Could not point a stacked pull request elsewhere");
                        said = Some(format!(
                            "{} merged, but the pull request stacked on it still goes into {}: point it at {into} on its host.",
                            merged.name(),
                            stack.branch
                        ));
                    }
                }
            }
            let (link, system) = (link.clone(), self.instance.system_id.clone());
            let (toward, below) = (stack.toward.clone(), merged.url().to_owned());
            let moving = move |writing: &Writing<'_>| {
                let revision =
                    writing.change(&one.id, &set!("folders"; "toward" => toward.clone()))?;
                writing.record(&Fact {
                    project_id: Some(&one.project_id),
                    aggregate_type: AggregateType::Folder,
                    aggregate_id: &one.id,
                    revision,
                    kind: "folder.toward_set",
                    payload: fields! { "toward" => toward, "below" => below },
                    actor_id: &system,
                    command_id: None,
                })?;
                if let Some((its, snapshot)) = pointed {
                    let by = "changeHost.retargetAbove";
                    keep_seen(writing, &system, &its, &snapshot, by, nothing_else())?;
                }
                if let Some(said) = said {
                    show(writing, &link, &line(said))?;
                }
                touch_card(writing, &link.task_id)
            };
            self.ledger.write(None, moving).await?;
        }
        Ok(())
    }

    /// Points the task's pull request at `url` at another branch on its host, once: it as it is now.
    async fn point(
        &self,
        merged_link: &Link,
        merged: &Snapshot,
        url: &str,
        into: &str,
    ) -> Result<(Link, Snapshot), Failed> {
        let task = merged_link.task_id.clone();
        let links = self
            .read(move |connection| links_of(connection, &task))
            .await?;
        let its = links
            .into_iter()
            .find(|link| link.seen().is_ok_and(|seen| seen.url() == url));
        let its = its.ok_or_else(|| ActError::not_found("pull request", url))?;
        let mut snapshot = its.seen()?;
        let connection_id = its.connection_id.clone().unwrap_or_default();
        let (_, adapters) = self.connections.adapters(&connection_id).await?;
        let host = adapters.host;
        let host = host.ok_or_else(|| ActError::not_found("connection", &connection_id))?;
        let path = snapshot.repository();
        let repository = host.repository(&path).await?;
        let now = host.change(&repository, snapshot.number(), false).await?;
        let edit = ChangeEdit {
            base: Some(into.to_owned()),
            ..ChangeEdit::default()
        };
        let action = Action {
            project_id: its.project_id.clone(),
            subject: ("external_link", its.id.clone()),
            target: format!("{}:{}", its.product, path.join("/")),
            operation: "edit_change",
            key: format!("retarget:{}:{}", its.id, merged.url()),
            request: fields! { "number" => json_of(&snapshot.number()), "base" => into },
            retryable: true,
        };
        let asked = host.edit_change(&repository, &now, &edit);
        let edited = self.outside.act(action, None, |_| true, asked).await?;
        snapshot.set("target", edited.target);
        Ok((its, snapshot))
    }

    /// Once a change merges, each change of the task that waited for it waits no more: what it goes into, with what merged, is
    /// brought into its branch, as keeping a branch current does. A conflict is its lead's, as any is.
    pub(super) async fn bring_in_waiting(
        &self,
        link: &Link,
        merged: &Snapshot,
    ) -> Result<(), Failed> {
        let (task, url) = (link.task_id.clone(), merged.url().to_owned());
        let waiting = self
            .read(move |connection| {
                let on_it = format!(
                    "SELECT {FOLDER} FROM folders w WHERE w.task_id = ?1 AND w.waits_for IN (
                        SELECT c.folder_id FROM repository_changes c WHERE c.pull_request_url = ?2)"
                );
                rows(connection, &on_it, [task, url], folder)
            })
            .await?;
        for one in waiting {
            let into = merged.target().map(str::to_owned).or(one.toward.clone());
            let into = into.unwrap_or_else(|| "main".to_owned());
            let brought = self.bring_in(Path::new(&one.path), &into).await;
            let (merged_name, name) = (merged.name(), &one.name);
            let said = match brought {
                Brought::Merged => {
                    format!("{merged_name} merged: {name} has {into} in now, and waits no more.")
                }
                Brought::Conflicts | Brought::Not => {
                    let how = if matches!(brought, Brought::Conflicts) {
                        "conflicts"
                    } else {
                        "didn’t work"
                    };
                    format!(
                        "{merged_name} merged: {name} waits no more, but bringing {into} in {how}; its lead brings it in."
                    )
                }
            };
            let (link, system) = (link.clone(), self.instance.system_id.clone());
            let url = merged.url().to_owned();
            let over = move |writing: &Writing<'_>| {
                let waits = set!("folders"; "waits_for" => None::<String>);
                let revision = writing.change(&one.id, &waits)?;
                writing.record(&Fact {
                    project_id: Some(&one.project_id),
                    aggregate_type: AggregateType::Folder,
                    aggregate_id: &one.id,
                    revision,
                    kind: "folder.wait_over",
                    payload: fields! { "merged" => url },
                    actor_id: &system,
                    command_id: None,
                })?;
                show(writing, &link, &line(said))?;
                touch_card(writing, &link.task_id)
            };
            self.ledger.write(None, over).await?;
        }
        Ok(())
    }

    async fn bring_in(&self, path: &Path, into: &str) -> Brought {
        let git = &self.git;
        // One that can't be fetched merges what is known of it here.
        git.outcome(path, ["fetch", "--quiet", "origin", into])
            .await;
        let named = format!("refs/remotes/origin/{into}");
        let tip = git
            .outcome(path, ["rev-parse", "--verify", "-q", &named])
            .await;
        // A merge its lead is in the middle of is its own: aborting over it would lose what they resolved.
        let under_way = ["rev-parse", "--verify", "-q", "MERGE_HEAD"];
        if tip.stdout.is_empty() || git.outcome(path, under_way).await.is_ok() {
            return Brought::Not;
        }
        let as_althar = [
            "-c",
            "user.name=Althar",
            "-c",
            "user.email=althar@localhost",
        ];
        let merge = ["merge", "--no-edit", &tip.stdout];
        if git
            .outcome(path, as_althar.into_iter().chain(merge))
            .await
            .is_ok()
        {
            return Brought::Merged;
        }
        git.outcome(path, ["merge", "--abort"]).await;
        Brought::Conflicts
    }
}

/// How bringing a branch into another went.
enum Brought {
    Merged,
    Conflicts,
    Not,
}

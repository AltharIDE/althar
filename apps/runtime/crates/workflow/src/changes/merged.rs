//! What follows once a task's pull request merged: what was stacked on it goes where it went (`retargetAbove`,
//! packages/runtime/src/workflow/changes/changeHost.ts), and what waited for it has it (`waiting.rs`). Each is done outside
//! Althar first and written after, and doing it again does nothing more: a stop between the two, or a host that can't be
//! asked just now, leaves it to the next look, which takes up a merge whose look never ended.

use althar_connectors::errors::Reason;
use althar_connectors::model::{ChangeEdit, ChangeState};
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
pub(super) struct Folder {
    pub id: String,
    pub project_id: String,
    pub path: String,
    pub name: String,
    pub toward: Option<String>,
    pub branch: String,
    pub state: String,
}

/// What merged, and what is stacked on it: where it went, and each folder above with the pull request of it that still goes
/// into the merged one's branch, where it is listened to: one that isn't is the person's to point.
struct Stack {
    branch: String,
    toward: Option<String>,
    above: Vec<(Folder, Option<String>)>,
}

pub(super) const FOLDER: &str =
    "w.id, w.project_id, w.path, coalesce(w.name, w.branch), w.toward, w.branch, w.state";

pub(super) fn folder(
    row: &althar_record::rusqlite::Row<'_>,
) -> althar_record::rusqlite::Result<Folder> {
    Ok(Folder {
        id: row.get(0)?,
        project_id: row.get(1)?,
        path: row.get(2)?,
        name: row.get(3)?,
        toward: row.get(4)?,
        branch: row.get(5)?,
        state: row.get(6)?,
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
                  AND l.task_id = (SELECT task_id FROM folders WHERE id = c.folder_id)
                WHERE c.folder_id = ?1 AND l.state = 'open' AND l.listening = 1 AND json_extract(l.snapshot, '$.target') = ?2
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

/// Whether what stopped a pull request being pointed elsewhere passes, so it is tried again rather than said: only its host's
/// own refusal, or no connection to ask through, is the person's to do something about.
fn passes(error: &Failed) -> bool {
    match error {
        Failed::Host(failed) => !matches!(
            failed.reason,
            Reason::Forbidden | Reason::NotFound | Reason::Rejected
        ),
        Failed::Git(_) | Failed::Unstarted(_) => true,
        Failed::Push(_) | Failed::Refused(_) => false,
        Failed::Act(error) => matches!(error, ActError::Read(_) | ActError::Write(_)),
    }
}

impl Listening {
    /// Once a change's pull request merges, each change of the task stacked on it goes into what the merged one went into (a
    /// task is a conversation plus parts, "Starting and splitting"): its folder works toward that from here, and its open pull
    /// request, which went into the merged one's branch, is pointed there on its host, said in the thread. One its host won't
    /// point elsewhere is said too, and the person points it; one its host can't be asked about now fails this, to be tried
    /// again.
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
                match self.point(link, merged, (&open, &stack.branch), into).await {
                    Ok(Some((its, snapshot))) => {
                        said = Some(format!(
                            "{} goes into {into} now, as {} merged.",
                            snapshot.name(),
                            merged.name()
                        ));
                        pointed = Some((its, snapshot));
                    }
                    Ok(None) => {}
                    Err(error) if passes(&error) => return Err(error),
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

    /// Points the task's pull request at `url` at another branch on its host, once: it as it goes there. None where it isn't open,
    /// or went `from` no more: where it goes was chosen since, and is left so.
    async fn point(
        &self,
        merged_link: &Link,
        merged: &Snapshot,
        (url, from): (&str, &str),
        into: &str,
    ) -> Result<Option<(Link, Snapshot)>, Failed> {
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
        if now.state != ChangeState::Open {
            return Ok(None);
        }
        if now.target != from {
            // Pointed there already, by a look a stop cut short or by its host as the branch went, it is said and kept all the
            // same.
            snapshot.set("target", now.target.clone());
            return Ok((now.target == into).then_some((its, snapshot)));
        }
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
            again: None,
        };
        let asked = host.edit_change(&repository, &now, &edit);
        let edited = self.outside.act(action, None, |_| true, asked).await?;
        snapshot.set("target", edited.target);
        Ok(Some((its, snapshot)))
    }
}

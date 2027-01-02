//! A description a lead gives for a pull request that is open already (`redescribe`, `editOnHost` and `lastSetBody`,
//! packages/runtime/src/workflow/changes/changeHost.ts): its part of each is set as the pull request would open with it, and
//! what Althar put around it stays. One changed on its host since Althar last set it, or that Althar never described, is left.

use std::path::PathBuf;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{ChangeEdit, ChangeRequest, ChangeState};
use althar_kit::background::contained;
use althar_kit::errors::ErrorCode;
use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::states::links::{Seen, keep_snapshot};
use althar_record::{Writing, fields, set};
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_place::code_hosts::credit::for_host;
use althar_rt_place::code_hosts::descriptions::{same_description, with_described};
use althar_rt_place::code_hosts::pull_request_words::{Saying, described_of};
use althar_rt_place::policy::conventions::conventions_at;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::Changes;
use super::reaching::Reached;
use super::records::{Link, Snapshot, json_of, links_of};
use super::turns::Listening;
use crate::failed::Failed;
use crate::outward::Action;

/// What a lead gave: the description of each repository's pull request, by the repository's slug, and what the task built.
#[derive(Clone, Copy)]
pub(crate) struct Anew<'a> {
    pub given: &'a [(String, String)],
    pub built: Option<&'a str>,
}

/// One of the task's open pull requests a description was given for.
struct Its {
    link: Link,
    seen: Snapshot,
    /// Its repository's worktree here.
    path: PathBuf,
    text: String,
}

/// The repository a pull request of the task is of, and its worktree here.
fn where_of(
    connection: &Connection,
    (task_id, device_id): (&str, &str),
    url: &str,
) -> Result<Option<(String, String)>, ReadError> {
    first(
        connection,
        "SELECT b.slug, w.path FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            JOIN repository_bindings b ON b.id = w.binding_id
            WHERE c.pull_request_url = ?1 AND w.task_id = ?2 AND w.device_id = ?3 LIMIT 1",
        [url, task_id, device_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// The description Althar last set on a pull request, as its host gave it back, by the receipts of its opening and of its edits
/// that set one: an edit of the title alone echoes whatever the description was, someone else's words too, so it never counts.
/// None where it set none, as on one a task was attached to.
pub(super) fn last_set(
    connection: &Connection,
    link: &Link,
    url: &str,
) -> Result<Option<String>, ReadError> {
    let last: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(m.response, '$.body') AS body FROM mutation_receipts m JOIN work_items w ON w.id = m.work_item_id
            WHERE m.state = 'confirmed' AND m.response IS NOT NULL AND (
              (m.operation = 'edit_change' AND w.subject_type = 'external_link' AND w.subject_id = ?1
                AND json_extract(m.request, '$.body') IS NOT NULL)
              OR (m.operation = 'open_change' AND w.subject_type = 'task' AND w.subject_id = ?2
                AND lower(json_extract(m.response, '$.url')) = ?3))
            ORDER BY m.created_at DESC, m.rowid DESC LIMIT 1",
        [&link.id, &link.task_id, &url.to_lowercase()],
        |row| row.get(0),
    )?;
    Ok(last.flatten())
}

/// Whether an edit's answer was lost on the way, so the host may have made it: its receipt stays uncertain, and nobody may say
/// it didn't.
pub(super) fn is_unsure(error: &Failed) -> bool {
    match error {
        Failed::Act(ActError::Refused(code)) => matches!(**code, ErrorCode::OutwardUncertain),
        Failed::Host(failed) => may_have_landed(failed),
        _ => false,
    }
}

/// The same of a host's own failure.
pub(crate) fn may_have_landed(failed: &ConnectorFailed) -> bool {
    matches!(failed.reason, Reason::Unreachable | Reason::InvalidResponse)
}

/// Why a lead's description didn't go, in words for it, where that is the host's or the person's to put right.
pub(crate) fn refusal_of(error: &Failed) -> Option<String> {
    const NOT_CONNECTED: &str = "Althar isn’t connected to this repository’s host, so it can’t reach the pull request. Tell the person.";
    match error {
        Failed::Act(ActError::Read(ReadError::NotFound { kind, .. })) => match *kind {
            "pull request" => Some(
                "This task has no pull request yet. Althar opens one when the plan’s steps are done.".to_owned(),
            ),
            "connection" => Some(NOT_CONNECTED.to_owned()),
            _ => None,
        },
        Failed::Act(ActError::Refused(code)) => {
            matches!(**code, ErrorCode::NotConnected { .. }).then(|| NOT_CONNECTED.to_owned())
        }
        Failed::Host(failed) => Some(format!("The code host said: {}", failed.message)),
        _ => None,
    }
}

impl Changes {
    /// Sets the descriptions a lead just gave on the task's open pull requests: what became of each, in a line for it.
    pub(crate) async fn redescribe(&self, task_id: &str, anew: Anew<'_>) -> Vec<String> {
        match self.0.listening.redescribe(task_id, anew).await {
            Ok(lines) => lines,
            Err(error) => {
                tracing::warn!(place = "Changes.redescribe", %error, "A lead’s description did not reach its pull request");
                Vec::new()
            }
        }
    }
}

impl Listening {
    async fn redescribe(&self, task_id: &str, anew: Anew<'_>) -> Result<Vec<String>, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let given = anew.given.to_vec();
        let read = self.read(move |connection| {
            let mut described = Vec::new();
            for link in links_of(connection, &task)? {
                let Some(seen) = link.seen().ok().filter(Snapshot::is_open) else {
                    continue;
                };
                if link.connection_id.is_none() {
                    continue;
                }
                let of = where_of(connection, (&task, &device), seen.url())?;
                let Some((slug, path)) = of else {
                    continue;
                };
                let text = given.iter().find(|(repository, _)| *repository == slug);
                let Some((_, text)) = text.cloned() else {
                    continue;
                };
                let path = path.into();
                described.push(Its {
                    link,
                    seen,
                    path,
                    text,
                });
            }
            Ok(described)
        });
        let mut lines = Vec::new();
        for its in read.await? {
            let name = its.seen.name();
            let unreached = || format!("{name} kept its description: Althar couldn’t reach it.");
            let setting = Box::pin(self.describe_anew(&its, anew.built));
            let line = match contained(setting).await {
                None => Some(unreached()),
                Some(Ok(line)) => line,
                Some(Err(error)) if is_unsure(&error) => Some(format!(
                    "Althar couldn't tell whether {name} took your new description: its host's answer was lost. Read it with read_pull_request before saying either way."
                )),
                Some(Err(error)) => Some(match refusal_of(&error) {
                    Some(why) => format!("{name} kept its description: {why}"),
                    None => unreached(),
                }),
            };
            lines.extend(line);
        }
        Ok(lines)
    }

    /// Sets one of them: what to tell the lead, and nothing where its host has it closed or it says that already.
    async fn describe_anew(
        &self,
        its: &Its,
        built: Option<&str>,
    ) -> Result<Option<String>, Failed> {
        let name = its.seen.name();
        let on = self
            .current(&its.link.task_id, Some(its.seen.url()))
            .await?;
        let now = (on.host).change(&on.repository, on.seen.number(), false);
        let now = now.await?;
        if now.state != ChangeState::Open {
            return Ok(None);
        }
        let (link, url) = (its.link.clone(), now.url.clone());
        let last = self.read(move |connection| last_set(connection, &link, &url));
        let Some(last) = last.await? else {
            return Ok(Some(format!(
                "{name} wasn't described by Althar, so its description stays as it is: edit_pull_request sets yours on it, if it should."
            )));
        };
        if !same_description(&last, &now.body) {
            let host = host_name(on.host.as_ref());
            return Ok(Some(format!(
                "{name}'s description was changed on {host} since Althar set it, so it stays as it is: edit_pull_request sets yours over it, if it should."
            )));
        }
        let template = conventions_at(&self.git, &its.path, "HEAD").await.template;
        // An agent may sign what it writes as it signs a commit; that stays here too.
        let agents = self.agent_names();
        let built = built.map(|built| for_host(built, &agents));
        let described = described_of(&Saying {
            built: built.as_deref(),
            template: template.as_ref().map(|template| template.text.as_str()),
            written: Some(&for_host(&its.text, &agents)),
            ..Saying::default()
        });
        let body = with_described(&now.body, &described);
        if described.is_empty() || same_description(&body, &now.body) {
            return Ok(None);
        }
        let edit = ChangeEdit {
            body: Some(body),
            ..ChangeEdit::default()
        };
        self.edit_on_host(&on, &now, &edit).await?;
        Ok(Some(format!("{name} has your new description.")))
    }

    /// Sets a pull request's title or description on its host, kept with a receipt, which says what Althar last set; what is
    /// kept of it takes the title as the host gave it back. A refusal is the host's, in its words.
    pub(super) async fn edit_on_host(
        &self,
        on: &Reached,
        now: &ChangeRequest,
        edit: &ChangeEdit,
    ) -> Result<ChangeRequest, Failed> {
        let (title, body) = (edit.title.as_deref(), edit.body.as_deref());
        let said = [title, body].map(Option::unwrap_or_default).join("\0");
        let digest = sha256_hex(&format!("{said}\0{}", self.now()));
        let key = format!("edit_change:{}:{}", on.link.id, &digest[..32]);
        let request: Json = fields! {
            "number" => json_of(&on.seen.number()),
            "title" if title,
            "body" if body,
        };
        let editing = Action {
            retryable: false,
            ..on.action("edit_change", key, request)
        };
        let asking = on.host.edit_change(&on.repository, now, edit);
        let edited: ChangeRequest = self.outside.act(editing, None, |_| true, asking).await?;
        let (link, title) = (on.link.clone(), edited.title.clone());
        let keeping = move |writing: &Writing<'_>| {
            let kept = writing.read(|connection| {
                let kept = "SELECT snapshot FROM external_links WHERE id = ?1";
                let kept: Option<String> = first(connection, kept, [&link.id], |row| row.get(0))?;
                Ok::<_, ActError>(kept)
            })?;
            let kept = kept.and_then(|kept| Snapshot::read(&link.id, &kept).ok());
            if let Some(mut kept) = kept.filter(|kept| kept.title() != title) {
                kept.set("title", title);
                let seen = Seen {
                    snapshot: kept.json().clone(),
                    set: set!("external_links"; "updated_at" => writing.timestamp()?),
                    by: "changeHost.edit",
                };
                keep_snapshot(writing, &link.id, seen)?;
            }
            touch_card(writing, &link.task_id)
        };
        self.ledger.write(None, keeping).await?;
        self.pace.news(&on.link.task_id, self.now() as f64);
        Ok(edited)
    }
}

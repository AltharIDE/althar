//! Accepting a task with no pull request, which merges it here, and pushing what merged, its own step.

use std::path::PathBuf;

use althar_kit::errors::ErrorCode;
use althar_record::ledger::Cause;
use althar_rt_store::ActError;
use althar_rt_store::reads::{first, rows};
use althar_rt_workflow::changes::Stands;
use althar_rt_workflow::failed::Failed;
use serde_json::Value;

use super::words::{CantMerge, cant_merge, each_once, push_moved, push_refused};
use super::{Given, Moves, Named, NotMoved, Outcome};

/// A repository of a task with work of its own here and no pull request, at the head its branch has now: none where git can't
/// tell.
#[derive(Clone, Debug)]
pub struct Here {
    pub slug: String,
    pub name: String,
    pub base: String,
    pub head: Option<String>,
}

/// A task's pull request still open, at the head it was last seen at.
#[derive(Clone, Debug)]
pub struct OpenChange {
    pub url: String,
    pub head: Option<String>,
}

/// Why it can't merge, in the card's words, where its code says it can't.
pub(super) fn unmergeable(slug: &str, error: &Failed) -> Option<String> {
    match super::code_of(error)? {
        ErrorCode::CantMerge {
            why,
            into,
            files,
            detail,
            change,
        } => {
            let cant = CantMerge {
                why: *why,
                into: into.as_deref(),
                files,
                detail,
                change: change.as_deref(),
            };
            Some(cant_merge(slug, &cant))
        }
        _ => None,
    }
}

/// What a merge or push is caused by: the person's press where one is answered, else whoever makes the move.
fn caused_by(actor_id: &str) -> Cause {
    Cause::answered().unwrap_or_else(|| Cause {
        actor_id: actor_id.to_owned(),
        command_id: None,
    })
}

impl Moves {
    /// Up to the heads read, all of its repositories or none, nothing pushed; merged, it settles.
    pub(super) async fn merges_here(
        &self,
        (task, actor_id): (&Named, &str),
        given: Given,
    ) -> Result<Outcome, NotMoved> {
        let slug = &task.slug;
        if self.standing(&task.id).await?.state != "open" {
            return Ok(Outcome::Nothing(format!("{slug} is settled already.")));
        }
        let heads = given.heads.clone().unwrap_or_default();
        let stands: Stands = Box::pin({
            let given = given.clone();
            async move { given.stands().await }
        });
        let (cause, id) = (caused_by(actor_id), task.id.clone());
        let merging = (self.changes).merge_here_while(cause, id, heads, stands);
        let merged = match merging.await {
            Ok(merged) => merged,
            Err(error) => {
                return match unmergeable(slug, &error) {
                    Some(why) => Ok(Outcome::Nothing(why)),
                    None => Err(error.into()),
                };
            }
        };
        let into = each_once(merged).join(" and ");
        let into = if into.is_empty() {
            "its default branch"
        } else {
            &into
        };
        let id = task.id.clone();
        let settled = self.read(move |connection| {
            let state = "SELECT state = 'done' FROM tasks WHERE id = ?1";
            first(connection, state, [&id], |row| row.get::<_, bool>(0))
        });
        let done = match settled.await?.unwrap_or(false) {
            true => ", and it is done",
            false => "",
        };
        Ok(Outcome::Done(format!(
            "Merged {slug} into {into} here{done}. Nothing was pushed: push_accepted_task pushes it, when the person says so."
        )))
    }

    pub(super) async fn pushes_here(
        &self,
        (task, actor_id): (&Named, &str),
        given: Given,
    ) -> Result<Outcome, NotMoved> {
        let (slug, heads) = (&task.slug, given.heads.clone());
        let stands: Stands = Box::pin(async move { given.stands().await });
        let (cause, id) = (caused_by(actor_id), task.id.clone());
        let pushing = (self.changes).push_here_while(cause, id, heads, stands);
        let pushed = match pushing.await {
            Ok(pushed) => pushed,
            Err(error)
                if matches!(
                    super::code_of(&error),
                    Some(ErrorCode::ChangedSinceSeen { .. })
                ) =>
            {
                return Ok(Outcome::Nothing(push_moved(slug)));
            }
            Err(Failed::Push(refused)) => return Ok(Outcome::Nothing(push_refused(&refused))),
            Err(error) => return Err(error.into()),
        };
        if pushed.is_empty() {
            return Ok(Outcome::Nothing(format!(
                "{slug} has nothing merged here to push, or its default branch follows no remote."
            )));
        }
        let pushed = pushed
            .iter()
            .map(|(branch, remote)| format!("{branch} to {remote}"));
        let pushed: Vec<String> = pushed.collect();
        Ok(Outcome::Done(format!(
            "Pushed {}, for {slug}.",
            pushed.join(" and ")
        )))
    }

    /// The task's repositories without a pull request: what merges here, at the heads they are at now.
    pub async fn here(&self, task_id: &str) -> Result<Vec<Here>, ActError> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| {
            let all = "SELECT b.slug, b.display_name, coalesce(w.toward, b.default_base_ref, w.base_ref), w.path
              FROM folders w
              JOIN repository_bindings b ON b.id = w.binding_id
              JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
              WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.branched_at IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL)
              ORDER BY b.created_at, b.rowid";
            rows(connection, all, [&task, &device], |row| {
                let here = Here {
                    slug: row.get(0)?,
                    name: row.get(1)?,
                    base: row.get(2)?,
                    head: None,
                };
                Ok((here, PathBuf::from(row.get::<_, String>(3)?)))
            })
        });
        let mut all = Vec::new();
        for (mut one, worktree) in read.await? {
            let head = self.queries.git.commits_of(&worktree, &["HEAD"]).await;
            one.head = head.into_iter().flatten().next();
            all.push(one);
        }
        Ok(all)
    }

    /// The task's pull requests still open, oldest first.
    pub async fn open_changes(&self, task_id: &str) -> Result<Vec<OpenChange>, ActError> {
        let task = task_id.to_owned();
        let links = self.read(move |connection| {
            let links = "SELECT snapshot FROM external_links WHERE task_id = ?1 AND kind = 'change' ORDER BY created_at";
            rows(connection, links, [&task], |row| row.get::<_, String>(0))
        });
        let open = links.await?.into_iter().filter_map(|snapshot| {
            let seen: Value = serde_json::from_str(&snapshot).ok()?;
            let of = |name: &str| seen.get(name).and_then(Value::as_str).map(str::to_owned);
            (of("state").as_deref() == Some("open")).then_some(())?;
            Some(OpenChange {
                url: of("url")?,
                head: of("headSha"),
            })
        });
        Ok(open.collect())
    }
}

//! A task's only worktree removed, as its folder part's Remove says while it runs (`leaveWorktree`, packages/runtime/src/
//! workflow/changes/changePublishing.ts): it moves down to a copy, detached where its work starts, what it hadn't committed
//! committed on its branch first, which stays. Its lead carries on in the same folder, told so, and takes a branch again where
//! it writes.

use std::sync::Arc;

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::{Cause, Fact, Writing, fields, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::{ActError, content};

use super::{Row, refused};
use crate::changes::turns::Listening;
use crate::changes::{Changes, Inner};
use crate::failed::Failed;

impl Changes {
    /// Has a task's only worktree be a copy: its branch stays, with all its work.
    pub async fn leave_worktree(&self, cause: Cause, task_id: String) -> Result<(), Failed> {
        let by = cause.actor_id.clone();
        let leaving = move |of: Arc<Inner>, task_id: String| async move {
            of.listening.leave_worktree(&task_id, &by).await
        };
        self.asked(cause, "Changes.leaveWorktree", task_id, leaving)
            .await
    }
}

/// The task's one worktree of its own with its branch, where it can be a copy.
fn only_one(all: Vec<Row>) -> Result<Row, Failed> {
    let none = || refused("The task has no worktree here to remove.".to_owned());
    let mut ready = all.into_iter().filter(|one| one.is_ready);
    let row = ready.next().ok_or_else(none)?;
    if ready.next().is_some() {
        return Err(refused(
            "The task has several changes: name the one to drop.".to_owned(),
        ));
    }
    if row.is_local {
        return Err(refused(
            "The task works Local: move it to a worktree first.".to_owned(),
        ));
    }
    row.may_go()?;
    match row.is_branched {
        true => Ok(row),
        false => Err(none()),
    }
}

impl Listening {
    async fn leave_worktree(&self, task_id: &str, actor_id: &str) -> Result<(), Failed> {
        let row = only_one(self.changes_of(task_id).await?)?;
        self.put_back_first(&row).await?;
        let committed = self
            .commit_left_in(&row, "Work in progress, as the task’s worktree was removed")
            .await?;
        let base = match &row.base_commit {
            Some(base) => base.clone(),
            None => self.git.commit_of(&row.path, "HEAD").await?,
        };
        let detaching = ["switch", "--quiet", "--detach", &base];
        self.git.git(&row.path, detaching).await?;
        let (task, of, by) = (task_id.to_owned(), row.clone(), actor_id.to_owned());
        let left = move |writing: &Writing<'_>| {
            let copy = set!("folders"; "branched_at" => None::<String>);
            let revision = writing.change(&of.id, &copy)?;
            writing.record(&Fact {
                project_id: Some(&of.project_id),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &of.id,
                revision,
                kind: "folder.to_copy",
                payload: fields! { "branch" => of.branch.as_str(), "committed" => committed },
                actor_id: &by,
                command_id: None,
            })?;
            if let Some(thread_id) = &of.thread_id {
                let title = format!(
                    "The worktree is a copy now: {} stays, with all its work.",
                    of.branch
                );
                let said = content!(Notice;
                    "source" => "runtime",
                    "severity" => "info",
                    "title" => title,
                    "description" => Json::Null,
                );
                add_item(writing, &At::of(&of.project_id, thread_id), &said)?;
            }
            touch_card(writing, &task)?;
            Ok::<_, ActError>(revision)
        };
        let revision = self.ledger.write(None, left).await?;
        let body = format!(
            "The task's worktree was removed: {} is a copy now, detached where the work started, and {} keeps all of it{}. Where you write again, Althar makes the task a branch where it stands.",
            row.path.display(),
            row.branch,
            match committed {
                true => ", what you hadn’t committed committed first",
                false => "",
            }
        );
        // It may take a branch and leave it again: each is told of.
        let what = format!("a copy {revision}");
        self.lead_hears(&row, (&what, actor_id), body).await;
        Ok(())
    }
}

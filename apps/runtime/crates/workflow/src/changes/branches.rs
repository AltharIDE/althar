//! Pushing a task's branches with no pull request (`pushBranch`, packages/runtime/src/workflow/changes/changeHost.ts).

use std::path::PathBuf;
use std::time::Duration;

use althar_domain::ChangeTarget;
use althar_git::remotes::PUSH_ALONE;
use althar_kit::errors::{ErrorCode, MergeRefusal};
use althar_record::Writing;
use althar_record::rusqlite::Connection;
use althar_rt_place::host_places::{connections, host_of};
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::heard::line;
use super::pushing::is_commit;
use super::turns::Listening;
use crate::failed::{Failed, PushRefused};

/// How long a push with the person's own git may take.
const PUSHED_WITHIN: Duration = Duration::from_secs(60);

/// A repository of the task's with no pull request.
struct Branch {
    slug: String,
    base: String,
    root: PathBuf,
    worktree: PathBuf,
    branch: String,
    base_commit: Option<String>,
    remotes: Vec<String>,
    target: Option<ChangeTarget>,
}

fn branches_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Branch>, ReadError> {
    rows(
        connection,
        "SELECT b.slug, coalesce(w.toward, b.default_base_ref, w.base_ref, '') AS base, l.path AS root, w.path AS worktree, w.branch, w.base_commit,
              b.remote_fingerprints AS remotes, b.change_target
            FROM folders w
            JOIN repository_bindings b ON b.id = w.binding_id
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.branched_at IS NOT NULL
              AND w.state = 'ready'
              AND NOT EXISTS (SELECT 1 FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL)
            ORDER BY b.created_at, b.rowid",
        [task_id, device_id],
        |row| {
            let remotes: Option<String> = row.get(6)?;
            let target: Option<String> = row.get(7)?;
            Ok(Branch {
                slug: row.get(0)?,
                base: row.get(1)?,
                root: row.get::<_, String>(2)?.into(),
                worktree: row.get::<_, String>(3)?.into(),
                branch: row.get(4)?,
                base_commit: row.get(5)?,
                remotes: remotes
                    .and_then(|remotes| serde_json::from_str(&remotes).ok())
                    .unwrap_or_default(),
                target: target.and_then(|target| target.parse().ok()),
            })
        },
    )
}

/// What was pushed, by its branch where there was one, or how many.
fn pushed_words(branches: &[String]) -> String {
    let mut once: Vec<&String> = Vec::new();
    for branch in branches {
        if !once.contains(&branch) {
            once.push(branch);
        }
    }
    match once.as_slice() {
        [one] => format!("Pushed {one}."),
        several => format!("Pushed {} branches.", several.len()),
    }
}

fn moved_on() -> Failed {
    ErrorCode::CantMerge {
        why: MergeRefusal::Changed,
        into: None,
        files: Vec::new(),
        detail: String::new(),
    }
    .into()
}

impl Listening {
    /// Pushes a task's branch, in each repository without a pull request, to the remote that repository's work goes to, as the
    /// person would from a terminal: up to the commit they saw, `heads` by the repositories' slugs, their remote, the branch's own
    /// name there, their sign-in, never forced. Nothing is opened there; the task says where a pull request can be, and stays as
    /// it was.
    pub(super) async fn push_branch(
        &self,
        task_id: &str,
        heads: &[(String, String)],
    ) -> Result<(), Failed> {
        self.is_here(task_id).await?;
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| {
            let of: Option<(String, String)> = first(
                connection,
                "SELECT k.project_id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1",
                [&task],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Ok((of, branches_of(connection, &device, &task)?))
        });
        let (of, branches) = read.await?;
        let (project_id, thread_id) = of.ok_or_else(|| ActError::not_found("task", task_id))?;
        let asked = branches.iter().filter_map(|one| {
            let head = heads.iter().find(|(slug, _)| *slug == one.slug);
            head.map(|(_, head)| (one, head.as_str()))
        });
        let asked: Vec<_> = asked.collect();
        for (one, _) in &asked {
            self.on_its_branch(&one.worktree, &one.branch).await?;
        }
        let mut pushed = Vec::new();
        let mut refused = None;
        for (one, head) in asked {
            match self.push_one(one, head).await {
                Ok(true) => {
                    pushed.push(one.branch.clone());
                    self.lead.host_moved(&project_id);
                }
                Ok(false) => {}
                Err(error) => {
                    refused = Some(error);
                    break;
                }
            }
        }
        if pushed.is_empty() {
            return Err(refused.unwrap_or_else(|| ActError::not_found("remote", task_id).into()));
        }
        // Refused at one after others went up, those are said all the same: they are on their remote.
        let saying = move |writing: &Writing<'_>| {
            let at = At::of(&project_id, &thread_id);
            add_item(writing, &at, &line(pushed_words(&pushed)))?;
            Ok::<_, ActError>(())
        };
        let said = self.ledger.write(None, saying).await;
        match refused {
            Some(refused) => Err(refused),
            None => Ok(said?),
        }
    }

    /// Pushes one repository's; false where it has no remote its work goes to.
    async fn push_one(&self, one: &Branch, head: &str) -> Result<bool, Failed> {
        if !is_commit(head) {
            return Err(moved_on());
        }
        let (git, root, worktree) = (&self.git, one.root.as_path(), one.worktree.as_path());
        let Some(remote) = git.branch_remote_in(root, &one.base, one.target).await else {
            return Ok(false);
        };
        let tracked = format!("refs/remotes/{remote}/{}", one.branch);
        let there = git.commits_of(root, &[&tracked]).await.into_iter();
        let there = there.flatten().next();
        // Credited as every push is: what the remote has already stays as it is.
        let known = [one.base_commit.as_deref(), there.as_deref()];
        let credited = self.credited(worktree, &one.branch, head, &known).await?;
        // What the person saw, or what crediting made of it, still on the branch: a commit the lead made since isn't theirs to
        // have seen.
        if !git.on_head(worktree, head).await && !git.on_head(worktree, &credited.head).await {
            return Err(moved_on());
        }
        let spec = format!("{}:refs/heads/{}", credited.head, one.branch);
        let alone = PUSH_ALONE.into_iter();
        let pushing = std::iter::once("push").chain(alone);
        let pushing = pushing.chain(["--", &remote, &spec]);
        if let Err(failed) = git.git_within(PUSHED_WITHIN, worktree, pushing).await {
            let device = self.instance.device_id.clone();
            let here = self
                .read(move |connection| connections(connection, &device))
                .await?;
            let host = host_of(git, &here, &one.remotes).await;
            let to = format!("{remote}/{}", one.branch);
            return Err(PushRefused::of(to, &failed, host.map(|host| host.name.to_owned())).into());
        }
        credited.settle().await;
        // What the remote has now, as a fetch would say: git notes it itself only where the remote's fetch takes every branch.
        git.outcome(root, ["update-ref", &tracked, &credited.head])
            .await;
        Ok(true)
    }
}

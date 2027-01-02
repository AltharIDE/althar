//! Pushing a task's branches with no pull request, and what it merged into here (`pushBranch`, `pushHere`, packages/runtime/src/workflow/changes/changeHost.ts).

use std::path::PathBuf;
use std::time::Duration;

use althar_domain::ChangeTarget;
use althar_git::GitFailed;
use althar_git::remotes::PUSH_ALONE;
use althar_kit::errors::{ChangedSinceSeenWhat, ErrorCode, MergeRefusal};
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
pub(super) struct Branch {
    slug: String,
    pub(super) base: String,
    pub(super) root: PathBuf,
    pub(super) worktree: PathBuf,
    pub(super) branch: String,
    base_commit: Option<String>,
    remotes: Vec<String>,
    pub(super) target: Option<ChangeTarget>,
}

pub(super) fn branches_of(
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

/// A repository of the task's with no pull request, and its default branch, which the task may have merged into here.
struct Landed {
    slug: String,
    base: String,
    root: PathBuf,
    worktree: PathBuf,
    base_commit: Option<String>,
    remotes: Vec<String>,
}

/// A default branch's push: the commit it is at, sent to the branch it follows on its remote.
struct Going {
    tip: String,
    remote: String,
    /// The branch there, as the person knows it: origin/main.
    to: String,
    spec: String,
    /// How many commits of it aren't there yet, as last fetched.
    ahead: usize,
}

fn landed_in(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Landed>, ReadError> {
    rows(
        connection,
        "SELECT coalesce(w.toward, b.default_base_ref, w.base_ref, '') AS base, l.path AS root, w.path AS worktree, w.base_commit,
              b.remote_fingerprints AS remotes, b.slug
            FROM folders w
            JOIN repository_bindings b ON b.id = w.binding_id
            JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.branched_at IS NOT NULL
              AND NOT EXISTS (SELECT 1 FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL)",
        [task_id, device_id],
        |row| {
            let remotes: Option<String> = row.get(4)?;
            Ok(Landed {
                slug: row.get(5)?,
                base: row.get(0)?,
                root: row.get::<_, String>(1)?.into(),
                worktree: row.get::<_, String>(2)?.into(),
                base_commit: row.get(3)?,
                remotes: remotes
                    .and_then(|remotes| serde_json::from_str(&remotes).ok())
                    .unwrap_or_default(),
            })
        },
    )
}

fn led(connection: &Connection, task_id: &str) -> Result<Option<(String, String)>, ReadError> {
    first(
        connection,
        "SELECT k.project_id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// What was pushed, by its branch where there was one, or how many.
fn pushed_words(branches: &[String], commits: usize) -> String {
    let mut once: Vec<&String> = Vec::new();
    for branch in branches {
        if !once.contains(&branch) {
            once.push(branch);
        }
    }
    let what = match once.as_slice() {
        [one] => (*one).clone(),
        several => format!("{} branches", several.len()),
    };
    match commits {
        0 => format!("Pushed {what}."),
        1 => format!("Pushed {what}, 1 commit."),
        commits => format!("Pushed {what}, {commits} commits."),
    }
}

fn moved_on() -> Failed {
    ErrorCode::CantMerge {
        why: MergeRefusal::Changed,
        into: None,
        files: Vec::new(),
        detail: String::new(),
        change: None,
    }
    .into()
}

impl Listening {
    /// Pushes a task's branch, in each repository without a pull request, to the remote that repository's work goes to, as the
    /// person would from a terminal: up to the commit they saw, `heads` by the repositories' slugs, their remote, the branch's own
    /// name there, their sign-in, never forced. Nothing is opened there; the task says where a pull request can be, and stays as
    /// it was. Each branch that went, and its remote.
    pub(super) async fn push_branch(
        &self,
        task_id: &str,
        heads: &[(String, String)],
    ) -> Result<Vec<(String, String)>, Failed> {
        self.back_first(task_id).await?;
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| {
            Ok((
                led(connection, &task)?,
                branches_of(connection, &device, &task)?,
            ))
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
            match self.push_one(task_id, one, head).await {
                Ok(Some(remote)) => {
                    pushed.push((one.branch.clone(), remote));
                    self.lead.host_moved(&project_id);
                }
                Ok(None) => {}
                Err(error) => {
                    refused = Some(error);
                    break;
                }
            }
        }
        if pushed.is_empty() {
            return Err(refused.unwrap_or_else(|| ActError::not_found("remote", task_id).into()));
        }
        let branches = pushed.iter().map(|(branch, _)| branch.clone()).collect();
        self.say_pushed((&project_id, &thread_id), (branches, 0), refused)
            .await?;
        Ok(pushed)
    }

    /// Refused at one after others went up, those are said all the same: they are on their remote.
    async fn say_pushed(
        &self,
        (project_id, thread_id): (&str, &str),
        (pushed, commits): (Vec<String>, usize),
        refused: Option<Failed>,
    ) -> Result<(), Failed> {
        let at = At::of(project_id, thread_id);
        let saying = move |writing: &Writing<'_>| {
            add_item(writing, &at, &line(pushed_words(&pushed, commits)))?;
            Ok::<_, ActError>(())
        };
        let said = self.ledger.write(None, saying).await;
        match refused {
            Some(refused) => Err(refused),
            None => Ok(said?),
        }
    }

    /// Pushes one repository's: the remote its work goes to, where it has one.
    async fn push_one(
        &self,
        task_id: &str,
        one: &Branch,
        head: &str,
    ) -> Result<Option<String>, Failed> {
        if !is_commit(head) {
            return Err(moved_on());
        }
        let (git, root, worktree) = (&self.git, one.root.as_path(), one.worktree.as_path());
        let Some(remote) = git.branch_remote_in(root, &one.base, one.target).await else {
            return Ok(None);
        };
        let tracked = format!("refs/remotes/{remote}/{}", one.branch);
        let there = git.commits_of(root, &[&tracked]).await.into_iter();
        let there = there.flatten().next();
        // Credited as every push is: what the remote has already stays as it is.
        let known = [one.base_commit.as_deref(), there.as_deref()];
        let credited = self
            .credited(task_id, worktree, &one.branch, head, &known)
            .await?;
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
            let to = format!("{remote}/{}", one.branch);
            return Err(self.refusal(to, &failed, &one.remotes).await?);
        }
        credited.settle().await;
        // What the remote has now, as a fetch would say: git notes it itself only where the remote's fetch takes every branch.
        git.outcome(root, ["update-ref", &tracked, &credited.head])
            .await;
        Ok(Some(remote))
    }

    /// Why a push with the person's own git didn't go, with its host by its name where Althar knows it.
    async fn refusal(
        &self,
        to: String,
        failed: &GitFailed,
        remotes: &[String],
    ) -> Result<Failed, Failed> {
        let device = self.instance.device_id.clone();
        let here = self
            .read(move |connection| connections(connection, &device))
            .await?;
        let host = host_of(&self.git, &here, remotes).await;
        Ok(PushRefused::of(to, failed, host.map(|host| host.name.to_owned())).into())
    }

    /// Pushes the default branches a task's own work merged into here, in each repository without a pull request, to the remote
    /// each follows, as the person would: their sign-in, never forced. What goes is what the branch is on now, which may have
    /// more on it than the task's. Each branch that went, and where to.
    pub(super) async fn push_here(
        &self,
        task_id: &str,
        heads: Option<&[(String, String)]>,
    ) -> Result<Vec<(String, String)>, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        // Its own work is what is past its base: one a history rewrite pruned is found again first, or an empty branch reads as
        // work.
        self.bases_found(task_id).await?;
        let read = self.read(move |connection| {
            Ok((
                led(connection, &task)?,
                landed_in(connection, &device, &task)?,
            ))
        });
        let (of, landed) = read.await?;
        let (project_id, thread_id) = of.ok_or_else(|| ActError::not_found("task", task_id))?;
        let mut going = Vec::new();
        for one in landed {
            let Some(to) = self.landed_to(&one).await? else {
                continue;
            };
            // All the branch holds goes, the person's own commits too: only what they saw does.
            let seen = |heads: &[(String, String)]| {
                heads
                    .iter()
                    .any(|(slug, head)| *slug == one.slug && *head == to.tip)
            };
            if !heads.is_none_or(seen) {
                let what = Some(ChangedSinceSeenWhat::Branch);
                return Err(ErrorCode::ChangedSinceSeen { what }.into());
            }
            going.push((one, to));
        }
        let (mut pushed, mut gone, mut commits) = (Vec::new(), Vec::new(), 0);
        let mut refused = None;
        for (one, to) in going {
            match self.push_landed(&one, &to).await {
                Ok(()) => {
                    gone.push((one.base.clone(), to.to));
                    pushed.push(one.base);
                    commits += to.ahead;
                    self.lead.host_moved(&project_id);
                }
                Err(error) => {
                    refused = Some(error);
                    break;
                }
            }
        }
        match (pushed.is_empty(), refused) {
            (true, Some(refused)) => Err(refused),
            (true, None) => Ok(gone),
            (false, refused) => {
                self.say_pushed((&project_id, &thread_id), (pushed, commits), refused)
                    .await?;
                Ok(gone)
            }
        }
    }

    /// Where one repository's default branch goes; nowhere where the task's own work isn't in it, as in a repository it left
    /// alone, which isn't its to push whatever its branch holds, or where it follows no remote's branch.
    async fn landed_to(&self, one: &Landed) -> Result<Option<Going>, Failed> {
        let (git, root) = (&self.git, one.root.as_path());
        let head = git.commits_of(&one.worktree, &["HEAD"]).await;
        let Some(head) = head.into_iter().flatten().next() else {
            return Ok(None);
        };
        let base = format!("refs/heads/{}", one.base);
        let merged = ["merge-base", "--is-ancestor", &head, &base];
        if one.base_commit.as_ref() == Some(&head) || !git.outcome(root, merged).await.is_ok() {
            return Ok(None);
        }
        let followed =
            "--format=%(upstream:remotename)%09%(upstream:remoteref)%09%(upstream:short)";
        let followed = git.outcome(root, ["for-each-ref", followed, &base]).await;
        let mut followed = followed.stdout.split('\t').map(str::to_owned);
        let mut next = || followed.next().unwrap_or_default();
        let (remote, there, to) = (next(), next(), next());
        // One that follows a branch here rather than a remote's goes nowhere.
        if remote.is_empty() || remote == "." || there.is_empty() {
            return Ok(None);
        }
        // By its commit, read once: one that can't be isn't pushed at all.
        let tip = git.commit_of(root, &base).await?;
        let range = format!("{to}..{tip}");
        let counted = git.outcome(root, ["rev-list", "--count", &range]).await;
        Ok(Some(Going {
            spec: format!("{tip}:{there}"),
            ahead: counted.stdout.parse().unwrap_or(0),
            tip,
            remote,
            to,
        }))
    }

    async fn push_landed(&self, one: &Landed, going: &Going) -> Result<(), Failed> {
        let pushing = std::iter::once("push").chain(PUSH_ALONE);
        let pushing = pushing.chain(["--", &going.remote, &going.spec]);
        let pushed = self.git.git_within(PUSHED_WITHIN, &one.root, pushing).await;
        if let Err(failed) = pushed {
            return Err(self
                .refusal(going.to.clone(), &failed, &one.remotes)
                .await?);
        }
        Ok(())
    }
}

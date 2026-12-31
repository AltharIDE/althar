//! Publishing a task's branches (`publish`, `publishOne`, packages/runtime/src/workflow/changes/changePublishing.ts): each of
//! its repositories pushed where its work goes, and its pull request opened there, or the one that follows its last merged or
//! closed (ADR-034).
//!
//! Only what the lead committed goes, by its commit's id, as a plain push: nothing is ever forced here. Cut short between the
//! push, the opening and the record, the same press finds the branch there and the pull request open from it, which its host
//! gives back rather than open a second.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_connectors::checks::access::SignedInBy;
use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{ForkedFrom, Product, Repository};
use althar_connectors::products::{info_of, product_info};
use althar_domain::ChangeTarget;
use althar_git::forks::{Fork, Named, Parent, base_branch, from_parent, work_remotes};
use althar_git::remotes::{Push, Which};
use althar_git::{GitFailed, Target};
use althar_kit::errors::{ErrorCode, OpenRefusal, PushRefusal, ShipRefusal};
use althar_record::Writing;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::push_failure::push_failure_of;
use althar_rt_place::code_hosts::recorded_remotes::{RemotesOf, refresh_remotes};
use althar_rt_place::connections::git_target;
use althar_rt_place::connections::{HostOf, PushCause, Resolved, State};
use althar_rt_read::standing::{IN_TARGET, LEFT_OUT, after_last, is_held_below, shipping};
use althar_rt_store::cards::off_scratch;
use althar_rt_store::plan_parameters::TaskEnd;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};

use super::holding::{Unheld, kept_open};
use super::next_branch::{Onto, no_change};
use super::opening::{Opened, Opening};
use super::pushed::{Pull, branch_repository_of};
use super::records::{Snapshot, same_path};
use super::shipping::{Sending, head_of};
use super::turns::Listening;
use crate::failed::{Failed, PushRefused, RefusedBy, SignInRefused};

/// What is published: a run's work on its task, or, `again`, only what came after its pull requests merged or closed.
#[derive(Clone, Copy)]
pub(super) struct Of<'a> {
    pub project_id: &'a str,
    pub task_id: &'a str,
    pub run_id: &'a str,
    pub again: bool,
    /// How it ends: in a draft, one ready for review, or its branch alone.
    pub end: TaskEnd,
    /// What a Ship sends, past what holds it: only that, each branch up to the commit it was admitted at.
    pub shipping: Option<Sending<'a>>,
    /// What a run's step sends.
    pub up_to: Option<UpTo<'a>>,
    /// Only these of its folders, where they are said: those a change moved onto a fresh branch.
    pub only: Option<&'a [String]>,
}

/// What a run's step sends, kept with its attempt (`plan_ending.rs`): each branch up to that commit, a folder that isn't among
/// them nothing.
#[derive(Clone, Copy)]
pub(super) struct UpTo<'a> {
    pub attempt: &'a str,
    pub heads: &'a [(String, String)],
    /// Said once a pull request of it opened.
    pub opened: &'a AtomicBool,
}

/// One of a task's repositories, with its worktree here.
#[derive(Clone)]
pub(super) struct Row {
    /// The task's title.
    pub title: String,
    pub name: String,
    pub slug: String,
    pub thread_id: String,
    pub folder_id: String,
    pub path: PathBuf,
    pub branch: String,
    /// The commit its branch was on as publishing it began, which all of it is read from and sent up to.
    pub head: String,
    /// The commit a Ship was admitted at, or a run's step first published, which is as far as it goes up.
    pub accepted: Option<String>,
    pub base_commit: Option<String>,
    pub base_ref: Option<String>,
    pub binding_id: String,
    branched: bool,
    remotes: Vec<String>,
    default_base: Option<String>,
    target: Option<ChangeTarget>,
    toward: Option<String>,
    held: bool,
    ready: bool,
}

impl Row {
    /// The commit it goes up to.
    pub fn end(&self) -> &str {
        self.accepted.as_deref().unwrap_or(&self.head)
    }
}

/// What a repository has after its last pull request, or in none yet.
#[derive(Clone)]
pub(super) struct After {
    pub folder_id: String,
    /// The last one, as last seen.
    pub change: Option<Snapshot>,
    pub head: String,
    pub shipped: String,
    pub moved: bool,
    pub commits: Vec<String>,
    /// When Althar last pushed to it, or opened it.
    pub opened_at: Option<String>,
}

/// What publishing did in a repository.
pub(super) enum Did {
    Opened(Box<Opened>),
    /// It ends on its branch, which was pushed.
    Pushed(String),
    /// It has no commit of its own to propose.
    Nothing,
    /// It is on no host Althar knows: its work stays on its branch.
    Branch,
    /// It ends on its branch while its pull request, by its name, stands open: nothing goes there.
    Kept(String),
}

pub(super) struct Published {
    pub repository: String,
    pub did: Did,
    /// What the lead left uncommitted, which went nowhere.
    pub left: Vec<String>,
}

/// One repository's turn: published, or its host isn't connected, which is said once the rest are done.
enum Went {
    Done(Did, Vec<String>),
    NotConnected(Failed),
}

/// Where a repository's work goes: from its own, `own`, into `repository`, which is another only for a fork's.
pub(super) struct Going {
    pub found: Resolved,
    pub repository: Repository,
    pub own: Repository,
    /// How its branch is pushed.
    pub to: Target,
    /// The branch it goes into.
    pub target: String,
}

impl Going {
    /// The fork the pull request comes from, where it does.
    pub fn from(&self) -> Option<&Repository> {
        let same = same_path(&self.repository.path, &self.own.path);
        (!same).then_some(&self.own)
    }
}

fn repositories_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Row>, ReadError> {
    rows(
        connection,
        "SELECT k.title, b.display_name AS name, b.slug, t.id AS thread_id, w.id AS folder_id, w.path, w.branch, w.base_commit, w.base_ref, b.id AS binding_id,
              w.branched_at IS NOT NULL AS branched, b.remote_fingerprints AS remotes, coalesce(w.toward, b.default_base_ref) AS default_base, b.change_target,
              w.toward, w.held_at IS NOT NULL AS held, w.state = 'ready' AS ready
            FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
            JOIN folders w ON w.task_id = k.id AND w.device_id = ?2 AND w.access = 'write'
            JOIN repository_bindings b ON b.id = w.binding_id
            WHERE k.id = ?1 ORDER BY b.created_at, b.rowid",
        [task_id, device_id],
        |row| {
            let remotes: String = row.get(11)?;
            let target: Option<String> = row.get(13)?;
            Ok(Row {
                title: row.get(0)?,
                name: row.get(1)?,
                slug: row.get(2)?,
                thread_id: row.get(3)?,
                folder_id: row.get(4)?,
                path: row.get::<_, String>(5)?.into(),
                branch: row.get(6)?,
                head: String::new(),
                accepted: None,
                base_commit: row.get(7)?,
                base_ref: row.get(8)?,
                binding_id: row.get(9)?,
                branched: row.get(10)?,
                remotes: serde_json::from_str(&remotes).unwrap_or_default(),
                default_base: row.get(12)?,
                target: target.and_then(|target| target.parse().ok()),
                toward: row.get(14)?,
                held: row.get(15)?,
                ready: row.get(16)?,
            })
        },
    )
}

fn held() -> Failed {
    let why = ShipRefusal::Held;
    ErrorCode::ShipRefused { why }.into()
}

/// The repository a host says another was forked from, as remotes are read against it.
fn parent_of(parent: &ForkedFrom) -> Parent {
    let named = |path: &[String], addresses: &Option<Vec<String>>| Named {
        path: path.to_vec(),
        addresses: addresses.clone().unwrap_or_default(),
    };
    Parent {
        named: named(&parent.path, &parent.addresses),
        source: (parent.source.as_ref()).map(|source| named(&source.path, &source.addresses)),
    }
}

/// A host's no to one repository of a task's several, on one line: which repository, what the host said, and the pull
/// requests the others have open already, so none is opened twice and none is taken for missing.
fn several_failed(repository: &str, failed: ConnectorFailed, done: &[Published]) -> Failed {
    let open: Vec<_> = (done.iter())
        .filter_map(|one| match &one.did {
            Did::Opened(opened) => {
                let (_, number) = opened.seen.called();
                Some(format!("{} {number}", opened.seen.repository().join("/")))
            }
            Did::Pushed(_) | Did::Nothing | Did::Branch | Did::Kept(_) => None,
        })
        .collect();
    let others = match open.len() {
        0 => String::new(),
        1 => format!("; {} is open", open[0]),
        _ => format!("; {} are open", open.join(", ")),
    };
    let message = format!("in {repository}: {}{others}", failed.message);
    // The upload limit isn't said here: nothing publishing sends is one.
    ConnectorFailed {
        message,
        upload_limit: None,
        ..failed
    }
    .into()
}

impl Listening {
    /// What each of the task's repositories here has after its last pull request merged or closed, or in none yet: read
    /// afresh. One git can't read fails it, as what it has is not nothing.
    pub(super) async fn unshipped_of(&self, task_id: &str) -> Result<Vec<After>, Failed> {
        let task = task_id.to_owned();
        let shipping = self
            .queries
            .read(Lane::Interactive, move |connection, reading| {
                shipping(connection, reading, &task)
            });
        let mut found = Vec::new();
        for one in shipping.await? {
            if !one.path.exists() {
                continue;
            }
            let Some(after) = after_last(&self.git, &one).await? else {
                continue;
            };
            let (task, folder) = (task_id.to_owned(), one.folder_id.clone());
            let last = self.read(move |connection| {
                let last: Option<(String, String, Option<String>)> = first(
                    connection,
                    "SELECT l.id, l.snapshot, coalesce((SELECT max(o.observed_at) FROM observations o WHERE o.subject_type = 'external_link'
                AND o.subject_id = l.id AND o.kind = 'pushed'), l.created_at) AS opened_at
            FROM repository_changes c JOIN external_links l ON l.task_id = ?1 AND l.kind = 'change' AND l.url = c.pull_request_url
            WHERE c.id = (SELECT id FROM repository_changes WHERE folder_id = ?2
              AND pull_request_url IS NOT NULL ORDER BY created_at DESC, rowid DESC LIMIT 1)",
                    [&task, &folder],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
                let last = last.map(|(id, snapshot, at)| Ok((Snapshot::read(&id, &snapshot)?, at)));
                last.transpose()
            });
            let (change, opened_at) = match last.await? {
                Some((change, at)) => (Some(change), at),
                None => (None, None),
            };
            found.push(After {
                folder_id: one.folder_id,
                change,
                head: after.head,
                shipped: after.shipped,
                moved: after.moved,
                commits: after.commits,
                opened_at,
            });
        }
        Ok(found)
    }

    /// Publishes the task's repositories, each on its own: one whose host isn't connected is said once the rest are done, for
    /// the person to connect and try again.
    pub(super) async fn publish(&self, of: Of<'_>) -> Result<Vec<Published>, Failed> {
        let (instance, task_id) = (&self.instance, of.task_id);
        let device_id = instance.device_id.as_str();
        // Its repositories' remotes as their clones have them now: one added since the repository was, too.
        refresh_remotes(
            &self.git,
            &self.ledger,
            device_id,
            RemotesOf::Task(task_id.to_owned()),
        )
        .await;
        // What the person's turns committed since the run ended waits for Ship, though Althar stopped before their end said so.
        let mut unheld = match of.shipping {
            None => self.hold_before_push(task_id).await?,
            Some(_) => Unheld::default(),
        };
        let (task, device) = (task_id.to_owned(), device_id.to_owned());
        let project = of.project_id.to_owned();
        let read = self.read(move |connection| {
            let bound: Option<i64> = first(
                connection,
                "SELECT count(*) AS n FROM repository_bindings WHERE project_id = ?1 AND detached_at IS NULL",
                [project],
                |row| row.get(0),
            )?;
            let bound = bound.unwrap_or_default();
            Ok((repositories_of(connection, &device, &task)?, bound))
        });
        let (mut repositories, bound) = read.await?;
        if repositories.is_empty() {
            return Err(ActError::not_found("task", task_id).into());
        }
        // One whose folder was switched to another change's branch is where that one is: it has nothing to send of its own.
        repositories.retain(|row| row.ready);
        if repositories.is_empty() {
            return Err(no_change(OpenRefusal::Nothing, Vec::new()));
        }
        // Held for Ship, a worktree goes up only with Ship, after its review: nothing else publishes past the person's commits. A
        // change stacked on one held is held too, where it carries what waits there.
        for row in repositories.iter().filter(|_| of.shipping.is_none()) {
            unheld.of(&row.folder_id)?;
            if row.held || self.held_below(task_id, row).await? {
                return Err(held());
            }
        }
        // Its next pull request goes only where the last one merged or closed with commits after it; the rest stand as they are.
        let mut after = Vec::new();
        if of.again {
            after = self.unshipped_of(task_id).await?;
            if after.is_empty() {
                return Err(no_change(OpenRefusal::Nothing, Vec::new()));
            }
        }
        // Nor does a first one take what the person left out of the task before it had any.
        let mut nothing = Vec::new();
        for row in repositories.iter().filter(|row| !of.again && row.branched) {
            if self.has_left_out(row).await? {
                if after.is_empty() {
                    after = self.unshipped_of(task_id).await?;
                    after.retain(|one| one.head != one.shipped);
                }
                if !after.iter().any(|one| one.folder_id == row.folder_id) {
                    nothing.push(row.folder_id.clone());
                }
            }
        }
        let (several, of_several) = (repositories.len() > 1, bound > 1);
        let mut done: Vec<Published> = Vec::new();
        let mut unconnected = None;
        for row in repositories {
            if of.only.is_some_and(|only| !only.contains(&row.folder_id)) {
                continue;
            }
            let next = after.iter().find(|one| one.folder_id == row.folder_id);
            if of.again && next.is_none() {
                continue;
            }
            // A Ship sends only what it was admitted for; and what goes to a pull request that is open went there already.
            if let Some(sending) = of.shipping
                && (sending.head_of(&row.folder_id).is_none()
                    || self.goes_to_open(task_id, &row).await?)
            {
                continue;
            }
            let repository = row.name.clone();
            if nothing.contains(&row.folder_id) {
                let (did, left) = (Did::Nothing, Vec::new());
                done.push(Published {
                    repository,
                    did,
                    left,
                });
                continue;
            }
            let one = self.publish_one(of, row, (several, of_several), next);
            match Box::pin(one).await {
                Ok(Went::Done(did, left)) => {
                    if let (Did::Opened(_), Some(up_to)) = (&did, of.up_to) {
                        up_to.opened.store(true, Ordering::Relaxed);
                    }
                    done.push(Published {
                        repository,
                        did,
                        left,
                    });
                }
                Ok(Went::NotConnected(why)) => {
                    unconnected.get_or_insert(why);
                }
                // A host's no to one of several, after others opened theirs: which repository it was, and where the rest are.
                Err(Failed::Host(failed)) if several => {
                    return Err(several_failed(&repository, failed, &done));
                }
                Err(error) => return Err(error),
            }
        }
        if let Some(unconnected) = unconnected {
            return Err(unconnected);
        }
        // A chat on Scratch with a pull request now moves to the board.
        if !done.is_empty() {
            let (instance, task) = (instance.clone(), task_id.to_owned());
            let moving = move |writing: &Writing<'_>| off_scratch(writing, &instance, &task);
            self.ledger.write(None, moving).await?;
        }
        Ok(done)
    }

    /// Whether a repository's work goes to a pull request open from its branch.
    async fn goes_to_open(&self, task_id: &str, row: &Row) -> Result<bool, Failed> {
        let of = [&task_id.to_owned(), &row.folder_id, &row.branch].map(String::clone);
        let open = self.read(move |connection| {
            first(
                connection,
                "SELECT l.listening FROM repository_changes c
            JOIN external_links l ON l.task_id = ?1 AND l.kind = 'change' AND l.url = c.pull_request_url
            WHERE c.folder_id = ?2 AND c.branch = ?3 AND l.state = 'open'
            ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1",
                of,
                |row| row.get(0),
            )
        });
        Ok(open.await?.unwrap_or_default())
    }

    /// Whether a worktree's branch has commits the person left out.
    async fn has_left_out(&self, row: &Row) -> Result<bool, Failed> {
        let (git, path) = (&self.git, row.path.as_path());
        let name = format!("{LEFT_OUT}{}", row.folder_id);
        let kept = ["for-each-ref", "--format=%(objectname)", &name];
        let left = git.git(path, kept).await?;
        Ok(!left.is_empty() && git.on_head(path, &left).await)
    }

    async fn held_below(&self, task_id: &str, row: &Row) -> Result<bool, ReadError> {
        let (task, folder, path) = (task_id.to_owned(), row.folder_id.clone(), row.path.clone());
        let read = self
            .queries
            .read_afresh(Lane::Interactive, move |connection, reading| {
                is_held_below(connection, reading, &task, (&folder, &path))
            });
        read.await
    }

    /// Publishes one of the task's repositories: pushes its branch, and opens or adopts its pull request. With `next`, its next
    /// one, after its last merged or closed: on a new branch, described from what came since.
    async fn publish_one(
        &self,
        of: Of<'_>,
        mut row: Row,
        (several, of_several): (bool, bool),
        next: Option<&After>,
    ) -> Result<Went, Failed> {
        let git = &self.git;
        // A plain task's worktree with no branch yet holds nothing of its own: there is no branch to push (DEV-96).
        if !row.branched {
            return Ok(Went::Done(Did::Nothing, Vec::new()));
        }
        // In the middle of a step of git's, its head is neither what the lead had nor what it is making.
        let pinned = (of.shipping).and_then(|sending| sending.head_of(&row.folder_id));
        if pinned.is_none() {
            if self.midway_of(&row.path).await?.is_some() {
                return Err(no_change(OpenRefusal::Working, Vec::new()));
            }
            self.on_its_branch(&row.path, &row.branch).await?;
        }
        // One commit for all of it, read by the branch's name: its folder switched to another, or committed in, as it goes sends
        // nothing of that.
        let branch = format!("refs/heads/{}", row.branch);
        row.head = git.commit_of(&row.path, &branch).await?;
        let up_to = pinned.or(of
            .up_to
            .and_then(|up_to| head_of(up_to.heads, &row.folder_id)));
        if of.up_to.is_some() && up_to.is_none() {
            return Ok(Went::Done(Did::Nothing, Vec::new()));
        }
        if let Some(pinned) = up_to {
            row.accepted = Some(self.accepted(&row.path, &row.branch, pinned).await?);
        }
        let named = git.named_remotes(&row.path, Which::Fetch).await;
        let named = named.unwrap_or_default();
        // A fork's branch goes to the fork, whatever else its clone's remotes name, unless the project sends it to the repository
        // it was forked from; its pull request, where the project says.
        let remotes = match git.forks().fork_of(&named) {
            None => work_remotes(&named, &row.remotes),
            Some(fork) => vec![fork.fork.url],
        };
        // A connection there that needs signing in again, made with gh's or glab's sign-in, takes the tool's again where it can:
        // publishing, and trying again after it couldn't, need no more of the person than that.
        let how = HostOf { from_cli: true };
        let Some(found) = self.connections.host_of(&remotes, how).await? else {
            return self.on_no_host(&remotes, of_several).await;
        };
        let forked = found.host.repository(&found.path).await?;
        // What the host says of it now, whether it is a fork and of what, is kept, and goes for where its work goes from now: only
        // where that host is origin's, reached through its address, as another remote's (a mirror's at the same path) says
        // nothing of origin.
        let origin = named.iter().find(|remote| remote.name == "origin");
        if let Some(origin) = origin.filter(|origin| origin.url == found.remote) {
            let parent = forked.parent.as_ref();
            let parent = parent.map(|parent| parent.as_ref().map(parent_of));
            let scm = found.host.hosting().scm;
            git.forks()
                .tell_of(&origin.url, &forked.path, parent, self.now(), scm);
        }
        let fork = git.forks().fork_of(&named);
        let names: Vec<_> = named.iter().map(|remote| remote.name.as_str()).collect();
        // A pull request already open from the branch stays where it is, its commits going where its branch is, whatever the
        // project says now: switching where a fork's work goes moves only its next ones (ADR-085).
        let standing = match next {
            None => self.open_from(of.task_id, &row).await?,
            Some(_) => None,
        };
        // Ending with its branch while its pull request stands open (a change stepped back to prototyping): pushing the branch
        // would send its work to that pull request, so nothing goes up; the work waits on its branch here until it ends in one
        // again.
        if of.end == TaskEnd::None
            && let Some(standing) = standing.as_ref().filter(|standing| standing.is_open())
        {
            let task = of.task_id.to_owned();
            let kept = self.read(move |connection| kept_open(connection, &task));
            if kept.await? {
                return Ok(Went::Done(Did::Kept(standing.name()), Vec::new()));
            }
        }
        let going = self.going_to(&row, (found, forked), (fork.as_ref(), &names), standing);
        let going = going.await?;
        // Never onto a default branch, wherever the branch goes (ADR-071): a task's branch is its own.
        if row.branch == going.own.default_branch
            || (going.from().is_none() && row.branch == going.target)
        {
            let remote = format!("{}/{}", going.own.path.join("/"), row.branch);
            return Err(PushRefused::unsent(PushRefusal::Protected, remote).into());
        }
        // Attached to an open pull request it didn't open, its branch goes there, and nothing else opens (ADR-052).
        if next.is_none()
            && let Some(attached) = self.attached_of(of.task_id, &row.folder_id).await?
        {
            let left = self.left_by_lead(of.task_id, &row).await?;
            let opened = self.publish_attached(of, &row, attached, going).await?;
            return Ok(Went::Done(Did::Opened(Box::new(opened)), left));
        }
        // Where the pull request opens, which for one from a fork into the repository it came from isn't the fork's.
        let into = match going.from() {
            None => going.to.clone(),
            Some(_) => git_target(going.found.host.push_target(&going.repository).await?),
        };
        // The next pull request describes only what goes.
        let mut next = next.cloned();
        if let Some(next) = &mut next {
            let mut commits = Vec::new();
            for commit in std::mem::take(&mut next.commits) {
                if git.is_under(&row.path, &commit, row.end()).await {
                    commits.push(commit);
                }
            }
            next.commits = commits;
        }
        let next = next.as_ref();
        // Its next pull request goes on a branch of its own, the merged or closed one left as it is.
        if let Some(next) = next {
            let onto = Onto {
                push: &going.to,
                base: &into,
                target: &going.target,
            };
            self.rebranch(&of, &mut row, next, onto).await?;
        }
        // Althar pushes what the lead committed, never what it left lying in the worktree.
        let left = self.left_by_lead(of.task_id, &row).await?;
        let end = row.end().to_owned();
        if !self.has_its_own(&row, &going, &into, &end).await? {
            return Ok(Went::Done(Did::Nothing, left));
        }
        let head = self.send(of.task_id, &row, &going, &end).await?;
        self.lead.host_moved(of.project_id);
        if of.end == TaskEnd::None {
            return Ok(Went::Done(Did::Pushed(row.branch), left));
        }
        let opening = Opening {
            going: &going,
            next,
            head: &head,
            end: &end,
            several,
        };
        let opened = self.open(of, &row, opening).await?;
        Ok(Went::Done(Did::Opened(Box::new(opened)), left))
    }

    /// A repository on no host Althar is signed in to. In a project of several, one on no host it knows ends on its branch. A
    /// project of one needs its host, which may be one Althar can't tell by its address until it's connected; so does one on a
    /// host it knows but isn't connected to.
    async fn on_no_host(&self, remotes: &[String], of_several: bool) -> Result<Went, Failed> {
        let mut known: Option<Product> = None;
        let mut lost: Option<Product> = None;
        for remote in remotes {
            // Where it can't be read, nothing is known of it, and it isn't connected.
            let Ok(Some(place)) = self.connections.place_of(remote).await else {
                continue;
            };
            known = known.or(place.code.map(|code| code.product));
            let signed_out = place
                .connection
                .filter(|one| one.state == State::ReauthRequired);
            let product = signed_out.and_then(|one| product_info(&one.product));
            lost = lost.or(product.map(|info| info.product));
        }
        if known.is_none() && of_several {
            return Ok(Went::Done(Did::Branch, Vec::new()));
        }
        // Connected there, but the sign-in stopped working (or the keychain lost it): that is signing in again, not connecting.
        if let Some(lost) = lost {
            let why = "The sign-in needs signing in again";
            return Err(ConnectorFailed::new(lost, Reason::Unauthorized, why).into());
        }
        let service = info_of(known.unwrap_or(Product::GitHub)).name;
        let service = Some(service.to_owned());
        Ok(Went::NotConnected(
            ErrorCode::NotConnected { service }.into(),
        ))
    }

    /// Where a repository's work goes: its branch to its own, or, where the project sends its branches there and its host says
    /// the person can push there, to the one it was forked from; its pull request into either, as the project says. One
    /// `standing` open from the branch has both as they are.
    async fn going_to(
        &self,
        row: &Row,
        (found, forked): (Resolved, Repository),
        (fork, remotes): (Option<&Fork>, &[&str]),
        standing: Option<Snapshot>,
    ) -> Result<Going, Failed> {
        let upwards = |target| {
            matches!(
                target,
                ChangeTarget::Upstream | ChangeTarget::UpstreamBranch
            )
        };
        let upstream = match fork.filter(|_| row.target.is_some_and(upwards)) {
            None => None,
            Some(fork) => Some(found.host.repository(&fork.upstream.path).await?),
        };
        let branches_there = row.target == Some(ChangeTarget::UpstreamBranch);
        let mut own = upstream
            .clone()
            .filter(|upstream| branches_there && upstream.can_push)
            .unwrap_or_else(|| forked.clone());
        // The repository as its host names it, not as the remote spells it: Bitbucket Data Center's has `scm/` in front.
        let mut repository = upstream.unwrap_or(forked);
        if let Some(standing) = standing {
            let (host, at) = (found.host.as_ref(), standing.repository());
            if !same_path(&at, &repository.path) {
                repository = host.repository(&at).await?;
            }
            let pull = Pull {
                number: standing.number(),
                source: standing.source_or(&row.branch).to_owned(),
                head: standing.head(),
            };
            own = branch_repository_of(&self.git, host, &repository, &row.path, &pull).await?;
        }
        let to = git_target(found.host.push_target(&own).await?);
        // The branch it works toward (ADR-093), else the branch it started from, on the repository it opens on; into the one a
        // fork came from, from a task made before it was chosen, that repository's default.
        let base = row.base_ref.as_deref();
        let parents = fork.filter(|fork| same_path(&repository.path, &fork.upstream.path));
        let target = match (&row.toward, parents) {
            (Some(toward), _) => toward.clone(),
            (None, Some(fork)) => from_parent(base, fork)
                .unwrap_or(&repository.default_branch)
                .to_owned(),
            (None, None) => {
                let here = match base {
                    Some(base) => self.git.branch_exists(&row.path, base).await,
                    None => false,
                };
                let started = base_branch(base.unwrap_or_default(), here, remotes);
                let default = row.default_base.as_deref().unwrap_or_default();
                let mut named = [started, default].into_iter();
                let named = named.find(|branch| !branch.is_empty());
                named.unwrap_or(&repository.default_branch).to_owned()
            }
        };
        Ok(Going {
            found,
            repository,
            own,
            to,
            target,
        })
    }

    /// Whether a branch has anything of its own to propose: not where it isn't ahead of where it started, nor where it is wholly
    /// in the branch it goes into already (a branch that took main in without a commit of its own is behind it, not ahead of it).
    /// In this computer's own copy of that branch, or as the repository the pull request would open on has it now, fetched: the
    /// own copy may be behind what the lead took in, and the host refuses a pull request with no commits of its own (DEV-328).
    /// Where it can't be fetched, as this repository's remote was last fetched, only where that repository is the one it opens
    /// on.
    async fn has_its_own(
        &self,
        row: &Row,
        going: &Going,
        into: &Target,
        head: &str,
    ) -> Result<bool, Failed> {
        let (git, path, target) = (&self.git, row.path.as_path(), going.target.as_str());
        let base = row.base_commit.as_ref().or(row.base_ref.as_ref());
        let base = base.unwrap_or(&going.own.default_branch);
        if git.commits_ahead(path, base, head).await? == 0 {
            return Ok(false);
        }
        let in_target = async {
            let here = format!("refs/heads/{target}");
            if git.is_under(path, head, &here).await {
                return true;
            }
            let kept = format!("refs/althar/base/{target}");
            match git.fetch_into(path, into, target, &kept).await {
                Some(tip) => git.is_under(path, head, &tip).await,
                None => {
                    going.from().is_none() && git.in_branch_or_its_remote(path, head, target).await
                }
            }
        };
        if !in_target.await {
            return Ok(true);
        }
        // Kept by branch, so Done reads this head as having nothing to merge; a commit after it has.
        let kept = format!("{IN_TARGET}{}", row.branch);
        git.outcome(path, ["update-ref", &kept, head]).await;
        Ok(false)
    }

    /// Pushes a branch up to `end`, credited: what went.
    async fn send(
        &self,
        task_id: &str,
        row: &Row,
        going: &Going,
        end: &str,
    ) -> Result<String, Failed> {
        let (git, path) = (&self.git, row.path.as_path());
        let folder = row.folder_id.clone();
        let sent = self.read(move |connection| {
            let sent: Option<Option<String>> = first(
                connection,
                "SELECT head_commit AS head FROM repository_changes WHERE folder_id = ?1 ORDER BY updated_at DESC LIMIT 1",
                [folder],
                |row| row.get(0),
            )?;
            Ok(sent.flatten())
        });
        let sent = sent.await?;
        let tip = git.remote_tip(path, &going.to, &row.branch).await;
        let known = [row.base_commit.as_deref(), sent.as_deref(), tip.as_deref()];
        let credited = self
            .credited(task_id, path, &row.branch, end, &known)
            .await?;
        let push = Push {
            commit: Some(&credited.head),
            onto: None,
            lease: None,
        };
        if let Err(failed) = git.push_to(path, &going.to, &row.branch, push).await {
            return Err(self.refused_with(going, &row.branch, failed).await);
        }
        credited.settle().await;
        Ok(credited.head)
    }

    /// A push with a connection's sign-in that the host refused: where git says the sign-in wasn't taken, or was but may not
    /// write there, said as whose sign-in it was, for which repository, so the card says what puts it right, never git's own
    /// line (kept for Details). Any other failure stands as git's.
    async fn refused_with(&self, going: &Going, branch: &str, failed: GitFailed) -> Failed {
        let why = match push_failure_of(&failed) {
            Some((why @ (PushRefusal::Forbidden | PushRefusal::Denied), _)) => why,
            _ => return failed.into(),
        };
        let connection_id = going.found.connection_id.as_str();
        let all = self.connections.list().await.unwrap_or_default();
        let info = all.into_iter().find(|one| one.id == connection_id);
        // Asked again, for this repository alone: whether the host says it was the account's role or the sign-in.
        let cause = match why {
            PushRefusal::Forbidden => {
                (self.connections.push_cause(connection_id, &going.own.path)).await
            }
            _ => None,
        };
        let path = going.own.path.join("/");
        let host = info.as_ref().map(|info| info.name.clone());
        let mut refused = PushRefused::of(format!("{path}/{branch}"), &failed, host);
        refused.sign_in = info.map(|info| SignInRefused {
            account: info.login,
            app: info.auth == SignedInBy::DeviceFlow,
            product: going.found.host.product(),
            repository: path,
            cause: cause.map(|cause| match cause {
                PushCause::Role => RefusedBy::Role,
                PushCause::Token => RefusedBy::Token,
            }),
        });
        refused.into()
    }
}

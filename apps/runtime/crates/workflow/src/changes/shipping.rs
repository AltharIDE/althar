//! What Ship sends of a task's branches, past what holds them (`shipToOpen`, `releaseHolds`, `waitingChanges`,
//! `onlyBaseWaitsOf`, `sendBaseOnly`, packages/runtime/src/workflow/changes/shipping.ts; `outOfQueue`, changeHost.ts): what
//! waits, and that much of it sent, each branch up to the commit its Ship was admitted at, never its head as it is by then.
//! One sent already by an earlier try is found there, and sent no more.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use althar_connectors::model::ChangeState;
use althar_domain::AggregateType;
use althar_kit::errors::{ChangedSinceSeenWhat, ErrorCode, PushRefusal, ShipRefusal};
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};

use super::ahead::Standing;
use super::guarded::nothing_went_up;
use super::heard::{line, show, thread_of};
use super::holding::Holdable;
use super::pushed::sent_to;
use super::records::{Link, Snapshot, links_of, seen_of};
use super::ship::kept::Claim;
use super::turns::Listening;
use crate::conflicts::base_only::only_base;
use crate::failed::{Failed, PushRefused};

/// The commit each of a task's worktrees is shipped at, by folder, in their order: none for one that isn't.
pub(crate) type Heads = Vec<(String, String)>;

pub(crate) fn head_of<'a>(heads: &'a [(String, String)], folder_id: &str) -> Option<&'a str> {
    let its = heads.iter().find(|(folder, _)| folder == folder_id);
    its.map(|(_, head)| head.as_str())
}

/// What went to one of a task's pull requests.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Went {
    /// The pull request, as the person knows it.
    pub to: String,
    pub count: u64,
    pub url: String,
    /// The change it is of, by its folder's name.
    pub change: Option<String>,
}

impl Went {
    pub fn json(&self) -> Json {
        fields! {
            "where" => self.to.as_str(),
            "count" => self.count as i64,
            "url" => self.url.as_str(),
            "change" => self.change.clone(),
        }
    }
}

/// So many commits, in words.
pub(crate) fn commits_word(count: u64) -> String {
    match count {
        1 => "1 commit".to_owned(),
        count => format!("{count} commits"),
    }
}

/// What of a task's Ship sends.
#[derive(Clone, Copy)]
pub(crate) struct Sending<'a> {
    /// The folders of the change shipped, where it is one of several.
    pub only: Option<&'a [String]>,
    pub heads: &'a [(String, String)],
}

impl<'a> Sending<'a> {
    /// The commit a folder goes up to; none where it isn't shipped.
    pub fn head_of(&self, folder_id: &str) -> Option<&'a str> {
        let shipped = self
            .only
            .is_none_or(|only| only.iter().any(|one| one == folder_id));
        head_of(self.heads, folder_id).filter(|_| shipped)
    }
}

/// An open pull request Althar follows, and the folder its commits come from.
pub(super) struct Open {
    link: Link,
    pub(super) seen: Snapshot,
    pub(super) folder: althar_rt_read::standing::Folder,
    /// The commit Althar last pushed there.
    sent: Option<String>,
}

fn refused(why: ShipRefusal) -> Failed {
    ErrorCode::ShipRefused { why }.into()
}

/// Each of a task's links to its pull requests, those at the bottom of a stack first: each goes up before what is stacked on it.
fn bottom_up(connection: &Connection, task_id: &str) -> Result<Vec<Link>, ReadError> {
    let changes: Vec<Row> = rows(
        connection,
        "SELECT w.id, c.pull_request_url AS url, w.binding_id, w.branch, w.toward FROM repository_changes c
            JOIN folders w ON w.id = c.folder_id WHERE w.task_id = ?1 AND c.pull_request_url IS NOT NULL",
        [task_id],
        |row| {
            Ok(Row {
                id: row.get(0)?,
                name: row.get(1)?,
                binding_id: row.get(2)?,
                branch: row.get(3)?,
                toward: row.get(4)?,
                held: false,
            })
        },
    )?;
    let mut links = links_of(connection, task_id)?;
    links.sort_by_cached_key(|link| {
        let url = link.seen().map(|seen| seen.url().to_owned());
        let url = url.unwrap_or_default();
        let its = changes.iter().find(|one| one.name.as_ref() == Some(&url));
        its.map_or(0, |its| beneath(&changes, its).len())
    });
    Ok(links)
}

/// A change, by its folder, as its stack is read.
struct Row {
    id: String,
    /// Its name; or its pull request's address, where changes are read by those.
    name: Option<String>,
    binding_id: String,
    branch: String,
    toward: Option<String>,
    held: bool,
}

/// The changes one is stacked on, the nearest first: the one whose branch it works toward, and so on. One in a ring is counted
/// once more, as it is come back to, and no further.
fn beneath<'a>(changes: &'a [Row], of: &'a Row) -> Vec<&'a Row> {
    let (mut under, mut seen, mut at) = (Vec::new(), HashSet::new(), of);
    while let Some(toward) = &at.toward {
        if !seen.insert(at.id.as_str()) {
            break;
        }
        let its = |one: &&Row| one.binding_id == at.binding_id && one.branch == *toward;
        let Some(next) = changes.iter().find(its) else {
            break;
        };
        under.push(next);
        at = next;
    }
    under
}

/// A folder whose last change's pull request is open, but not followed any more, nor another it has: where it is, that pull
/// request as it was last heard, and the commit Althar last pushed there. None where it was moved onto a fresh branch since,
/// as one that works toward another branch is: it has left that one, and its next opens.
fn let_go_of(
    connection: &Connection,
    task_id: &str,
    folder_id: &str,
) -> Result<Option<(PathBuf, Snapshot, Option<String>)>, ReadError> {
    let its: Option<(String, String, String)> = first(
        connection,
        "SELECT w.path, w.project_id, c.pull_request_url, l.listening = 1 OR EXISTS (
            SELECT 1 FROM repository_changes o JOIN external_links f ON f.task_id = w.task_id AND f.kind = 'change'
              AND f.url = o.pull_request_url WHERE o.folder_id = w.id AND f.listening = 1 AND f.state = 'open') AS followed
          FROM folders w JOIN repository_changes c ON c.folder_id = w.id
          JOIN external_links l ON l.task_id = w.task_id AND l.kind = 'change' AND l.url = c.pull_request_url
          WHERE w.id = ?1 AND w.task_id = ?2 AND c.branch = w.branch ORDER BY c.created_at DESC, c.rowid DESC LIMIT 1",
        [folder_id, task_id],
        |row| {
            let followed: bool = row.get(3)?;
            Ok((!followed).then_some((row.get(0)?, row.get(1)?, row.get(2)?)))
        },
    )?
    .flatten();
    let Some((path, project, url)) = its else {
        return Ok(None);
    };
    let mut seen = seen_of(connection, task_id)?;
    seen.retain(|seen| seen.is_open() && seen.url() == url);
    let sent = sent_to(connection, &project, &url)?;
    Ok(seen.pop().map(|seen| (path.into(), seen, sent)))
}

/// A folder let go of, or held on.
struct Hold {
    id: String,
    project_id: String,
    path: PathBuf,
    held: bool,
}

impl Listening {
    /// The task's open pull requests Althar follows, the bottom of a stack first, each with its folder here.
    pub(super) async fn open_here(&self, task_id: &str) -> Result<Vec<Open>, Failed> {
        let task = task_id.to_owned();
        let links = self.read(move |connection| {
            let links = bottom_up(connection, &task)?.into_iter();
            let links = links.filter(|link| link.listening).map(|link| {
                let seen = link.seen()?;
                let sent = sent_to(connection, &link.project_id, seen.url())?;
                Ok((link, seen, sent))
            });
            links.collect::<Result<Vec<_>, ReadError>>()
        });
        let mut open = Vec::new();
        for (link, seen, sent) in links.await? {
            if !seen.is_open() {
                continue;
            }
            let folder = self.worktree_of(task_id, seen.url()).await?;
            if let Some(folder) = folder.filter(|folder| folder.path.exists()) {
                open.push(Open {
                    link,
                    seen,
                    folder,
                    sent,
                });
            }
        }
        Ok(open)
    }

    pub(super) async fn standing_of(&self, open: &Open) -> Result<(String, Standing), Failed> {
        let known = [open.sent.as_deref(), open.seen.head_sha()];
        let ahead = self.ahead_of(&open.folder.path, None, &known).await?;
        Ok((ahead.head, ahead.standing))
    }

    /// How many commits wait on the branches of the task's open pull requests, of those at `urls` where given.
    pub(super) async fn waits_on_open(
        &self,
        task_id: &str,
        urls: Option<&[String]>,
    ) -> Result<u64, Failed> {
        let mut waits = 0;
        for open in self.open_here(task_id).await? {
            if urls.is_some_and(|urls| !urls.iter().any(|url| url == open.seen.url())) {
                continue;
            }
            if let Standing::Ahead { count, .. } = self.standing_of(&open).await?.1 {
                waits += count;
            }
        }
        Ok(waits)
    }

    /// Whether commits wait here for the pull requests at `urls`, or for Ship in the folders they come from.
    pub(super) async fn waits_there(
        &self,
        task_id: &str,
        urls: &[String],
        folders: &[String],
    ) -> Result<bool, Failed> {
        if self.waits_on_open(task_id, Some(urls)).await? > 0 {
            return Ok(true);
        }
        let held = self.held_of(task_id).await?;
        Ok(held.iter().any(|held| folders.contains(held)))
    }

    /// The task's folders here held for Ship.
    pub(super) async fn held_of(&self, task_id: &str) -> Result<Vec<String>, ReadError> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| {
            let held = "SELECT id FROM folders WHERE task_id = ?1 AND device_id = ?2 AND held_at IS NOT NULL";
            rows(connection, held, [task, device], |row| row.get(0))
        });
        read.await
    }

    /// The commit accepted for a Ship as it is on its branch now: it, or what crediting made of it, and nothing else.
    pub(super) async fn accepted(
        &self,
        path: &Path,
        branch: &str,
        pinned: &str,
    ) -> Result<String, Failed> {
        let on = format!("refs/heads/{branch}");
        self.accepted_on(path, &on, pinned).await
    }

    /// The same of what its folder has checked out.
    pub(super) async fn still_on(&self, path: &Path, pinned: &str) -> Result<String, Failed> {
        self.accepted_on(path, "HEAD", pinned).await
    }

    async fn accepted_on(&self, path: &Path, on: &str, pinned: &str) -> Result<String, Failed> {
        for head in self.memory.as_credited(pinned).await.into_iter().rev() {
            if self.git.is_under(path, &head, on).await {
                return Ok(head);
            }
        }
        let what = Some(ChangedSinceSeenWhat::Branch);
        Err(ErrorCode::ChangedSinceSeen { what }.into())
    }

    /// Sends the task's open pull requests what waits for them, each its branch up to the commit shipped, past the hold: what
    /// went where. Where one can't take what was shipped, nothing goes up and it says why.
    pub(super) async fn ship_to_open(
        &self,
        task_id: &str,
        sending: Sending<'_>,
    ) -> Result<Vec<Went>, Failed> {
        self.all_followed(task_id, sending).await?;
        let (git, mut goes, mut went) = (&self.git, Vec::new(), Vec::new());
        for open in self.open_here(task_id).await? {
            let Some(pinned) = sending.head_of(&open.folder.id) else {
                continue;
            };
            let path = open.folder.path.as_path();
            let from = match self.standing_of(&open).await?.1 {
                Standing::Ahead { from, .. } => from,
                standing => {
                    // On it already, by an earlier try or from elsewhere, whatever its branch here has become since.
                    let there = [open.sent.as_deref(), open.seen.head_sha()];
                    if self.is_there(path, pinned, &there).await {
                        continue;
                    }
                    let name = open.seen.name();
                    let why = match standing {
                        Standing::Rewritten => format!(
                            "Nothing went up: {name} has commits this branch no longer does, as after an amend or a rebase. Have the lead bring them in, then ship again."
                        ),
                        _ => format!(
                            "Nothing went up: Althar can’t tell what {name} has. Bring its commits in here, then ship again."
                        ),
                    };
                    return Err(Failed::Refused(why.into()));
                }
            };
            let head = self.accepted(path, &open.folder.branch, pinned).await?;
            // Sent already, by an earlier try or from elsewhere: a retry never replaces it with a later head here.
            if git.is_under(path, &head, &from).await {
                continue;
            }
            if !git.is_under(path, &from, &head).await {
                let what = Some(ChangedSinceSeenWhat::Branch);
                return Err(ErrorCode::ChangedSinceSeen { what }.into());
            }
            let count = git.count_between(path, &from, &head).await?;
            if count > 0 {
                goes.push((open, head, count));
            }
        }
        // Asked of each before anything goes up.
        for (open, ..) in goes.iter().filter(|(open, ..)| open.seen.is("attached")) {
            let of = self.pushing_to(task_id, Some(open.seen.url())).await?;
            self.not_onto_theirs(task_id, &of).await?;
        }
        for (open, head, count) in goes {
            self.push_shipped(task_id, &head, open.seen.url()).await?;
            let folder = open.folder.id.clone();
            let name = self.read(move |connection| {
                let name = "SELECT name FROM folders WHERE id = ?1";
                let name: Option<Option<String>> =
                    first(connection, name, [folder], |row| row.get(0))?;
                Ok(name.flatten())
            });
            went.push(Went {
                to: open.seen.name(),
                count,
                url: open.seen.url().to_owned(),
                change: name.await?,
            });
        }
        Ok(went)
    }

    /// Whether a pull request has the commit shipped, or what crediting made of it: `there`, what is known to be on it.
    async fn is_there(&self, path: &Path, pinned: &str, there: &[Option<&str>]) -> bool {
        for head in self.memory.as_credited(pinned).await {
            for on in there.iter().flatten() {
                if self.git.is_under(path, &head, on).await {
                    return true;
                }
            }
        }
        false
    }

    /// Refuses a Ship of work whose pull request is open but not followed any more: nothing of it would go anywhere.
    async fn all_followed(&self, task_id: &str, sending: Sending<'_>) -> Result<(), Failed> {
        for (folder, _) in sending.heads {
            let Some(pinned) = sending.head_of(folder) else {
                continue;
            };
            let (task, folder) = (task_id.to_owned(), folder.clone());
            let read = self.read(move |connection| let_go_of(connection, &task, &folder));
            let Some((path, seen, sent)) = read.await? else {
                continue;
            };
            let there = [sent.as_deref(), seen.head_sha()];
            if !path.exists() || self.is_there(&path, pinned, &there).await {
                continue;
            }
            let name = seen.name();
            let why = format!(
                "Nothing went up: the task doesn’t follow {name} any more. Attach it again, then ship again."
            );
            return Err(Failed::Refused(why.into()));
        }
        Ok(())
    }

    /// The folders whose commit accepted for a Ship, `heads`, can't go up any more, as where the branch was written again since, or
    /// its lead brought in or redid what the pull request has: that commit isn't on the branch, or not on top of what the pull
    /// request has.
    pub(super) async fn overtaken(
        &self,
        task_id: &str,
        heads: &[(String, String)],
    ) -> Result<Vec<String>, Failed> {
        let git = &self.git;
        let mut over = Vec::new();
        for (id, pinned) in heads {
            let (task, folder) = (task_id.to_owned(), id.clone());
            let path = self.read(move |connection| {
                let path = "SELECT path FROM folders WHERE id = ?1 AND task_id = ?2";
                first(connection, path, [folder, task], |row| {
                    row.get::<_, String>(0)
                })
            });
            let path = path.await?.map(PathBuf::from);
            if let Some(path) = path.filter(|path| path.exists())
                && !self.is_there(&path, pinned, &[Some("HEAD")]).await
            {
                over.push(id.clone());
            }
        }
        for open in self.open_here(task_id).await? {
            let its = heads.iter().find(|(id, _)| *id == open.folder.id);
            let Some((id, pinned)) = its.filter(|(id, _)| !over.contains(id)) else {
                continue;
            };
            let path = open.folder.path.as_path();
            let Standing::Ahead { from, .. } = self.standing_of(&open).await?.1 else {
                continue;
            };
            let mut goes = self.is_there(path, pinned, &[Some(&from)]).await;
            for accepted in self.memory.as_credited(pinned).await {
                goes = goes || git.is_under(path, &from, &accepted).await;
            }
            if !goes {
                over.push(id.clone());
            }
        }
        Ok(over)
    }

    /// Lets go of what held the task's worktrees for Ship, up to what was shipped: what was committed since waits on, held from
    /// now where it wasn't.
    pub(super) async fn release_holds(
        &self,
        task_id: &str,
        sending: Sending<'_>,
    ) -> Result<(), Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let folders = self.read(move |connection| {
            rows(
                connection,
                "SELECT id, project_id, path, held_at IS NOT NULL AS held FROM folders WHERE task_id = ?1
                AND device_id = ?2 AND access = 'write' AND state = 'ready' AND reviewing IS NULL",
                [task, device],
                |row| {
                    Ok(Hold {
                        id: row.get(0)?,
                        project_id: row.get(1)?,
                        path: row.get::<_, String>(2)?.into(),
                        held: row.get(3)?,
                    })
                },
            )
        });
        let (mut any, mut moved) = (false, Vec::new());
        for folder in folders.await? {
            let Some(pinned) = sending.head_of(&folder.id) else {
                continue;
            };
            any = true;
            let now = self.git.commit_of(&folder.path, "HEAD").await?;
            let waits = !self.memory.as_credited(pinned).await.contains(&now);
            if waits != folder.held {
                moved.push((folder, waits.then(|| (pinned.to_owned(), now))));
            }
        }
        if !any {
            return Ok(());
        }
        let (task, system) = (task_id.to_owned(), self.instance.system_id.clone());
        let letting_go = move |writing: &Writing<'_>| {
            for (folder, waits) in &moved {
                let held_at = match waits {
                    Some(_) => Some(writing.timestamp()?),
                    None => None,
                };
                let revision =
                    writing.change(&folder.id, &set!("folders"; "held_at" => held_at))?;
                writing.record(&Fact {
                    project_id: Some(&folder.project_id),
                    aggregate_type: AggregateType::Folder,
                    aggregate_id: &folder.id,
                    revision,
                    kind: match waits {
                        Some(_) => "folder.held_for_ship",
                        None => "folder.shipped",
                    },
                    payload: match waits {
                        Some((from, head)) => {
                            fields! { "from" => from.as_str(), "head" => head.as_str() }
                        }
                        None => fields! {},
                    },
                    actor_id: &system,
                    command_id: None,
                })?;
            }
            touch_card(writing, &task)
        };
        Ok(self.ledger.write(None, letting_go).await?)
    }

    /// Takes the task's pull request at `url` out of its target's merge queue before its commits go up, as a queue locks its
    /// branch while it waits; one its host won't take out is left as it is, and nothing goes.
    pub(super) async fn out_of_queue(&self, task_id: &str, url: &str) -> Result<(), Failed> {
        let on = self.current(task_id, Some(url)).await?;
        if !on.seen.is_open() || !on.seen.is("queued") {
            return Ok(());
        }
        let host = on.host.as_ref();
        let now = host.change(&on.repository, on.seen.number(), true).await?;
        if now.state != ChangeState::Open || now.queued != Some(true) {
            return Ok(());
        }
        let name = on.seen.name();
        let left = host.leave_queue(&on.repository, &now).await;
        if left.is_err() || left.is_ok_and(|left| left.queued == Some(true)) {
            return Err(PushRefused::unsent(PushRefusal::Queued, name).into());
        }
        let said = format!(
            "Took {name} out of {}’s merge queue, which locks its branch while it waits, so the new commits could go up. Merge it again once they pass.",
            now.target
        );
        let (task, project) = (task_id.to_owned(), on.link.project_id);
        let saying = move |writing: &Writing<'_>| {
            let read = |connection: &Connection| thread_of(connection, &task);
            let thread = writing.read(|connection| read(connection).map_err(ActError::from))?;
            let Some(thread) = thread else {
                return Ok::<_, ActError>(());
            };
            let notice = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => said,
                "description" => None::<String>,
            );
            add_item(writing, &At::of(&project, &thread), &notice).map(|_| ())
        };
        Ok(self.ledger.write(None, saying).await?)
    }

    async fn holdables(&self, task_id: &str) -> Result<Vec<Holdable>, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| Holdable::of_task(connection, &device, &task));
        Ok(read.await?)
    }

    /// Whether what waits only brings each open pull request's base branch in, and what is held is nothing else.
    pub(super) async fn only_base_waits(&self, task_id: &str) -> Result<bool, Failed> {
        let folders = self.holdables(task_id).await?;
        let (mut measured, mut waits) = (HashSet::new(), false);
        for open in self.open_here(task_id).await? {
            let (head, standing) = self.standing_of(&open).await?;
            let Standing::Ahead { from, count, .. } = standing else {
                return Ok(false);
            };
            measured.insert(open.folder.id.clone());
            if count == 0 {
                continue;
            }
            if !self.brings_base(&folders, &open, (&from, &head)).await {
                return Ok(false);
            }
            waits = true;
        }
        // A hold on a worktree with no open pull request waits for a new one: that is the task's, as it always was.
        let held = self.held_of(task_id).await?;
        Ok(waits && held.iter().all(|held| measured.contains(held)))
    }

    async fn brings_base(
        &self,
        folders: &[Holdable],
        open: &Open,
        (from, head): (&str, &str),
    ) -> bool {
        let Some(folder) = folders.iter().find(|one| one.id == open.folder.id) else {
            return false;
        };
        let refs = self.base_refs_of(folder).await;
        only_base(&self.git, &open.folder.path, from, head, &refs).await
    }

    /// Sends what only brings the base branch in, as it is: where something else came to wait meanwhile, or a Ship kept for after
    /// its lead's turn was let go of, nothing goes.
    pub(super) async fn send_base_only(
        &self,
        task_id: &str,
        claim: Option<&Claim>,
    ) -> Result<(), Failed> {
        let folders = self.holdables(task_id).await?;
        let theirs = self.theirs_of(task_id, None).await?;
        let (open, mut heads) = (self.open_here(task_id).await?, Vec::new());
        for open in &open {
            if theirs.iter().any(|one| one.folder == open.folder.id) {
                continue;
            }
            let (head, standing) = self.standing_of(open).await?;
            let brings = match &standing {
                // One with nothing waiting is let be, beside one with a merge of its base.
                Standing::Ahead { count: 0, .. } => true,
                Standing::Ahead { from, .. } => {
                    self.brings_base(&folders, open, (from, &head)).await
                }
                _ => false,
            };
            if !brings {
                return Err(refused(ShipRefusal::Working));
            }
            heads.push((open.folder.id.clone(), head));
        }
        if let Some(claim) = claim {
            claim.claims()?;
        }
        let sending = Sending {
            only: None,
            heads: &heads,
        };
        let went = self.ship_to_open(task_id, sending).await?;
        self.release_holds(task_id, sending).await?;
        if went.is_empty() && !theirs.is_empty() {
            let why: Vec<String> = theirs.into_iter().map(|one| one.said).collect();
            return Err(nothing_went_up(&why));
        }
        let left = theirs.into_iter().map(|one| (one.url, one.said));
        let went = went.into_iter().map(|one| {
            let said = format!(
                "Pushed {} to {}. They only bring its base branch in, so they start no review.",
                commits_word(one.count),
                one.to
            );
            (one.url, said)
        });
        for (url, said) in left.chain(went) {
            let Some(open) = open.iter().find(|open| open.seen.url() == url) else {
                continue;
            };
            let link = open.link.clone();
            let saying = move |writing: &Writing<'_>| show(writing, &link, &line(said));
            self.ledger.write(None, saying).await?;
        }
        Ok(())
    }

    /// The task's changes that wait for Ship, each its folder and its name, the bottom of each stack first; of one, `asked` by
    /// its name or its branch, it and what waits beneath it. Beside them, the folders of those that wait for the person's own
    /// Push, from a branch only they push to, which no Ship sends.
    pub(super) async fn waiting_changes(
        &self,
        task_id: &str,
        asked: Option<&str>,
    ) -> Result<(Vec<(String, Option<String>)>, Vec<String>), Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let folders = self.read(move |connection| {
            rows(
                connection,
                "SELECT id, name, binding_id, branch, toward, held_at IS NOT NULL AS held FROM folders
            WHERE task_id = ?1 AND device_id = ?2 AND access = 'write' AND reviewing IS NULL AND state = 'ready'
            ORDER BY created_at, rowid",
                [task, device],
                |row| {
                    Ok(Row {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        binding_id: row.get(2)?,
                        branch: row.get(3)?,
                        toward: row.get(4)?,
                        held: row.get(5)?,
                    })
                },
            )
        });
        let folders = folders.await?;
        let after = self.unshipped_of(task_id).await?;
        let mut waits: HashSet<String> = after.into_iter().map(|one| one.folder_id).collect();
        for open in self.open_here(task_id).await? {
            if let Standing::Ahead { count, .. } = self.standing_of(&open).await?.1
                && count > 0
            {
                waits.insert(open.folder.id);
            }
        }
        let chain: Option<Vec<&str>> = match asked {
            None => None,
            Some(asked) => {
                let wanted = trim(asked);
                let is_it = |one: &&Row| {
                    let name = one.name.as_deref().unwrap_or_default();
                    name.to_lowercase() == wanted.to_lowercase() || one.branch == wanted
                };
                let Some(named) = folders.iter().find(is_it) else {
                    return Err(Failed::Refused(
                        format!("The task has no change “{asked}” here.").into(),
                    ));
                };
                let under = beneath(&folders, named).into_iter();
                Some(under.chain([named]).map(|one| one.id.as_str()).collect())
            }
        };
        let mut wanted: Vec<&Row> = folders.iter().collect();
        wanted.retain(|one| {
            let asked = chain
                .as_ref()
                .is_none_or(|chain| chain.contains(&one.id.as_str()));
            asked && (one.held || waits.contains(&one.id))
        });
        wanted.sort_by_key(|one| beneath(&folders, one).len());
        let guarded = self.guarded_of(task_id).await?;
        let (theirs, ours): (Vec<&Row>, Vec<&Row>) =
            (wanted.into_iter()).partition(|one| guarded.contains(&one.id));
        let ours = ours.into_iter();
        Ok((
            ours.map(|one| (one.id.clone(), one.name.clone())).collect(),
            theirs.into_iter().map(|one| one.id.clone()).collect(),
        ))
    }
}

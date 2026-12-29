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
use super::heard::{line, show, thread_of};
use super::holding::Holdable;
use super::pushed::sent_to;
use super::records::{Link, Snapshot, links_of};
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
struct Open {
    link: Link,
    seen: Snapshot,
    folder: althar_rt_read::standing::Folder,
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

/// A folder let go of, or held on.
struct Hold {
    id: String,
    project_id: String,
    path: PathBuf,
    held: bool,
}

impl Listening {
    /// The task's open pull requests Althar follows, the bottom of a stack first, each with its folder here.
    async fn open_here(&self, task_id: &str) -> Result<Vec<Open>, Failed> {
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

    async fn standing_of(&self, open: &Open) -> Result<(String, Standing), Failed> {
        let known = [open.sent.as_deref(), open.seen.head_sha()];
        let ahead = self.ahead_of(&open.folder.path, None, &known).await?;
        Ok((ahead.head, ahead.standing))
    }

    /// How many commits wait on the branches of the task's open pull requests.
    pub(super) async fn waits_on_open(&self, task_id: &str) -> Result<u64, Failed> {
        let mut waits = 0;
        for open in self.open_here(task_id).await? {
            if let Standing::Ahead { count, .. } = self.standing_of(&open).await?.1 {
                waits += count;
            }
        }
        Ok(waits)
    }

    /// The commit accepted for a Ship as it is on its branch now: it, or what crediting made of it, and nothing else.
    pub(super) async fn accepted(
        &self,
        path: &Path,
        branch: &str,
        pinned: &str,
    ) -> Result<String, Failed> {
        let on = format!("refs/heads/{branch}");
        for head in self.memory.as_credited(pinned).await.into_iter().rev() {
            if self.git.is_under(path, &head, &on).await {
                return Ok(head);
            }
        }
        let what = Some(ChangedSinceSeenWhat::Branch);
        Err(ErrorCode::ChangedSinceSeen { what }.into())
    }

    /// Sends the task's open pull requests what waits for them, each its branch up to the commit shipped, past the hold: what
    /// went where.
    pub(super) async fn ship_to_open(
        &self,
        task_id: &str,
        sending: Sending<'_>,
    ) -> Result<Vec<Went>, Failed> {
        let (git, mut went) = (&self.git, Vec::new());
        for open in self.open_here(task_id).await? {
            let Some(pinned) = sending.head_of(&open.folder.id) else {
                continue;
            };
            let Standing::Ahead { from, .. } = self.standing_of(&open).await?.1 else {
                continue;
            };
            let path = open.folder.path.as_path();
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
            if count == 0 {
                continue;
            }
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
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let held: Vec<String> = self
            .read(move |connection| {
                let held = "SELECT id FROM folders WHERE task_id = ?1 AND device_id = ?2 AND held_at IS NOT NULL";
                rows(connection, held, [task, device], |row| row.get(0))
            })
            .await?;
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

    /// Sends what only brings the base branch in, as it is: where something else came to wait meanwhile, nothing goes.
    pub(super) async fn send_base_only(&self, task_id: &str) -> Result<(), Failed> {
        let folders = self.holdables(task_id).await?;
        let (open, mut heads) = (self.open_here(task_id).await?, Vec::new());
        for open in &open {
            let (head, standing) = self.standing_of(open).await?;
            let brings = match &standing {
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
        let sending = Sending {
            only: None,
            heads: &heads,
        };
        let went = self.ship_to_open(task_id, sending).await?;
        self.release_holds(task_id, sending).await?;
        for one in went {
            let Some(open) = open.iter().find(|open| open.seen.url() == one.url) else {
                continue;
            };
            let said = format!(
                "Pushed {} to {}. They only bring its base branch in, so they start no review.",
                commits_word(one.count),
                one.to
            );
            let link = open.link.clone();
            let saying = move |writing: &Writing<'_>| show(writing, &link, &line(said));
            self.ledger.write(None, saying).await?;
        }
        Ok(())
    }

    /// The task's changes that wait for Ship, each its folder and its name, the bottom of each stack first; of one, `asked` by
    /// its name or its branch, it and what waits beneath it.
    pub(super) async fn waiting_changes(
        &self,
        task_id: &str,
        asked: Option<&str>,
    ) -> Result<Vec<(String, Option<String>)>, Failed> {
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
        let wanted = wanted.into_iter();
        Ok(wanted
            .map(|one| (one.id.clone(), one.name.clone()))
            .collect())
    }
}

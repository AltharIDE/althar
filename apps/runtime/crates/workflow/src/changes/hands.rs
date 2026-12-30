//! What the person committed by hand in a task's folder, held for Ship as what their turns committed is (`holdHands`,
//! packages/runtime/src/workflow/changes/shipping.ts; a task is a conversation plus parts, "A tweak waits for Ship"): of what
//! isn't sent yet, a commit written outside every turn of the task's agents is theirs. Told by when it was written, which
//! crediting what Althar sends keeps. Looked at before Althar pushes on its own, which sends the head looked at and no later one.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use althar_connectors::dates::date_parse;
use althar_record::Writing;
use althar_record::rusqlite::Connection;
use althar_rt_place::task_kinds::quick_in;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};

use super::Changes;
use super::ahead::Standing;
use super::holding::Holdable;
use super::pushed::sent_to;
use super::records::Snapshot;
use super::turns::Listening;
use crate::conflicts::base_only::{only_base, own_commits};
use crate::course::letting_go::release_holds;
use crate::failed::Failed;

/// How long before a turn began a commit is its still, and after it ended, as a lead may commit just after.
const BEFORE_MS: i64 = 5_000;
const HAND_GRACE_MS: i64 = 2 * 60_000;

/// A folder with a pull request open, nothing of it held: that pull request, and what Althar last pushed there.
pub(super) struct Open {
    pub folder: Holdable,
    pub path: PathBuf,
    pub seen: Snapshot,
    pub sent: Option<String>,
}

pub(super) fn open_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Open>, ReadError> {
    let quick = quick_in("k");
    let sql = format!(
        "SELECT w.id, w.path, w.project_id FROM folders w JOIN tasks k ON k.id = w.task_id
            WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write' AND w.state = 'ready'
              AND w.branched_at IS NOT NULL AND w.held_at IS NULL AND NOT {quick}"
    );
    let free = rows(connection, &sql, [task_id, device_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut all = Holdable::of_task(connection, device_id, task_id)?;
    let mut open = Vec::new();
    for (id, path, project) in free {
        let last: Option<(String, String)> = first(
            connection,
            "SELECT l.id, l.snapshot FROM external_links l JOIN repository_changes c ON c.pull_request_url = l.url
                WHERE c.folder_id = ?1 AND l.kind = 'change' AND l.state = 'open' ORDER BY l.created_at DESC LIMIT 1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let at = all.iter().position(|one| one.id == id);
        let (Some((link, last)), Some(at)) = (last, at) else {
            continue;
        };
        let seen = Snapshot::read(&link, &last)?;
        let sent = sent_to(connection, &project, seen.url())?;
        open.push(Open {
            folder: all.swap_remove(at),
            path: path.into(),
            seen,
            sent,
        });
    }
    Ok(open)
}

/// The head each folder had as it was looked at, by its id; none where it couldn't be read.
pub(super) type Looked = HashMap<String, Option<String>>;

/// When each turn of the task's agents began, and ended where it has. One a crash left open was closed at the next launch: it
/// ended with the last thing its thread has of it before that.
fn turns_of(
    connection: &Connection,
    task_id: &str,
) -> Result<Vec<(String, Option<String>)>, ReadError> {
    rows(
        connection,
        "SELECT d.delivered_at, CASE WHEN d.error_class = 'runtime_restarted' THEN coalesce((SELECT max(i.created_at)
              FROM thread_items i WHERE i.delivery_id = d.id AND i.created_at > d.delivered_at AND i.created_at < d.ended_at),
              d.delivered_at) ELSE d.ended_at END FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
            WHERE t.task_id = ?1 AND d.delivered_at IS NOT NULL",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// When the task's agents were at work: what was written then is theirs.
pub(super) struct Turns(Vec<(i64, i64)>);

impl Turns {
    /// Those of a task, one under way going on `now`.
    pub fn of(connection: &Connection, task_id: &str, now: i64) -> Result<Self, ReadError> {
        let turns = turns_of(connection, task_id)?.into_iter();
        let windows = turns.filter_map(|(from, to)| {
            let to = to.as_deref().map_or(Some(now), date_parse)?;
            Some((date_parse(&from)? - BEFORE_MS, to + HAND_GRACE_MS))
        });
        Ok(Self(windows.collect()))
    }

    pub fn has(&self, at: i64) -> bool {
        self.0.iter().any(|(from, to)| (*from..=*to).contains(&at))
    }
}

impl Changes {
    /// Holds what the person committed by hand in a task's folders since its lead's last turn, whatever becomes of it.
    pub(crate) async fn hold_hands(&self, task_id: &str) {
        if let Err(error) = self.0.listening.hold_hands(task_id).await {
            tracing::debug!(%error, "Could not look at commits made by hand");
        }
    }
}

impl Listening {
    /// Holds for Ship each of the task's folders with a commit of the person's own its open pull request doesn't have.
    pub(super) async fn hold_hands(&self, task_id: &str) -> Result<Looked, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let now = self.now();
        let read = self.read(move |connection| {
            let open = open_of(connection, &device, &task)?;
            Ok((open, Turns::of(connection, &task, now)?))
        });
        let (open, turns) = read.await?;
        let (mut moved, mut looked) = (HashMap::new(), Looked::new());
        for one in open {
            if !one.path.exists() {
                looked.insert(one.folder.id, None);
                continue;
            }
            // As it mostly is: the folder is where it was sent, and nothing in it waits.
            let known = [one.sent.as_deref(), one.seen.head_sha()];
            let tip = self.git.commit_of(&one.path, "HEAD").await.ok();
            looked.insert(one.folder.id.clone(), tip.clone());
            let Some(tip) = tip.filter(|tip| !known.contains(&Some(tip))) else {
                continue;
            };
            let here = match self.ahead_at(&one.path, &tip, None, &known).await {
                Ok(here) => here,
                // What waits in one git can't read now isn't known: nothing of it goes, and the rest are looked at.
                Err(error) => {
                    tracing::warn!(%error, "Could not look at commits made by hand");
                    looked.insert(one.folder.id, None);
                    continue;
                }
            };
            let (from, head) = match here.standing {
                Standing::Ahead { from, count, .. } if count > 0 => (from, here.head),
                _ => continue,
            };
            let refs = self.base_refs_of(&one.folder).await;
            let between = (from.as_str(), head.as_str());
            if self.by_hand(&one.path, between, &refs, &turns).await {
                moved.insert(one.folder.id, from);
            }
        }
        if !moved.is_empty() {
            let unheld = self.hold_after_turn(task_id, &moved).await?;
            looked.extend(unheld.folders().map(|id| (id.clone(), None)));
        }
        Ok(looked)
    }

    /// Whether the person committed any of what a branch has from one commit to another by hand. Only the task's own commits can be
    /// theirs: what a merge of its base brought, on `refs`, was written elsewhere, by others.
    pub(super) async fn by_hand(
        &self,
        path: &Path,
        (from, head): (&str, &str),
        refs: &[String],
        turns: &Turns,
    ) -> bool {
        if only_base(&self.git, path, from, head, refs).await {
            return false;
        }
        match own_commits(&self.git, path, from, head, refs).await {
            Some(own) if own.is_empty() => false,
            Some(own) => {
                let mut args = vec!["log", "--no-walk=unsorted", "--format=%at"];
                args.extend(own.iter().map(String::as_str));
                let written = self.git.outcome(path, args).await;
                let mut times = written.stdout.lines().map(|at| at.trim().parse::<i64>());
                !written.is_ok() || times.any(|at| !at.is_ok_and(|at| turns.has(at * 1000)))
            }
            // Whose they are git can't say: they wait for the person.
            None => true,
        }
    }

    /// Lets go of the hold of one of the task's folders, with nothing left to ship in it.
    pub(super) async fn leave_hold(&self, task_id: &str, folder_id: &str) -> Result<(), Failed> {
        let (task, folder) = (task_id.to_owned(), folder_id.to_owned());
        let instance = self.instance.clone();
        let leaving =
            move |writing: &Writing<'_>| release_holds(writing, &instance, &task, Some(&folder));
        Ok(self.ledger.write(None, leaving).await?)
    }
}

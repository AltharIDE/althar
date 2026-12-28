//! A checkout given back as its task is over, and a task whose checkout went back carried on in a worktree of its own.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use althar_record::json::Json;
use althar_record::{Writing, fields, set};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use rusqlite::Connection;

use super::super::checkouts::{GaveBack, give_back, listed, short};
use super::super::making::{is_there, numbered};
use super::super::restored::restore_worktree;
use super::{Kept, Kind, Local, Said, Spot, git_failed};

/// What giving a settled task's checkout back goes by.
#[derive(Clone, Copy)]
pub struct Settling<'a> {
    /// Whether a task's thread was told already that its checkout stays.
    pub told: &'a (dyn Fn(&Spot) -> bool + Send + Sync),
    /// The tasks with something of theirs still at work here: an agent, in a turn or not, or a settling that hasn't
    /// finished stopping what they ran. A settled task's checkout is its own until it has none.
    pub at_work: &'a (dyn Fn() -> HashSet<String> + Send + Sync),
}

/// What came of giving a checkout back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Given {
    Back,
    /// It is the task's yet: opened again, or still stopping.
    Held,
    /// A removed project's, with changes: let go as it is.
    Left,
    /// It stays on the task's branch: it has changes not committed, or git won't switch it.
    Changes,
}

/// A commit, as a branch it went back to may be, short; a branch as it is.
pub(super) fn short_ref(name: &str) -> &str {
    let is_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    if (40..=64).contains(&name.len()) && name.bytes().all(is_hex) {
        short(name)
    } else {
        name
    }
}

fn returned(
    to: String,
    moved: bool,
    left: bool,
) -> impl FnOnce(&Writing<'_>) -> Result<Kept, ActError> {
    move |writing| {
        Ok(Kept {
            set: set!("folders"; "returned_at" => writing.timestamp()?),
            fact: "folder.returned",
            payload: Some(fields! { "to" => to, "moved" => moved, "left" if left.then_some(true) }),
        })
    }
}

impl Local {
    /// Gives a settled task's checkout back: to the branch it was on, where it is clean and still on the task's branch. Not
    /// while anything of the task is still at work. With changes not committed it stays, said in the task's thread the first
    /// time. One the person switched themselves is left where they put it. A removed project's task gives its checkout back
    /// as a settled one does; with changes, there is no thread left to say so in, so it is let go as it is, and the next
    /// task that wants it asks the person about them.
    pub async fn give_back(&self, spot: &Spot, settling: &Settling<'_>) -> Result<Given, ActError> {
        let repository = vec![spot.repository.clone()];
        self.locking(repository, self.giving_back(spot, settling))
            .await
    }

    /// As [`Self::give_back`], the checkout held already.
    pub(super) async fn giving_back(
        &self,
        was: &Spot,
        settling: &Settling<'_>,
    ) -> Result<Given, ActError> {
        let Some(spot) = self.spot(&was.id).await?.filter(Spot::holds) else {
            return Ok(Given::Back);
        };
        // Read under the lock, as nothing starts a settled task's agent.
        if !spot.is_over() || (settling.at_work)().contains(&spot.task_id) {
            return Ok(Given::Held);
        }
        let returns_to = self.returns_to_of(&spot).await;
        let to = short_ref(&returns_to);
        let gave = give_back(&self.git, &spot.repository, &spot.branch, &returns_to).await;
        let (files, changed) = match gave.map_err(git_failed)? {
            GaveBack::Changes(files) => (files, true),
            GaveBack::Overwrites(files) => (files, false),
            gave @ (GaveBack::Back | GaveBack::Moved) => {
                let moved = gave == GaveBack::Moved;
                let said = if moved {
                    None
                } else {
                    Some(self.went_back(&spot, to).await?)
                };
                let kept = returned(returns_to.clone(), moved, false);
                self.keep(&spot, kept, said).await?;
                return Ok(Given::Back);
            }
        };
        if spot.removed {
            let kept = returned(returns_to.clone(), false, true);
            self.keep(&spot, kept, None).await?;
            return Ok(Given::Left);
        }
        if !(settling.told)(&spot) {
            let one = files.len() == 1;
            let of = listed(&files);
            let why = if changed {
                let have = if one { "has" } else { "have" };
                format!(
                    "{of} {have} uncommitted changes. It goes back to {to} once they’re committed."
                )
            } else {
                let they = if one { "it’s" } else { "they’re" };
                format!(
                    "Going back to {to} would overwrite {of}, which git doesn’t track. It goes back once {they} moved or removed."
                )
            };
            let title = format!("{} stays on {}", spot.name, spot.branch);
            self.say(&spot, Said::new(title, why)).await?;
        }
        Ok(Given::Changes)
    }

    /// What is said as a checkout is back. What the task made there and didn't commit stays, as files git doesn't track:
    /// named, so it isn't lost track of.
    async fn went_back(&self, spot: &Spot, to: &str) -> Result<Said, ActError> {
        let made = self.made_here(&spot.id, &spot.repository).await?;
        let description = (!made.is_empty()).then(|| {
            let stay = if made.len() == 1 { "stays" } else { "stay" };
            format!(
                "{}, made while the task worked here and not committed, {stay} in your checkout.",
                listed(&made)
            )
        });
        let title = format!("{} is back on {to}", spot.name);
        Ok(Said::new(title, description))
    }

    /// Where a checkout goes back to: where it was, or its default branch where that branch was deleted meanwhile.
    pub(super) async fn returns_to_of(&self, spot: &Spot) -> String {
        let was = spot.returns_to.as_deref().unwrap_or(spot.default_base());
        let commit = format!("{was}^{{commit}}");
        let args = ["rev-parse", "--verify", "-q", &commit];
        let there = self.git.outcome(&spot.repository, args).await.is_ok();
        (if there { was } else { spot.default_base() }).to_owned()
    }

    /// What a Local task made in its checkout and didn't commit: files git doesn't track there now that it didn't as the
    /// task took it. Untracked files never hold a task (DEV-322), but its own aren't lost track of.
    pub async fn made_here(&self, folder_id: &str, path: &Path) -> Result<Vec<String>, ActError> {
        let folder = folder_id.to_owned();
        let read = move |connection: &Connection| untracked_at_take(connection, &folder);
        let Some(before) = self.read(read).await? else {
            return Ok(Vec::new());
        };
        let now = self.git.untracked_files(path).await.map_err(git_failed)?;
        let made = now.into_iter().filter(|file| !before.contains(file));
        Ok(made.collect())
    }

    /// What a task left in its folder that isn't committed: in a worktree of its own, all of it; in the person's checkout,
    /// Local, what git tracks and what the task made there, never the files the person has there that git doesn't track.
    pub async fn left_in(&self, folder_id: &str, path: &Path) -> Result<Vec<String>, ActError> {
        let folder = folder_id.to_owned();
        let read = move |connection: &Connection| {
            let kind: Option<Option<String>> = first(
                connection,
                "SELECT kind FROM folders WHERE id = ?1",
                [folder],
                |row| row.get(0),
            )?;
            Ok(kind.flatten())
        };
        if self.read(read).await?.as_deref() != Some("checkout") {
            return self.git.uncommitted_files(path).await.map_err(git_failed);
        }
        let mut left = self.git.changed_files(path).await.map_err(git_failed)?;
        left.extend(self.made_here(folder_id, path).await?);
        // As JavaScript sorts text, by its UTF-16.
        left.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        left.dedup();
        Ok(left)
    }

    /// A settled Local task opened again whose checkout went back: it carries on in a worktree of its own, on its branch, so
    /// nothing switches the person's checkout under them again. One whose checkout never went back carries on there. `when`
    /// says when it went back, as its thread is told.
    pub async fn reopened(&self, spot: &Spot, when: &str) -> Result<(), ActError> {
        if spot.kind != Kind::Checkout || !spot.returned {
            return Ok(());
        }
        let own = self.task_folder_of(spot).await?.join(&spot.binding_slug);
        let worktree = self.free_folder(&own, &own).await;
        let added = restore_worktree(&self.git, &spot.repository, &worktree, &spot.branch);
        added.await.map_err(git_failed)?;
        let path = worktree.to_string_lossy().into_owned();
        let kept = move |_: &Writing<'_>| {
            Ok(Kept {
                set: set!("folders";
                    "kind" => None::<String>, "path" => path, "returns_to" => None::<String>, "returned_at" => None::<String>,
                    "setup" => None::<String>
                ),
                fact: "folder.restored",
                payload: Some(fields! { "worksIn" => "worktree" }),
            })
        };
        let said = Said::new(
            format!("{}: carries on in a worktree", spot.name),
            format!("On {}, as your checkout went back {when}.", spot.branch),
        );
        self.keep(spot, kept, Some(said)).await
    }

    /// The first of a folder, and `numbered` with 2, 3… after it, that isn't there.
    pub(super) async fn free_folder(&self, first: &Path, then: &Path) -> PathBuf {
        let mut folder = first.to_owned();
        let mut n = 2;
        while is_there(&folder).await {
            folder = numbered(then, n);
            n += 1;
        }
        folder
    }

    /// A Local task of a project brought back (DEV-108), whose checkout went back as the project was removed, or was let go
    /// as it was: placed again before its lead starts, so it never starts in the checkout as it is now, on another branch,
    /// or another task's. A checkout still on the task's branch, as one let go with changes is, is the task's again; else
    /// the task carries on in a worktree of its own on its branch, as one reopened does. A settled task's is left as it is.
    /// Whether any moved to a worktree, to be set up.
    pub async fn place_brought_back(&self, task_id: &str) -> Result<bool, ActError> {
        let back = |spot: &Spot| spot.kind == Kind::Checkout && spot.returned && !spot.is_over();
        let mut spots = self.spots(task_id).await?;
        spots.retain(back);
        if spots.is_empty() {
            return Ok(false);
        }
        let placing = async {
            let mut moved = false;
            for was in &spots {
                // Read again under the lock: placed meanwhile, by another lead starting at once, it is as it is now.
                let Some(spot) = self.spot(&was.id).await?.filter(back) else {
                    continue;
                };
                let on = self.git.current_branch(&spot.repository).await;
                if on.as_ref() == Some(&spot.branch) {
                    let branch = spot.branch.clone();
                    let kept = move |_: &Writing<'_>| {
                        Ok(Kept {
                            set: set!("folders"; "returned_at" => None::<String>),
                            fact: "folder.taken",
                            payload: Some(fields! { "branch" => branch, "broughtBack" => true }),
                        })
                    };
                    self.keep(&spot, kept, None).await?;
                    continue;
                }
                self.reopened(&spot, "when the project was removed").await?;
                moved = true;
            }
            Ok(moved)
        };
        self.locking_for(task_id, &spots, placing).await
    }

    /// The folders of the task a thread is on, as an agent is to start on it: those removed come back, and a Local task of a
    /// project brought back is placed again. The task's id where any came back or was made, to be set up (`foldersBackFor`).
    pub async fn folders_back_for(
        &self,
        thread_id: &str,
        actor_id: &str,
    ) -> Result<Option<String>, ActError> {
        let thread = thread_id.to_owned();
        let task_of = move |connection: &Connection| {
            let sql = "SELECT task_id FROM threads WHERE id = ?1";
            first(connection, sql, [thread], |row| {
                row.get::<_, Option<String>>(0)
            })
        };
        let Some(task) = self.reads.run(Lane::Interactive, task_of).await?.flatten() else {
            return Ok(None);
        };
        let back = self.folders.bring_back(&task, actor_id).await?;
        let placed = self.place_brought_back(&task).await?;
        Ok((back || placed).then_some(task))
    }
}

/// The files git didn't track in a checkout as a task took it, as its take kept them; none where it kept none, as before
/// DEV-322.
fn untracked_at_take(
    connection: &Connection,
    folder_id: &str,
) -> Result<Option<HashSet<String>>, ReadError> {
    let takes: Vec<Option<String>> = rows(
        connection,
        "SELECT payload FROM record_events
        WHERE aggregate_type = 'folder' AND aggregate_id = ?1 AND type IN ('folder.taken', 'folder.moved')
        ORDER BY rowid DESC",
        [folder_id],
        |row| row.get(0),
    )?;
    let kept = |payload: Option<String>| {
        let payload = Json::parse(&payload?).ok()?;
        let Json::List(files) = payload.get("untracked")? else {
            return None;
        };
        let text = |file: &Json| match file {
            Json::Text(file) => Some(file.clone()),
            _ => None,
        };
        files.iter().map(text).collect()
    };
    Ok(takes.into_iter().find_map(kept))
}

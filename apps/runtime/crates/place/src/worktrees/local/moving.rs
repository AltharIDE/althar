//! A running task moved between a worktree and Local between its lead's turns, with its branch and its conversation. One
//! change at a time is Local: the one moved, the task's first unless said. Every Local rule stays: Althar never switches a
//! checkout with changes not committed, never switches it off a branch of the person's own without asking, and never stashes,
//! resets or cleans it. What holds a move is kept on the folder, said once, and tried again as the task's lead finishes each
//! turn, until the person calls it off.

use std::collections::HashSet;
use std::path::Path;

use althar_git::GitFailed;
use althar_git::environment::Variables;
use althar_git::identity::{Role, althar_as};
use althar_record::{Writing, fields, set};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;
use althar_wire::generated::CheckoutAsk;
use rusqlite::Connection;

use super::super::checkouts::{
    Checkout, GaveBack, KEEPING_IGNORED, give_back, listed, overwritten_by, read_checkout,
};
use super::super::restored::restore_worktree;
use super::placing::on_a_branch;
use super::returning::short_ref;
use super::{Kept, Kind, Local, Said, Spot, To, git_failed};

/// What a move did.
#[derive(Clone, Debug, PartialEq)]
pub enum Moved {
    Moved,
    /// It waits, and why, in words.
    Waits(String),
    /// A question for the person about their checkout, as it is now.
    Asks {
        ask: Box<CheckoutAsk>,
        seen: MoveConsent,
    },
}

/// The person's word to switch their checkout off a branch of their own, for the checkout as it was when they were asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveConsent {
    pub branch: Option<String>,
    pub head: String,
}

fn has(files: &[String]) -> &'static str {
    if files.len() == 1 { "is" } else { "are" }
}

fn althar() -> Variables {
    let mut both = althar_as(Role::Author);
    both.extend(althar_as(Role::Committer));
    both
}

impl Local {
    /// The folders of one change of a task: the one named, else its first.
    async fn change_spots(
        &self,
        task_id: &str,
        change: Option<&str>,
    ) -> Result<Vec<Spot>, ActError> {
        let mut spots = self.spots(task_id).await?;
        spots.retain(|spot| {
            !matches!(spot.state.as_str(), "away" | "cleaned") && spot.change.as_deref() == change
        });
        Ok(spots)
    }

    /// Keeps where a change is moving while something holds it, or clears it, said once in its thread when it starts to
    /// wait.
    async fn hold_move(
        &self,
        spot: &Spot,
        to: Option<To>,
        why: &str,
        seen: Option<&MoveConsent>,
    ) -> Result<(), ActError> {
        if spot.moving_to == to {
            // Waiting as it was, for the same reason: nothing new to keep or say.
            if to.is_none() {
                return Ok(());
            }
            let id = spot.id.clone();
            let read = move |connection: &Connection| {
                let last: Option<(Option<String>, Option<String>)> = first(
                    connection,
                    "SELECT json_extract(payload, '$.why') AS why, json_extract(payload, '$.seen.head') AS head FROM record_events
                    WHERE aggregate_type = 'folder' AND aggregate_id = ?1 AND type = 'folder.move_waits'
                    ORDER BY rowid DESC LIMIT 1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                Ok(last)
            };
            let head = seen.map(|seen| seen.head.as_str());
            if let Some((said, was)) = self.read(read).await?
                && said.as_deref() == Some(why)
                && was.as_deref() == head
            {
                return Ok(());
            }
        }
        let payload = to.map(|to| {
            let seen = seen.map(
                |seen| fields! { "branch" => seen.branch.clone(), "head" => seen.head.as_str() },
            );
            fields! { "to" => to.as_str(), "why" => why, "seen" if seen }
        });
        let kept = move |_: &Writing<'_>| {
            Ok(Kept {
                set: set!("folders"; "moving_to" => to.map(|to| to.as_str().to_owned())),
                fact: if to.is_none() {
                    "folder.move_dropped"
                } else {
                    "folder.move_waits"
                },
                payload,
            })
        };
        let said = (to.is_some() && seen.is_none()).then(|| Said::new(why, None));
        self.keep(spot, kept, said).await
    }

    /// As [`Self::hold_move`], and what the move did: it waits.
    async fn waits(&self, spot: &Spot, to: To, why: String) -> Result<Moved, ActError> {
        self.hold_move(spot, Some(to), &why, None).await?;
        Ok(Moved::Waits(why))
    }

    /// Commits what is staged in a folder as the person, or as Althar where git won't have it so.
    async fn commit_as(&self, spot: &Spot, at: &Path, message: &str) -> Result<(), ActError> {
        let git = &self.git;
        let who = git.committer_identity(at, git.environment()).await;
        if let Some(warning) = who.warning {
            self.say(spot, Said::new(warning, None)).await?;
        }
        let args = ["commit", "-q", "-m", message];
        if git.git_with(who.env, at, args).await.is_err() {
            let committed = git.git_with(althar(), at, args).await;
            committed.map_err(git_failed)?;
        }
        Ok(())
    }

    /// Commits what a worktree has that isn't committed, on the task's branch, before it moves: nothing is left behind.
    async fn commit_left(&self, spot: &Spot) -> Result<(), ActError> {
        let left = self.git.uncommitted_files(&spot.path).await;
        if left.map_err(git_failed)?.is_empty() {
            return Ok(());
        }
        let added = self.git.git(&spot.path, ["add", "-A"]).await;
        added.map_err(git_failed)?;
        // What a submodule hasn't committed isn't the project's to commit: it stays where it is, and the worktree with it.
        let staged = [
            "diff",
            "--cached",
            "--name-only",
            "--ignore-submodules=dirty",
            "HEAD",
        ];
        let staged = self.git.git(&spot.path, staged).await;
        if staged.map_err(git_failed)?.is_empty() {
            return Ok(());
        }
        let message = "Work in progress, as the task moved to Local";
        self.commit_as(spot, &spot.path, message).await
    }

    /// Commits the files a task made in its checkout on its branch, there, before it moves to a worktree.
    async fn commit_made(&self, spot: &Spot, made: &[String]) -> Result<(), ActError> {
        // By name, as they are: nothing of the person's, staged or not, goes with them, and no name is read as a pattern.
        let named: String = made.iter().map(|file| format!("{file}\0")).collect();
        let args = [
            "--literal-pathspecs",
            "add",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ];
        let added = self.git.with_input(&spot.repository, named, args).await;
        added.map_err(git_failed)?;
        let message = "Work in progress, as the task moved to a worktree";
        self.commit_as(spot, &spot.repository, message).await
    }

    /// Moves a running change from its worktree to Local: what the worktree hasn't committed is committed first; then, once
    /// the person's checkout is free and clean, it switches to the task's branch, remembering where it was, and the worktree
    /// folder goes. On a branch of the person's own, it asks first, and their word holds while the checkout is as it was when
    /// they were asked.
    pub async fn move_to_local(
        &self,
        task_id: &str,
        change: Option<&str>,
        consent: Option<&MoveConsent>,
    ) -> Result<Moved, ActError> {
        let before = self.change_spots(task_id, change).await?;
        let moving = self.moving_to_local(task_id, change, consent);
        self.locking_for(task_id, &before, moving).await
    }

    async fn moving_to_local(
        &self,
        task_id: &str,
        change: Option<&str>,
        consent: Option<&MoveConsent>,
    ) -> Result<Moved, ActError> {
        // Read again once the checkouts are held: a move that waited may have gone through since, from the loop that
        // retries it.
        let mut moving = self.change_spots(task_id, change).await?;
        let others = self.spots(task_id).await?;
        let mut others = others.iter();
        if others.any(|one| one.kind == Kind::Checkout && one.change.as_deref() != change) {
            let why = "Another change of this task works Local: one change at a time can.";
            return Ok(Moved::Waits(why.to_owned()));
        }
        moving.retain(|spot| spot.kind == Kind::Worktree && spot.state == "ready");
        if moving.is_empty() {
            return Ok(Moved::Moved);
        }
        for spot in &moving {
            self.commit_left(spot).await?;
        }
        // First, whether each checkout can be taken, changing nothing: a task never takes one while it waits for another.
        let mut taking = Vec::new();
        for spot in moving {
            match self.can_take(&spot, consent).await? {
                Ok(was) => taking.push((spot, was)),
                Err(waits) => return Ok(waits),
            }
        }
        if let Some(waits) = self.switch_all(&taking).await? {
            return Ok(waits);
        }
        // Then each worktree goes, its branch in the checkout now, what its setup started outside it undone first.
        for (spot, was) in taking {
            let stays = self.tear_down(&spot).await;
            let said = Said::new(
                format!("{}: checked out {}", spot.name, spot.branch),
                format!(
                    "It was on {}, and goes back when you settle this task.",
                    was.on()
                ),
            );
            let path = |path: &Path| path.to_string_lossy().into_owned();
            let (from, to) = (path(&spot.path), path(&spot.repository));
            let kept = move |_: &Writing<'_>| {
                let returns_to = was.returns_to().to_owned();
                Ok(Kept {
                    set: set!("folders";
                        "kind" => "checkout".to_owned(), "path" => to, "returns_to" => returns_to.clone(),
                        "returned_at" => None::<String>, "moving_to" => None::<String>, "setup" => None::<String>
                    ),
                    fact: "folder.moved",
                    // What git didn't track there as it was taken: the person's.
                    payload: Some(fields! {
                        "to" => "checkout", "from" => from, "returnsTo" => returns_to, "untracked" => was.untracked
                    }),
                })
            };
            self.keep(&spot, kept, Some(said)).await?;
            if let Some(stays) = stays {
                self.say(&spot, stays).await?;
            }
        }
        Ok(Moved::Moved)
    }

    /// The checkout a worktree would move to, as it is, where it can be taken; else what holds the move.
    async fn can_take(
        &self,
        spot: &Spot,
        consent: Option<&MoveConsent>,
    ) -> Result<Result<Checkout, Moved>, ActError> {
        if let Some(holder) = self.holder_of(&spot.repository, &spot.task_id).await? {
            let why = format!(
                "Moves to Local once “{}” is done with {}’s checkout.",
                holder.title, spot.name
            );
            return self.waits(spot, To::Checkout, why).await.map(Err);
        }
        let was = read_checkout(&self.git, &spot.repository).await;
        let was = was.map_err(git_failed)?;
        if !was.is_clean() {
            let files = &was.uncommitted;
            let why = format!(
                "Moves to Local once {} {} committed in {}’s checkout.",
                listed(files),
                has(files),
                spot.name
            );
            return self.waits(spot, To::Checkout, why).await.map(Err);
        }
        let base = spot.toward.as_deref().unwrap_or(spot.default_base());
        let own = was.branch.as_ref().filter(|branch| {
            *branch != base && Some(*branch) != spot.base.as_ref() && **branch != spot.branch
        });
        let seen = MoveConsent {
            branch: was.branch.clone(),
            head: was.head.clone(),
        };
        let Some(own) = own.filter(|_| consent != Some(&seen)) else {
            return Ok(Ok(was));
        };
        // Kept, so the task's header asks too: switch it, or stay in the worktree.
        let why = format!(
            "{}’s checkout is on {own}, a branch of yours: switch it to {}, or stay in the worktree?",
            spot.name, spot.branch
        );
        self.hold_move(spot, Some(To::Checkout), &why, Some(&seen))
            .await?;
        let ask = Box::new(on_a_branch(spot.name.clone(), own.clone(), base.to_owned()));
        Ok(Err(Moved::Asks { ask, seen }))
    }

    /// Switches each checkout to its task's branch, which its worktree lets go of first, detached where it is. Untracked
    /// files hold nothing back, but git won't switch over one the branch has: refused, each goes back as it was, the move
    /// waits, and no worktree has gone.
    async fn switch_all(&self, taking: &[(Spot, Checkout)]) -> Result<Option<Moved>, ActError> {
        for (at, one) in taking.iter().enumerate() {
            let spot = &one.0;
            let let_go = self.switch(&spot.path, &["--detach"]).await;
            let_go.map_err(git_failed)?;
            let Err(refused) = self.switch(&spot.repository, &[&spot.branch]).await else {
                continue;
            };
            let on = self.switch(&spot.path, &[&spot.branch]).await;
            on.map_err(git_failed)?;
            for (spot, was) in taking.iter().take(at).rev() {
                let back = match &was.branch {
                    Some(branch) => self.switch(&spot.repository, &[branch]).await,
                    None => {
                        self.switch(&spot.repository, &["--detach", &was.head])
                            .await
                    }
                };
                back.map_err(git_failed)?;
                let on = self.switch(&spot.path, &[&spot.branch]).await;
                on.map_err(git_failed)?;
            }
            let over = overwritten_by(&refused);
            if over.is_empty() {
                return Err(git_failed(refused));
            }
            let why = format!(
                "Moves to Local once {}, which git doesn’t track in {}’s checkout, {} moved or removed.",
                listed(&over),
                spot.name,
                has(&over)
            );
            return self.waits(spot, To::Checkout, why).await.map(Some);
        }
        Ok(None)
    }

    async fn switch(&self, at: &Path, to: &[&str]) -> Result<(), GitFailed> {
        let args = ["switch", "--quiet", KEEPING_IGNORED];
        let args = args.into_iter().chain(to.iter().copied());
        self.git.git(at, args).await.map(drop)
    }

    /// Moves a running change from Local to a worktree of its own. The checkout lets go of the task's branch first, since git
    /// lets one folder have it: clean and still on it, it goes back to where it was; already on another, the branch is free.
    /// With changes not committed, which are the person's, the move waits and the task carries on in Local.
    pub async fn move_to_worktree(
        &self,
        task_id: &str,
        change: Option<&str>,
    ) -> Result<Moved, ActError> {
        let before = self.change_spots(task_id, change).await?;
        let moving = self.moving_to_worktree(task_id, change);
        self.locking_for(task_id, &before, moving).await
    }

    async fn moving_to_worktree(
        &self,
        task_id: &str,
        change: Option<&str>,
    ) -> Result<Moved, ActError> {
        // Read again once the checkouts are held, as a move to Local is.
        let mut moving = self.change_spots(task_id, change).await?;
        moving.retain(Spot::holds);
        let mut on_it = HashSet::new();
        for spot in &moving {
            let now = read_checkout(&self.git, &spot.repository).await;
            let now = now.map_err(git_failed)?;
            if now.branch.as_ref() != Some(&spot.branch) {
                continue;
            }
            on_it.insert(spot.id.as_str());
            if !now.is_clean() {
                let files = &now.uncommitted;
                let why = format!(
                    "Moves to a worktree once {} {} committed.",
                    listed(files),
                    has(files)
                );
                return self.waits(spot, To::Worktree, why).await;
            }
        }
        for spot in &moving {
            let there = on_it.contains(spot.id.as_str());
            if let Some(waits) = self.out_of_checkout(spot, there).await? {
                return Ok(waits);
            }
        }
        Ok(Moved::Moved)
    }

    /// Moves one folder out of the checkout; what holds it, where something does.
    async fn out_of_checkout(&self, spot: &Spot, on_it: bool) -> Result<Option<Moved>, ActError> {
        let returns_to = self.returns_to_of(spot).await;
        // What the task made in the checkout and didn't commit goes with it, committed on its branch: untracked files never
        // hold a move, and the task's own aren't left behind.
        let made = if on_it {
            self.made_here(&spot.id, &spot.repository).await?
        } else {
            Vec::new()
        };
        if !made.is_empty() {
            self.commit_made(spot, &made).await?;
        }
        // Changed since it was read, as by an agent still writing there: git refuses the switch, and the move waits.
        let gave = give_back(&self.git, &spot.repository, &spot.branch, &returns_to).await;
        let gave = match gave.unwrap_or(GaveBack::Changes(Vec::new())) {
            GaveBack::Changes(_) => {
                let why = "Moves to a worktree once the checkout’s changes are committed.";
                let waits = self.waits(spot, To::Worktree, why.to_owned()).await;
                return waits.map(Some);
            }
            GaveBack::Overwrites(files) => {
                let why = format!(
                    "Moves to a worktree once {}, which git doesn’t track, {} moved or removed.",
                    listed(&files),
                    has(&files)
                );
                return self.waits(spot, To::Worktree, why).await.map(Some);
            }
            GaveBack::Back => "back",
            GaveBack::Moved => "moved",
        };
        let root = self.task_folder_of(spot).await?.join(&spot.binding_slug);
        let own = match &spot.change {
            None => root.clone(),
            Some(_) => {
                let mut named = root.as_os_str().to_owned();
                named.push(format!("-{}", spot.branch.replace('/', "-")));
                named.into()
            }
        };
        let worktree = self.free_folder(&own, &root).await;
        let added = restore_worktree(&self.git, &spot.repository, &worktree, &spot.branch);
        added.await.map_err(git_failed)?;
        let to = short_ref(&returns_to);
        let went = if gave == "back" {
            format!("On {}; your checkout is back on {to}.", spot.branch)
        } else {
            format!("On {}.", spot.branch)
        };
        let came = if made.is_empty() {
            String::new()
        } else {
            format!(
                " {}, which it made in your checkout and hadn’t committed, {} committed on {} and came with it.",
                listed(&made),
                has(&made),
                spot.branch
            )
        };
        let said = Said::new(
            format!("{}: carries on in a worktree", spot.name),
            format!("{went}{came}"),
        );
        let path = worktree.to_string_lossy().into_owned();
        let kept = move |_: &Writing<'_>| {
            Ok(Kept {
                set: set!("folders";
                    "kind" => None::<String>, "path" => path.clone(), "returns_to" => None::<String>, "returned_at" => None::<String>,
                    "moving_to" => None::<String>, "setup" => None::<String>
                ),
                fact: "folder.moved",
                payload: Some(fields! { "to" => "worktree", "path" => path, "gave" => gave }),
            })
        };
        self.keep(spot, kept, Some(said)).await?;
        Ok(None)
    }

    /// Keeps a move that waits for something other than the checkout, such as the lead's turn, said once.
    pub async fn wait_move(
        &self,
        task_id: &str,
        change: Option<&str>,
        to: To,
        why: &str,
    ) -> Result<(), ActError> {
        for spot in self.change_spots(task_id, change).await? {
            self.hold_move(&spot, Some(to), why, None).await?;
        }
        Ok(())
    }

    /// Calls off a move that waits: the change stays where it is.
    pub async fn drop_move(&self, task_id: &str) -> Result<(), ActError> {
        for spot in self.spots(task_id).await? {
            self.hold_move(&spot, None, "", None).await?;
        }
        Ok(())
    }
}

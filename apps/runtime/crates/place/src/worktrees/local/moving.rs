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
    switch_refused,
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

/// What keeps a task in a checkout it is to leave.
pub(super) enum Stays {
    /// Changes not committed there, which are the person's.
    Changes,
    /// Files git doesn't track there, which it would write over.
    Overwrites(Vec<String>),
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

/// Why a move waits over files git doesn't track in a checkout, which it won't switch over.
fn over_words(spot: &Spot, over: &[String]) -> String {
    format!(
        "Moves to Local once {}, which git doesn’t track in {}’s checkout, {} moved or removed.",
        listed(over),
        spot.name,
        has(over)
    )
}

/// The branch a task's checkout goes back to where none is kept: the one its work goes into.
fn base_of(spot: &Spot) -> &str {
    spot.toward.as_deref().unwrap_or(spot.default_base())
}

/// A worktree that moves, and the checkout it moves to, as it is.
struct Taking {
    spot: Spot,
    was: Checkout,
}

impl Taking {
    /// What the checkout goes back to once the task is done with it: what it is on; or, on the task's branch already, as a
    /// move cut short left it, what it was on then.
    fn goes_back_to(&self) -> &str {
        if self.was.branch.as_ref() == Some(&self.spot.branch) {
            let kept = self.spot.returns_to.as_deref();
            return kept.unwrap_or(base_of(&self.spot));
        }
        self.was.returns_to()
    }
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
        // Called off, a worktree has no checkout to give back.
        let forgets = to.is_none() && spot.kind == Kind::Worktree;
        let kept = move |_: &Writing<'_>| {
            Ok(Kept {
                set: set!("folders";
                    "moving_to" => to.map(|to| to.as_str().to_owned()), "returns_to" if forgets.then_some(None::<String>)
                ),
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
        git.made_by_althar(at).await;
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
    pub(super) async fn commit_made(&self, spot: &Spot, made: &[String]) -> Result<(), ActError> {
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
    ///
    /// What takes long, undoing what the worktree's setup started, comes before the checkout switches, and what the folder is
    /// now is kept as soon as it has: a launch after one that quit meanwhile finds the checkout as it was, or the task's,
    /// with what it goes back to.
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
        // One given back as a move out of it was cut short is in the checkout still, or in the worktree it was to have.
        self.carries_on(self.change_spots(task_id, change).await?)
            .await?;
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
            self.back_on_branch(spot).await?;
        }
        for spot in &moving {
            self.commit_left(spot).await?;
        }
        let taking = match self.takeable(moving, consent).await? {
            Ok(taking) => taking,
            Err(waits) => return Ok(waits),
        };
        // Asked of git before anything is torn down for nothing; asked again as each switches.
        for one in &taking {
            let (repository, branch) = (&one.spot.repository, &one.spot.branch);
            let over = switch_refused(&self.git, repository, branch).await;
            if !over.is_empty() {
                let why = over_words(&one.spot, &over);
                return self.waits(&one.spot, To::Checkout, why).await;
            }
        }
        // Each one's setup is stopped first, so nothing it starts comes up once it is torn down.
        let ids: Vec<String> = taking.iter().map(|one| one.spot.id.clone()).collect();
        let moves = self.takes(taking, task_id, change, consent);
        let ids = ids.iter().map(String::as_str);
        self.setups.while_they_go(ids, moves).await
    }

    /// Moves the worktrees that can be, their setups stopped.
    async fn takes(
        &self,
        mut taking: Vec<Taking>,
        task_id: &str,
        change: Option<&str>,
        consent: Option<&MoveConsent>,
    ) -> Result<Moved, ActError> {
        for one in &taking {
            self.keep_moving(one).await?;
        }
        // What each worktree's setup started outside it is undone, in it, before it goes. That has minutes: the person may
        // have used their checkout since, or called the move off.
        let mut torn = false;
        for one in &taking {
            torn |= self.tear_down(&one.spot).await?;
        }
        if torn {
            let mut now = self.change_spots(task_id, change).await?;
            now.retain(|spot| taking.iter().any(|one| one.spot.id == spot.id));
            if now.iter().any(|spot| spot.moving_to != Some(To::Checkout)) {
                return Ok(Moved::Waits("Stays in its worktree.".to_owned()));
            }
            taking = match self.takeable(now, consent).await? {
                Ok(taking) => taking,
                Err(waits) => return Ok(waits),
            };
            for one in &taking {
                if one.spot.returns_to.as_deref() != Some(one.goes_back_to()) {
                    self.keep_moving(one).await?;
                }
            }
        }
        if let Some(waits) = self.switch_all(&taking).await? {
            return Ok(waits);
        }
        for one in &taking {
            self.taken(one).await?;
        }
        // Then each worktree goes, its branch in the checkout now.
        for one in &taking {
            if let Some(stays) = self.let_go(&one.spot).await {
                self.say(&one.spot, stays).await?;
            }
        }
        Ok(Moved::Moved)
    }

    /// Keeps on a worktree's folder that it moves, and what its checkout goes back to, before anything of either changes:
    /// cut short, as Althar quits, the move is carried on by the next launch, from where it was.
    async fn keep_moving(&self, one: &Taking) -> Result<(), ActError> {
        let spot = &one.spot;
        let why = format!(
            "Moves to Local as {}’s checkout switches to {}.",
            spot.name, spot.branch
        );
        let returns_to = one.goes_back_to().to_owned();
        let kept = move |_: &Writing<'_>| {
            Ok(Kept {
                set: set!("folders"; "moving_to" => "checkout".to_owned(), "returns_to" => returns_to),
                fact: "folder.move_waits",
                payload: Some(fields! { "to" => "checkout", "why" => why }),
            })
        };
        self.keep(spot, kept, None).await
    }

    /// Says a checkout is the task's now, as it has switched.
    async fn taken(&self, one: &Taking) -> Result<(), ActError> {
        let spot = &one.spot;
        let returns_to = one.goes_back_to().to_owned();
        let said = Said::new(
            format!("{}: checked out {}", spot.name, spot.branch),
            format!(
                "It was on {}, and goes back when you settle this task.",
                short_ref(&returns_to)
            ),
        );
        let path = |path: &Path| path.to_string_lossy().into_owned();
        let (from, to) = (path(&spot.path), path(&spot.repository));
        let untracked = one.was.untracked.clone();
        let kept = move |_: &Writing<'_>| {
            Ok(Kept {
                set: set!("folders";
                    "kind" => "checkout".to_owned(), "path" => to, "returns_to" => returns_to.clone(),
                    "returned_at" => None::<String>, "moving_to" => None::<String>, "setup" => None::<String>
                ),
                fact: "folder.moved",
                // What git didn't track there as it was taken: the person's.
                payload: Some(fields! {
                    "to" => "checkout", "from" => from, "returnsTo" => returns_to, "untracked" => untracked
                }),
            })
        };
        self.keep(spot, kept, Some(said)).await
    }

    /// Puts a worktree a move cut short left detached back on its branch, unless its checkout has the branch already: its
    /// lead works on there until it moves. One detached at another commit is as its lead left it.
    async fn back_on_branch(&self, spot: &Spot) -> Result<(), ActError> {
        let git = &self.git;
        if spot.moving_to != Some(To::Checkout) || git.current_branch(&spot.path).await.is_some() {
            return Ok(());
        }
        if git.current_branch(&spot.repository).await.as_ref() == Some(&spot.branch) {
            return Ok(());
        }
        let head = git.commit_of(&spot.path, "HEAD").await;
        let tip = git.commit_of(&spot.path, &spot.branch).await;
        if head.map_err(git_failed)? == tip.map_err(git_failed)? {
            let on = self.switch(&spot.path, &[&spot.branch]).await;
            on.map_err(git_failed)?;
        }
        Ok(())
    }

    /// Whether each checkout can be taken, changing nothing: a task never takes one while it waits for another. Else what
    /// holds the move.
    async fn takeable(
        &self,
        moving: Vec<Spot>,
        consent: Option<&MoveConsent>,
    ) -> Result<Result<Vec<Taking>, Moved>, ActError> {
        let mut taking = Vec::new();
        for spot in moving {
            match self.can_take(&spot, consent).await? {
                Ok(was) => taking.push(Taking { spot, was }),
                Err(waits) => return Ok(Err(waits)),
            }
        }
        Ok(Ok(taking))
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
        let base = base_of(spot);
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
    async fn switch_all(&self, taking: &[Taking]) -> Result<Option<Moved>, ActError> {
        for (at, one) in taking.iter().enumerate() {
            let spot = &one.spot;
            let let_go = self.switch(&spot.path, &["--detach"]).await;
            let_go.map_err(git_failed)?;
            let Err(refused) = self.switch(&spot.repository, &[&spot.branch]).await else {
                continue;
            };
            let on = self.switch(&spot.path, &[&spot.branch]).await;
            on.map_err(git_failed)?;
            for Taking { spot, was } in taking.iter().take(at).rev() {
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
            let why = over_words(spot, &over);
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
        // One cut short as its checkout had gone back already: the worktree it was to have.
        self.carries_on(self.change_spots(task_id, change).await?)
            .await?;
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
        let why = match (self.leaves_checkout(spot, &made, Some(To::Worktree))).await? {
            None => return Ok(None),
            Some(Stays::Changes) => {
                "Moves to a worktree once the checkout’s changes are committed.".to_owned()
            }
            Some(Stays::Overwrites(files)) => format!(
                "Moves to a worktree once {}, which git doesn’t track, {} moved or removed.",
                listed(&files),
                has(&files)
            ),
        };
        self.waits(spot, To::Worktree, why).await.map(Some)
    }

    /// Moves one folder out of its checkout, which goes back to what it was on, to a worktree on the task's branch, with what
    /// it `made`, committed there by now; or what keeps it in the checkout, nothing changed.
    pub(super) async fn leaves_checkout(
        &self,
        spot: &Spot,
        made: &[String],
        moving_to: Option<To>,
    ) -> Result<Option<Stays>, ActError> {
        let returns_to = self.returns_to_of(spot).await;
        // Changed since it was read, as by an agent still writing there: git refuses the switch, and the move waits.
        let gave = give_back(&self.git, &spot.repository, &spot.branch, &returns_to).await;
        let gave = match gave.unwrap_or(GaveBack::Changes(Vec::new())) {
            GaveBack::Changes(_) => return Ok(Some(Stays::Changes)),
            GaveBack::Overwrites(files) => return Ok(Some(Stays::Overwrites(files))),
            GaveBack::Back => "back",
            GaveBack::Moved => "moved",
        };
        // Kept before the worktree is made: cut short here, the checkout is the person's, never taken for the task's still.
        let (to, moving_to) = (
            returns_to.clone(),
            moving_to.map(|to| to.as_str().to_owned()),
        );
        let went = move |writing: &Writing<'_>| {
            Ok(Kept {
                set: set!("folders"; "returned_at" => writing.timestamp()?, "moving_to" => moving_to),
                fact: "folder.returned",
                payload: Some(fields! { "to" => to, "moved" => gave == "moved" }),
            })
        };
        self.keep(spot, went, None).await?;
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
                listed(made),
                has(made),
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

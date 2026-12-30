//! A task's branch credited before it is sent (`creditBranch`, packages/runtime/src/connections/codeHosts/credit.ts): each
//! commit of it that is nowhere else yet made again as `credited_message` says.
//!
//! What was sent is never made again: Althar remembers each commit it makes again and what from, so it comes out the same
//! every time, and asks the remote where its branch is before pushing. Only the branch's own line of commits is made again;
//! what a merge brought in from elsewhere stays as it was. What was written and committed outside every turn of the task's
//! agents is the person's own, but for what Althar made itself and what has an agent's credit in it: it goes as they made it,
//! with no line of Althar's, and so do the commits it stands on, which couldn't be made again without it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_git::commits::{ALTHAR_EMAIL, OWN};
use althar_git::{Git, GitFailed};
use althar_kit::js::patterns;
use althar_record::rusqlite::Connection;
use althar_record::{Ledger, WriteError, sql};
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError, Reads};

use super::credit::{credited_message, is_credited};
use crate::worktrees::checkouts::midway_in;

patterns! {
    ADDRESS = new(r"<([^<>]*)>");
}

/// A commit Althar made again: the agent's, and Althar's of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub original: String,
    pub credited: String,
}

/// What Althar remembers of the commits it made again: what each original became, and that each credited one is done, kept
/// before anything is sent, so the same commit comes out the same way next time, signed or not, whatever the setting says
/// by then.
#[derive(Clone)]
pub struct Memory(Ledger);

fn made_of(
    connection: &Connection,
    commits: &[String],
) -> Result<HashMap<String, String>, ReadError> {
    let commits = serde_json::to_string(commits).unwrap_or_default();
    let sql = "SELECT original, credited FROM credited_commits WHERE original IN (SELECT value FROM json_each(?1))
        UNION SELECT credited, credited FROM credited_commits WHERE credited IN (SELECT value FROM json_each(?1))";
    let made = rows(connection, sql, [commits], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    Ok(made.into_iter().collect())
}

impl Memory {
    pub fn new(ledger: Ledger) -> Self {
        Self(ledger)
    }

    fn reads(&self) -> Reads {
        Reads::new(self.0.store().clone())
    }

    /// What Althar made of some of `commits`; nothing where the record couldn't be read.
    pub async fn recall(&self, commits: &[String]) -> HashMap<String, String> {
        let commits = commits.to_vec();
        let read = move |connection: &Connection| made_of(connection, &commits);
        let made = self.reads().run(Lane::Interactive, read).await;
        made.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read what commits were made again as");
            HashMap::new()
        })
    }

    /// What of a commit is on a branch: it, and what crediting made of it where it made it again; either may be what the
    /// branch has now.
    pub async fn as_credited(&self, commit: &str) -> Vec<String> {
        let mut all = vec![commit.to_owned()];
        let made = self.recall(&all).await.remove(commit);
        all.extend(made.filter(|made| made != commit));
        all
    }

    /// A commit, and what crediting made it from: the branch stays on that until it moves onto what was sent.
    pub async fn made_from(&self, commit: &str) -> Vec<String> {
        let mut all = vec![commit.to_owned()];
        let made = commit.to_owned();
        let read = move |connection: &Connection| {
            let sql = "SELECT original FROM credited_commits WHERE credited = ?1";
            rows(connection, sql, [made], |row| row.get::<_, String>(0))
        };
        let from = self.reads().run(Lane::Interactive, read).await;
        let from = from.unwrap_or_default();
        all.extend(from.into_iter().filter(|original| original != commit));
        all
    }

    /// Remembers what Althar made. Not remembered, it still goes.
    async fn remember(&self, made: Vec<Made>) {
        if made.is_empty() {
            return;
        }
        let kept = self.0.write(None, move |writing| {
            let at = writing.timestamp()?;
            for one in &made {
                writing.run(
                    sql!(
                        "INSERT INTO credited_commits (original, credited, made_at) VALUES (?1, ?2, ?3)
                        ON CONFLICT (original) DO NOTHING"
                    ),
                    [&one.original, &one.credited, &at],
                )?;
            }
            Ok::<_, WriteError>(())
        });
        if let Err(error) = kept.await {
            tracing::warn!(%error, "Could not keep what commits were made again as");
        }
    }
}

/// Whether the task's agents were at work at a time, in milliseconds. A commit both written and committed at any other is the
/// person's own, but for one Althar made itself and one with an agent's credit in it.
pub type InATurn = Arc<dyn Fn(i64) -> bool + Send + Sync>;

/// How a branch is credited.
#[derive(Clone)]
pub struct Crediting {
    pub git: Git,
    pub path: PathBuf,
    pub branch: String,
    /// Commits already sent, which stay as they are, with all before them: the remote's tip, the head last pushed.
    pub known: Vec<String>,
    pub co_author: bool,
    /// The names of the agents Althar runs.
    pub agents: Arc<[String]>,
    pub in_a_turn: InATurn,
    pub memory: Memory,
}

/// A commit of the branch's own line: what it stands on, and whether the person made it by hand.
struct InLine {
    commit: String,
    parent: Option<String>,
    /// Written and committed outside every turn, as crediting keeps both, until what else it may be was asked.
    by_hand: bool,
}

/// The commits of a branch's line that aren't elsewhere, each after what it stands on.
#[derive(Default)]
struct Line {
    listed: Vec<InLine>,
    at: HashMap<String, usize>,
}

impl Line {
    fn add(&mut self, one: InLine) {
        if !self.at.contains_key(&one.commit) {
            self.at.insert(one.commit.clone(), self.listed.len());
            self.listed.push(one);
        }
    }

    /// A commit and those of the line it stands on.
    fn under<'a>(&'a self, commit: &'a str) -> impl Iterator<Item = &'a InLine> {
        let of = |commit: &str| self.at.get(commit).map(|&at| &self.listed[at]);
        std::iter::successors(of(commit), move |one| of(one.parent.as_deref()?))
    }

    /// The person's own commits, and all they stand on.
    fn kept(&self) -> HashSet<String> {
        let by_hand = self.listed.iter().filter(|one| one.by_hand);
        let kept = by_hand.flat_map(|one| self.under(&one.commit));
        kept.map(|one| one.commit.clone()).collect()
    }
}

/// A branch credited: what `head` became, what was made again, and the move of the branch onto it once it went.
pub struct Credited {
    pub head: String,
    pub made: Vec<Made>,
    /// The branch's tip as it was read, and what that became.
    moves: Option<(String, String)>,
    by: Crediting,
}

impl Crediting {
    fn as_it_is(&self, head: String) -> Credited {
        Credited {
            head,
            made: Vec::new(),
            moves: None,
            by: self.clone(),
        }
    }

    /// What any other branch, tag or remote has is someone else's already, as what is known is.
    fn elsewhere(&self, known: &[String]) -> Vec<String> {
        let except = format!("--exclude={}", self.branch);
        let mut not = vec!["--not".to_owned(), except];
        not.extend(["--branches", "--remotes", "--tags"].map(str::to_owned));
        not.extend_from_slice(known);
        not
    }

    /// Adds the commits of the branch's own line up to `from` that are nowhere else.
    async fn add_line(&self, line: &mut Line, from: &str, not: &[String]) -> Result<(), GitFailed> {
        let mut args = vec!["rev-list", "--reverse", "--topo-order", "--first-parent"];
        args.extend(["--format=%H %at %ct %P", from]);
        args.extend(not.iter().map(String::as_str));
        for said in self.git.git(&self.path, args).await?.lines() {
            let mut said = said.split(' ');
            let commit = said.next().unwrap_or_default();
            // Git names each commit before what it was asked to say of it.
            if commit.is_empty() || commit == "commit" {
                continue;
            }
            let mut in_a_turn = || {
                let at = said.next().and_then(|at| at.parse::<i64>().ok());
                at.is_some_and(|at| (self.in_a_turn)(at * 1000))
            };
            let by_hand = !(in_a_turn() | in_a_turn());
            line.add(InLine {
                commit: commit.to_owned(),
                parent: said.next().map(str::to_owned),
                by_hand,
            });
        }
        Ok(())
    }

    /// Takes from the person what isn't theirs, though it was made outside every turn: what Althar made itself, and what has
    /// an agent's credit in it.
    async fn only_theirs(&self, line: &mut Line) -> Result<(), GitFailed> {
        let outside = line.listed.iter_mut().filter(|one| one.by_hand);
        let outside: Vec<&mut InLine> = outside.collect();
        let own = outside.iter().map(|one| format!("{OWN}{}", one.commit));
        let own: Vec<String> = own.collect();
        let own: Vec<&str> = own.iter().map(String::as_str).collect();
        let own = self.git.commits_of(&self.path, &own).await;
        for (one, own) in outside.into_iter().zip(own) {
            let record = self.git.commit_record(&self.path, &one.commit).await?;
            let is_althars = own.is_some() || record.author.email == ALTHAR_EMAIL;
            one.by_hand = !is_althars && !is_credited(&record.message, &self.agents);
        }
        Ok(())
    }

    /// Whether a commit made again is somewhere else already, as one sent is.
    async fn went(&self, commit: &str, not: &[String]) -> bool {
        let mut args = vec!["rev-list", "-n", "1", commit];
        args.extend(not.iter().map(String::as_str));
        let left = self.git.outcome(&self.path, args).await;
        left.is_ok() && left.stdout.is_empty()
    }

    async fn is_here(&self, commit: &str) -> bool {
        let found = self.git.commits_of(&self.path, &[commit]).await;
        found.first().is_some_and(Option::is_some)
    }

    /// The commits of a worktree's branch up to `head`, a commit on the branch or one from before it was credited that the
    /// person saw, that are nowhere else yet, made again credited, and remembered, without moving the branch: what `head`
    /// became, what was made, and a way to move the branch onto them once it is sent.
    ///
    /// Only the branch's own line is made again (its first parents); what a merge brought in keeps its commits. A commit
    /// sent before goes as it went; one remembered goes as it was made then; anything else is made from its tree, parents,
    /// people, dates and message alone, so it comes out the same again. A commit that making again would spoil (another
    /// encoding, a signed tag merged) leaves the whole branch as it is. So does a branch that isn't there.
    ///
    /// One the person made by hand stays as it is, with those it stands on; an agent's on top of it is still made again. Only
    /// where a copy of one of those went before must they go on it, as copies: the same files, people, dates and words. The
    /// branch moves onto those once they went, or it and the remote's would stay apart for good.
    pub async fn up_to(&self, head: &str) -> Result<Credited, GitFailed> {
        let (git, path) = (&self.git, self.path.as_path());
        let named = format!("refs/heads/{}", self.branch);
        let mut at = git.commits_of(path, &[&named, head]).await.into_iter();
        let (Some(Some(tip)), Some(Some(head))) = (at.next(), at.next()) else {
            return Ok(self.as_it_is(head.to_owned()));
        };
        let known: Vec<&str> = self.known.iter().map(String::as_str).collect();
        let known = git.commits_of(path, &known).await;
        let known: Vec<String> = known.into_iter().flatten().collect();
        let not = self.elsewhere(&known);
        let mut line = Line::default();
        self.add_line(&mut line, &head, &not).await?;
        self.add_line(&mut line, &tip, &not).await?;
        if line.listed.is_empty() {
            return Ok(self.as_it_is(head));
        }
        self.only_theirs(&mut line).await?;
        let listed: Vec<String> = line.listed.iter().map(|one| one.commit.clone()).collect();
        let remembered = self.memory.recall(&listed).await;
        let mut kept = line.kept();
        let by_hand = !kept.is_empty();
        let mut apart = false;
        for commit in &kept {
            if let Some(was) = remembered.get(commit)
                && was != commit
                && self.is_here(was).await
                && self.went(was, &not).await
            {
                kept = HashSet::new();
                apart = true;
                break;
            }
        }
        let sign = git.signs_commits(path).await;
        // Agents commit as the person; a commit made as anyone else came from elsewhere, and stays theirs.
        let person = git.outcome(path, ["var", "GIT_COMMITTER_IDENT"]).await;
        let person = match ADDRESS.exec::<2>(&person.stdout) {
            Some([_, Some(address)]) => address.to_lowercase(),
            _ => String::new(),
        };
        let mut became: HashMap<String, String> = HashMap::new();
        for one in &line.listed {
            let commit = &one.commit;
            if kept.contains(commit) {
                became.insert(commit.clone(), commit.clone());
                continue;
            }
            let record = git.commit_record(path, commit).await?;
            let parents = record.parents.iter();
            let parents: Vec<&str> = parents
                .map(|parent| became.get(parent).unwrap_or(parent).as_str())
                .collect();
            if let Some(was) = remembered.get(commit)
                && self.is_here(was).await
            {
                // One made on a copy of the person's commit that never went isn't sent: it is made again on their own.
                let fits = !by_hand
                    || git
                        .commit_record(path, was)
                        .await?
                        .parents
                        .first()
                        .map(String::as_str)
                        == parents.first().copied();
                if fits || self.went(was, &not).await {
                    became.insert(commit.clone(), was.clone());
                    continue;
                }
            }
            let mine = [&record.author, &record.committer];
            let mine = mine.iter().any(|by| by.email.to_lowercase() == person);
            let theirs = person.is_empty() || !mine;
            let message = if one.by_hand || theirs {
                record.message.clone()
            } else {
                credited_message(&record.message, self.co_author, &self.agents)
            };
            if message == record.message && record.parents.iter().eq(parents.iter()) {
                became.insert(commit.clone(), commit.clone());
                continue;
            }
            // Someone else's commit that would have to move, or one that making again would spoil: the branch goes as it is.
            // One Althar made itself, as a merge, moves, and so does any where the branch is apart from what went, or it would
            // stay so.
            let may_move = !theirs || record.author.email == ALTHAR_EMAIL || apart;
            if !may_move || record.keeps {
                return Ok(self.as_it_is(head));
            }
            // Signed again where git signs commits here, or where it was signed; never someone else's.
            let signed = !theirs && (sign || record.signed);
            let again = git.recommit(path, &record, &parents, &message, signed);
            let again = again.await?;
            became.insert(commit.clone(), again);
        }
        // What a commit became: itself where it wasn't made again, or was sent before.
        let of = |commit: &String| became.get(commit).unwrap_or(commit).clone();
        let made = listed.iter().filter(|commit| {
            became.get(*commit) != Some(*commit) && !remembered.contains_key(*commit)
        });
        let made = made.map(|commit| Made {
            original: commit.clone(),
            credited: of(commit),
        });
        let made: Vec<Made> = made.collect();
        self.memory.remember(made.clone()).await;
        let to = of(&tip);
        Ok(Credited {
            head: of(&head),
            made,
            moves: (to != tip).then_some((tip, to)),
            by: self.clone(),
        })
    }

    /// Moves the branch, only from the commit it is thought to be on.
    async fn moved(&self, from: &str, onto: &str) -> bool {
        let named = format!("refs/heads/{}", self.branch);
        let args = ["update-ref", "-m", "Althar: credit", &named, onto, from];
        self.git.outcome(&self.path, args).await.code == 0
    }

    async fn is_still(&self) -> bool {
        is_still(&self.git, &self.path, &self.branch).await
    }
}

/// Whether a worktree is still, on its branch, so moving the branch takes nothing from under it: no rebase, merge,
/// cherry-pick or revert under way, and HEAD the branch by name.
pub async fn is_still(git: &Git, path: &Path, branch: &str) -> bool {
    let on = git.outcome(path, ["symbolic-ref", "-q", "HEAD"]).await;
    if on.stdout != format!("refs/heads/{branch}") {
        return false;
    }
    let folder = ["rev-parse", "--absolute-git-dir"];
    let folder = git.outcome(path, folder).await;
    // Several commits' cherry-pick between two of them is under way too, whose abort would find HEAD moved.
    folder.code == 0 && midway_in(Path::new(&folder.stdout)).is_none()
}

impl Credited {
    /// Moves the branch onto its credited commits, only from the commit it was on when read. Where an agent committed
    /// meanwhile, its commits are credited onto what was sent, once; if the branch moves again, it stays, and the next send
    /// does it.
    pub async fn settle(&self) {
        let Some((tip, to)) = &self.moves else { return };
        let by = &self.by;
        if !by.is_still().await || by.moved(tip, to).await {
            return;
        }
        // An agent committed meanwhile: its commits go onto what was sent, as the next send would make them.
        let named = format!("refs/heads/{}", by.branch);
        let now = by.git.commits_of(&by.path, &[&named]).await;
        let Some(Some(now)) = now.into_iter().next() else {
            return;
        };
        let mut by = by.clone();
        by.known.push(self.head.clone());
        if let Ok(again) = by.up_to(&now).await
            && let Some((tip, to)) = &again.moves
            && by.is_still().await
        {
            by.moved(tip, to).await;
        }
    }
}

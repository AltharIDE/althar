//! What a card asks of git and the disk, apart from the store it is read from: a card is worked out on a reader, which
//! waits for neither. What it needs of them that isn't known yet is noted, answered once the reader is given back, and
//! the card worked out again with the answers, which it then finds here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use althar_git::Git;
use althar_git::forks::parent_remote;
use althar_git::remotes::Which;
use futures_util::StreamExt;

use super::on_git::{
    Against, Ahead, AskedAgainst, AskedAhead, AskedOfTrees, OnTrees, against, ahead, on_trees,
    there,
};
use super::unshipped::{Building, Shipping, Unshipped, nothing_built, unshipped};
use crate::thread::runnables::runs;
use althar_rt_place::host_places::{Connected, Host, host_of};
use althar_rt_place::worktrees::diffs::changed_files;
use althar_rt_store::evidence::Handed;

/// How many are asked at once: each may start git.
const AT_ONCE: usize = 8;

/// One question of git or the disk, with all it takes from the store.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Question {
    /// What its worktrees changed, and what merges here.
    Trees(AskedOfTrees),
    Against(AskedAgainst),
    Ahead(AskedAhead),
    Unshipped(Vec<Shipping>),
    NothingBuilt(Vec<Building>, Vec<Handed>),
    /// The commit a worktree is on.
    Head(PathBuf),
    /// The code host each repository is on, by its remotes, given the connections here.
    Hosts(Vec<Vec<String>>, Vec<Connected>),
    /// The files a worktree changed since a commit.
    Changed(PathBuf, String),
    /// Whether a worktree's commit is in the branch its work goes into, here or as its remote has it.
    IsIn {
        path: PathBuf,
        root: PathBuf,
        branch: String,
    },
    /// The command a repository runs by from a folder, or from another where that isn't there, in a folder of it.
    Runs {
        root: PathBuf,
        instead: PathBuf,
        within: Option<String>,
    },
    /// The branches a plan offers to work toward.
    Toward(Repository),
    /// Which folder a checkout is, whatever names it.
    Checkout(PathBuf),
    /// Whether a worktree has commits of a branch beneath it that weren't sent there.
    Carries {
        path: PathBuf,
        branch: String,
        sent: Option<String>,
    },
}

/// A repository here, and where work in it goes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Repository {
    pub root: PathBuf,
    pub base: Option<String>,
    /// Its work goes to the repository it was forked from.
    pub upstream: bool,
}

/// What was answered.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Trees(OnTrees),
    Against(Option<Against>),
    /// None where git failed.
    Ahead(Option<Ahead>),
    Unshipped(Unshipped),
    NothingBuilt(bool),
    Head(Option<String>),
    Hosts(Vec<Option<Host>>),
    /// Their paths, none where git failed.
    Changed(Vec<String>),
    Runs(Option<String>),
    /// Its default branch, and those of its remote.
    Toward(String, Vec<String>),
    Checkout(String),
    Is(bool),
}

#[derive(Default)]
struct Held {
    answers: HashMap<Question, Answer>,
    wanted: Vec<Question>,
}

/// What was answered so far of what a read's cards ask, and what they asked that wasn't.
#[derive(Default)]
pub struct Asked {
    held: Mutex<Held>,
    /// Nothing asked is to be answered: a card is worked out from the record alone.
    quiet: bool,
}

impl Asked {
    /// Asks nothing: each question finds what stands where git and the disk say nothing.
    pub fn nothing() -> Self {
        Self {
            quiet: true,
            ..Self::default()
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The answer to a question, or none yet, when it is noted.
    fn of(&self, question: Question) -> Option<Answer> {
        if self.quiet {
            return None;
        }
        let mut held = self.held();
        let answer = held.answers.get(&question).cloned();
        if answer.is_none() && !held.wanted.contains(&question) {
            held.wanted.push(question);
        }
        answer
    }

    pub fn trees(&self, asked: AskedOfTrees) -> OnTrees {
        match self.of(Question::Trees(asked)) {
            Some(Answer::Trees(said)) => said,
            _ => OnTrees::default(),
        }
    }

    pub fn against(&self, asked: AskedAgainst) -> Option<Against> {
        match self.of(Question::Against(asked)) {
            Some(Answer::Against(said)) => said,
            _ => None,
        }
    }

    pub fn ahead(&self, asked: AskedAhead) -> Option<Ahead> {
        match self.of(Question::Ahead(asked)) {
            Some(Answer::Ahead(said)) => said,
            _ => None,
        }
    }

    pub fn unshipped(&self, worktrees: Vec<Shipping>) -> Unshipped {
        match self.of(Question::Unshipped(worktrees)) {
            Some(Answer::Unshipped(said)) => said,
            _ => Unshipped::default(),
        }
    }

    pub fn nothing_built(&self, worktrees: Vec<Building>, pictures: Vec<Handed>) -> bool {
        matches!(
            self.of(Question::NothingBuilt(worktrees, pictures)),
            Some(Answer::NothingBuilt(true))
        )
    }

    pub fn head(&self, path: PathBuf) -> Option<String> {
        match self.of(Question::Head(path)) {
            Some(Answer::Head(said)) => said,
            _ => None,
        }
    }

    pub fn hosts(&self, remotes: Vec<Vec<String>>, here: Vec<Connected>) -> Vec<Option<Host>> {
        match self.of(Question::Hosts(remotes, here)) {
            Some(Answer::Hosts(said)) => said,
            _ => Vec::new(),
        }
    }

    pub fn changed(&self, path: PathBuf, since: String) -> Vec<String> {
        match self.of(Question::Changed(path, since)) {
            Some(Answer::Changed(said)) => said,
            _ => Vec::new(),
        }
    }

    pub fn runs(&self, root: PathBuf, instead: PathBuf, within: Option<String>) -> Option<String> {
        let question = Question::Runs {
            root,
            instead,
            within,
        };
        match self.of(question) {
            Some(Answer::Runs(said)) => said,
            _ => None,
        }
    }

    pub fn toward(&self, repository: Repository) -> (String, Vec<String>) {
        let default = repository.base.clone().unwrap_or_else(|| "main".to_owned());
        match self.of(Question::Toward(repository)) {
            Some(Answer::Toward(base, branches)) => (base, branches),
            // As its record alone has it.
            _ => (default, Vec::new()),
        }
    }

    pub fn checkout(&self, path: PathBuf) -> String {
        let named = path.to_string_lossy().into_owned();
        match self.of(Question::Checkout(path)) {
            Some(Answer::Checkout(key)) => key,
            _ => named,
        }
    }

    /// Whether a question of yes or no was answered yes.
    pub fn is(&self, question: Question) -> bool {
        matches!(self.of(question), Some(Answer::Is(true)))
    }

    /// What was asked and isn't answered yet, asked no more.
    pub fn wanted(&self) -> Vec<Question> {
        std::mem::take(&mut self.held().wanted)
    }

    /// Answers them.
    pub async fn answer(&self, git: &Git, wanted: Vec<Question>) {
        let answers = futures_util::stream::iter(wanted.into_iter().map(async |question| {
            let answer = answer(git, &question).await;
            (question, answer)
        }));
        let answers: Vec<_> = answers.buffer_unordered(AT_ONCE).collect().await;
        self.held().answers.extend(answers);
    }
}

async fn answer(git: &Git, question: &Question) -> Answer {
    match question {
        Question::Trees(asked) => Answer::Trees(on_trees(git, asked).await),
        Question::Against(asked) => Answer::Against(against(git, asked).await),
        Question::Ahead(asked) => Answer::Ahead(ahead(git, asked).await.ok()),
        Question::Unshipped(worktrees) => Answer::Unshipped(unshipped(git, worktrees).await),
        Question::NothingBuilt(worktrees, pictures) => {
            Answer::NothingBuilt(nothing_built(git, worktrees, pictures).await)
        }
        Question::Head(path) => Answer::Head(git.commit_of(path, "HEAD").await.ok()),
        Question::Hosts(remotes, here) => {
            let mut hosts = Vec::new();
            for remotes in remotes {
                hosts.push(host_of(git, here, remotes).await);
            }
            Answer::Hosts(hosts)
        }
        Question::Changed(path, since) => {
            let files = changed_files(git, path, since).await.unwrap_or_default();
            Answer::Changed(files.into_iter().map(|file| file.path).collect())
        }
        Question::IsIn { path, root, branch } => {
            let head = git.commit_of(path, "HEAD").await.unwrap_or_default();
            let is_in = !head.is_empty() && git.in_branch_or_its_remote(root, &head, branch).await;
            Answer::Is(is_in)
        }
        Question::Runs {
            root,
            instead,
            within,
        } => {
            let (root, instead, within) = (root.clone(), instead.clone(), within.clone());
            let read = move || runs(&root, &instead, within.as_deref());
            Answer::Runs(tokio::task::spawn_blocking(read).await.ok().flatten())
        }
        Question::Toward(repository) => {
            let (base, branches) = toward(git, repository).await;
            Answer::Toward(base, branches)
        }
        Question::Checkout(path) => Answer::Checkout(checkout(path.clone()).await),
        Question::Carries { path, branch, sent } => {
            Answer::Is(carries(git, path, branch, sent.as_deref()).await)
        }
    }
}

/// Where a task starts in a repository (`startOf`, workspace/projects/startsFrom.ts) that works toward no branch of its
/// own, and its remote's branches.
async fn toward(git: &Git, repository: &Repository) -> (String, Vec<String>) {
    let root = repository.root.as_path();
    let mut upstream = None;
    if repository.upstream {
        let remotes = git
            .named_remotes(root, Which::Fetch)
            .await
            .unwrap_or_default();
        let fork = git.forks().fork_of(&remotes);
        upstream = parent_remote(fork.as_ref()).map(str::to_owned);
    }
    let (remote, base) = match upstream {
        Some(remote) => {
            let base = git.default_branch(root, &remote).await;
            (remote, base)
        }
        None => {
            let base = repository.base.as_deref().unwrap_or("main");
            ("origin".to_owned(), base.to_owned())
        }
    };
    let branches = git.remote_branches(root, &remote, &base).await;
    (base, branches)
}

/// Whether where a worktree and the branch beneath it met is past what was last sent of that branch. Where git can't say it
/// does: nothing that may wait for Ship goes up on a read that failed.
async fn carries(git: &Git, path: &Path, branch: &str, sent: Option<&str>) -> bool {
    if !there(path).await {
        return false;
    }
    let beneath = format!("refs/heads/{branch}");
    let met = match git.git(path, &["merge-base", "HEAD", &beneath]).await {
        Ok(met) => met,
        // Two histories that never met; one git can't walk whole is no answer, which it says.
        Err(failed) if failed.code == Some(1) && failed.stderr.is_empty() => return false,
        Err(_) => return true,
    };
    match sent {
        None => true,
        Some(sent) => git
            .commits_ahead(path, sent, met.trim())
            .await
            .map_or(true, |ahead| ahead > 0),
    }
}

/// A checkout as the folder it is, whatever path names it, so the same folder added to two projects, or by a link or in
/// another case, is one; its own path where it isn't there.
async fn checkout(path: PathBuf) -> String {
    let named = path.to_string_lossy().into_owned();
    tokio::task::spawn_blocking(move || std::fs::canonicalize(path))
        .await
        .ok()
        .and_then(Result::ok)
        .map_or(named, |real| real.to_string_lossy().into_owned())
}

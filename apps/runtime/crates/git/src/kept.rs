//! What git says of commits, kept while it can't have changed (packages/runtime/src/kit/git/git.ts, `keptByStamp` and
//! `keptByIds`): the commits names are on, under a stamp of the files they are read from (`ref_stamps`), and what is told
//! of commits by their ids alone, for good.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::watch;

use crate::failure::GitFailed;
use crate::js;
use crate::ref_stamps::{history_whole, index_stamp_of, is_id, ref_stamp};
use crate::runner::{Git, Run};
use crate::stands_on::{Look, LookFailed};

/// How many answers about the commits names are on are kept, before the oldest go.
const KEPT_BY_STAMP: usize = 2_000;

/// How many answers about commits by their ids are kept, before the oldest go.
pub const KEPT_BY_IDS: usize = 4096;

/// The commit each name asked about is on, in their order.
type Commits = Vec<Option<String>>;

/// What is being asked of git now, as those who asked meanwhile wait for it.
type Going = watch::Receiver<Option<Result<Commits, GitFailed>>>;

/// What git said that still holds, for a runtime.
#[derive(Default)]
pub(crate) struct Kept {
    /// Answers about names, each with the stamp it stood on: most reads find their refs unmoved.
    commits: Mutex<Newest<(String, Commits)>>,
    /// Those being answered now, by their stamp: the board and the home asking for the same at once start git once.
    going: Mutex<HashMap<String, Going>>,
    by_ids: Mutex<Newest<Said>>,
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Values by key, the newest so many of them.
struct Newest<T> {
    values: HashMap<String, (u64, T)>,
    order: BTreeMap<u64, String>,
    next: u64,
}

impl<T> Default for Newest<T> {
    fn default() -> Self {
        Self {
            values: HashMap::new(),
            order: BTreeMap::new(),
            next: 0,
        }
    }
}

impl<T> Newest<T> {
    fn get(&self, key: &str) -> Option<&T> {
        self.values.get(key).map(|(_, value)| value)
    }

    /// Keeps a value, the newest there is; past `most` of them, the oldest goes.
    fn keep(&mut self, key: String, value: T, most: usize) {
        self.next += 1;
        if let Some((was, _)) = self.values.insert(key.clone(), (self.next, value)) {
            self.order.remove(&was);
        }
        self.order.insert(self.next, key);
        if self.values.len() > most
            && let Some((_, oldest)) = self.order.pop_first()
        {
            self.values.remove(&oldest);
        }
    }
}

/// An answer about commits named by their ids.
#[derive(Clone)]
pub(crate) enum Said {
    /// Whether one is under the other.
    Under(bool),
    /// How many commits one has that the other doesn't.
    Count(u64),
    /// Those commits, in lines.
    Log(String),
}

/// An answer that can be kept by ids: what is kept of it, none where git couldn't say, and the answer back.
trait KeptByIds: Sized {
    fn said(&self) -> Option<Said>;
    fn from_said(said: &Said) -> Option<Self>;
}

/// Whether git says one is under the other: yes, no, or none where it couldn't say.
impl KeptByIds for Option<bool> {
    fn said(&self) -> Option<Said> {
        self.map(Said::Under)
    }

    fn from_said(said: &Said) -> Option<Self> {
        match said {
            Said::Under(under) => Some(Some(*under)),
            _ => None,
        }
    }
}

impl KeptByIds for u64 {
    fn said(&self) -> Option<Said> {
        Some(Said::Count(*self))
    }

    fn from_said(said: &Said) -> Option<Self> {
        match said {
            Said::Count(count) => Some(*count),
            _ => None,
        }
    }
}

impl KeptByIds for String {
    fn said(&self) -> Option<Said> {
        Some(Said::Log(self.clone()))
    }

    fn from_said(said: &Said) -> Option<Self> {
        match said {
            Said::Log(log) => Some(log.clone()),
            _ => None,
        }
    }
}

/// Takes an answer off those being asked for as whoever asks git for it ends, or leaves.
struct Asking<'a> {
    git: &'a Git,
    named: &'a str,
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        lock(&self.git.shared.kept.going).remove(self.named);
    }
}

/// Whether a revision is one name, as git can be asked about on its input: `^[^\s^:]+$`.
fn is_one_name(revision: &str) -> bool {
    !revision.is_empty() && !revision.contains(|c| js::is_space(c) || matches!(c, '^' | ':'))
}

/// The commits `git cat-file --batch-check` gave for the names asked about, a line each: its commit, or the name and why
/// there is none (`missing`, `ambiguous`).
pub fn commits_in(revisions: &[&str], named: &[&str], output: &str) -> Vec<Option<String>> {
    let commits: HashMap<&str, &str> = named.iter().copied().zip(output.split('\n')).collect();
    revisions
        .iter()
        .map(|revision| {
            let commit = commits.get(revision)?;
            let is_id = (40..=64).contains(&commit.len())
                && commit
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
            is_id.then(|| (*commit).to_owned())
        })
        .collect()
}

/// Reads files off the thread that asks.
async fn off_thread<T: Send + 'static>(
    look: impl FnOnce() -> T + Send + 'static,
) -> Result<T, LookFailed> {
    tokio::task::spawn_blocking(look)
        .await
        .map_err(|_| LookFailed)
}

impl Git {
    /// The commit each of `revisions` names, in one git process: none for one git doesn't know here, or that isn't one
    /// name. They go to git as its input, never as arguments, so none is read as an option.
    pub async fn commits_of(&self, cwd: &Path, revisions: &[&str]) -> Vec<Option<String>> {
        let named: Vec<&str> = revisions
            .iter()
            .copied()
            .filter(|revision| is_one_name(revision))
            .collect();
        if named.is_empty() {
            return vec![None; revisions.len()];
        }
        let ask = |git: Self| {
            let named = &named;
            async move {
                let asked: String = named
                    .iter()
                    .flat_map(|revision| [*revision, "^{commit}\n"])
                    .collect();
                let run = Run::new(["cat-file", "--batch-check=%(objectname)"]).reading(asked);
                let output = git.run(cwd, run).await?;
                Ok(commits_in(revisions, named, &output))
            }
        };
        let mut key = cwd.to_string_lossy().into_owned();
        for revision in revisions {
            key.push('\0');
            key.push_str(revision);
        }
        // Where git couldn't answer (it timed out, or couldn't start), no commits this once: nothing is kept, and the
        // next read asks again. What git did answer is kept, a name it said is missing too, until the refs move.
        self.kept_by_stamp(key, cwd, &named, ask)
            .await
            .unwrap_or_else(|error| {
                // Read as commits git doesn't know, until the next read: said, so a failure isn't hidden.
                tracing::warn!(error = %error, folder = %cwd.display(), "Git did not say which commits names are on");
                vec![None; revisions.len()]
            })
    }

    /// What `ask` answers, kept under the stamp it stood on; a failure is never kept.
    async fn kept_by_stamp<Fut>(
        &self,
        key: String,
        cwd: &Path,
        named: &[&str],
        ask: impl Fn(Self) -> Fut,
    ) -> Result<Commits, GitFailed>
    where
        Fut: Future<Output = Result<Commits, GitFailed>>,
    {
        let looked: (PathBuf, Vec<String>) = (
            cwd.to_owned(),
            named.iter().map(|name| (*name).to_owned()).collect(),
        );
        let stamp_of = move || {
            let (cwd, named) = looked.clone();
            off_thread(move || ref_stamp(&cwd, &named))
        };
        let Ok(Some(stamp)) = stamp_of().await else {
            return ask(self.clone()).await;
        };
        // Its answer stands on its stamp, whoever asks git for it: an answer worked out from it holds while the stamp
        // does.
        let again = move || {
            let now = stamp_of();
            async move { Ok(now.await?.unwrap_or_default()) }
        };
        self.notes()
            .look(Look::new(format!("refs {key}"), stamp.clone(), again));
        // Where git couldn't answer, what is made of the commits it gave none of isn't kept.
        let quietly = async || {
            let said = ask(self.noting(self.notes().unnoted())).await;
            if said.is_err() {
                self.notes().unsure("git failed");
            }
            said
        };
        let asking = format!("{key}\n{stamp}");
        let (answer, under) = {
            let kept = &self.shared.kept;
            if let Some((was, commits)) = lock(&kept.commits).get(&key)
                && *was == stamp
            {
                return Ok(commits.clone());
            }
            let mut going = lock(&kept.going);
            match going.get(&asking) {
                Some(under) => (None, Some(under.clone())),
                None => {
                    let (answer, under) = watch::channel(None);
                    going.insert(asking.clone(), under);
                    (Some(answer), None)
                }
            }
        };
        let Some(answer) = answer else {
            // Asked again while it is being answered: that answer, or its failure; where whoever asked left before
            // either, its own.
            let said = match under {
                Some(mut under) => under
                    .wait_for(Option::is_some)
                    .await
                    .ok()
                    .and_then(|said| said.clone()),
                None => None,
            };
            return match said {
                Some(said) => {
                    if said.is_err() {
                        self.notes().unsure("git failed");
                    }
                    said
                }
                None => quietly().await,
            };
        };
        let taken = Asking {
            git: self,
            named: &asking,
        };
        let said = quietly().await;
        if let Ok(commits) = &said {
            let kept = (stamp, commits.clone());
            lock(&self.shared.kept.commits).keep(key, kept, KEPT_BY_STAMP);
        }
        drop(taken);
        answer.send_replace(Some(said.clone()));
        said
    }

    /// A worktree's index file as the file system has it now: which file it is, its size and when it was written. Git
    /// writes it anew, by renaming a new file over it, whenever anything is staged, so any of that changes this. Empty
    /// where it can't be read.
    pub async fn index_stamp(&self, worktree: &Path) -> String {
        let at = worktree.to_owned();
        let stamp = move || {
            let at = at.clone();
            off_thread(move || index_stamp_of(&at))
        };
        let Ok(said) = stamp().await else {
            self.notes().unsure("an index's stamp");
            return String::new();
        };
        let key = format!("index {}", worktree.display());
        self.notes().look(Look::new(key, said.clone(), stamp));
        said
    }

    /// What git says of commits named by their ids alone: which is under which, and what one has that another doesn't. In
    /// a repository with its whole history, two commits it has answer the same for good, so it is asked once, and a card
    /// standing on it is kept as any other (`stands_on`) rather than worked out again, with git started for it, on every
    /// read. Not where the history is shallow, whose answers change as a fetch deepens it; not where a name could move (a
    /// branch, HEAD); and never what git failed to say, as of a commit not fetched yet: those are asked each time, and the
    /// answer waiting on them isn't kept.
    async fn kept_by_ids<T: KeptByIds, Fut>(
        &self,
        cwd: &Path,
        key: &[&str],
        ask: impl FnOnce(Self) -> Fut,
    ) -> Result<T, GitFailed>
    where
        Fut: Future<Output = Result<T, GitFailed>>,
    {
        let mut named = cwd.to_string_lossy().into_owned();
        for part in key {
            named.push('\0');
            named.push_str(part);
        }
        let by_ids = &self.shared.kept.by_ids;
        if let Some(was) = lock(by_ids).get(&named).and_then(T::from_said) {
            return Ok(was);
        }
        // Asked of git outright, as any other question, where the history is shallow: what waits on it isn't kept.
        let at = cwd.to_owned();
        if off_thread(move || history_whole(&at)).await != Ok(true) {
            return ask(self.clone()).await;
        }
        let answer = ask(self.noting(self.notes().unnoted()))
            .await
            .inspect_err(|_| self.notes().unsure("git failed"))?;
        match answer.said() {
            Some(said) => lock(by_ids).keep(named, said, KEPT_BY_IDS),
            None => self.notes().unsure("git could not say"),
        }
        Ok(answer)
    }

    /// Whether git says `commit` is `under` or behind it: yes, no, or none where it couldn't say, as of a commit it
    /// hasn't got.
    async fn ancestry(&self, cwd: &Path, commit: &str, under: &str) -> Option<bool> {
        let args = ["merge-base", "--is-ancestor", commit, under];
        match self.outcome(cwd, args).await.code {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }

    /// Whether `commit` is `under` or behind it: false where git can't say. Kept where both are ids and the history is
    /// whole, and only git's own yes or no, never a failure read as no.
    pub async fn is_under(&self, cwd: &Path, commit: &str, under: &str) -> bool {
        if !(is_id(commit) && is_id(under)) {
            return self.ancestry(cwd, commit, under).await == Some(true);
        }
        let ask =
            |git: Self| async move { Ok::<_, GitFailed>(git.ancestry(cwd, commit, under).await) };
        self.kept_by_ids(cwd, &["under", commit, under], ask).await == Ok(Some(true))
    }

    /// Whether `commit` is in `branch`: here, or as its remote has it, as last fetched (the branch it follows, else the
    /// remote's branch of that name). Merged on its host counts as merged, whether or not this computer has pulled since:
    /// a host merges a pull request, or work goes up from another computer, and the person's own copy of the branch is
    /// behind until they pull.
    pub async fn in_branch_or_its_remote(&self, cwd: &Path, commit: &str, branch: &str) -> bool {
        let here = format!("refs/heads/{branch}");
        if self.is_under(cwd, commit, &here).await {
            return true;
        }
        let args = ["for-each-ref", "--format=%(upstream)", &here];
        let followed = self.outcome(cwd, args).await;
        let theirs = if followed.is_ok() && followed.stdout.starts_with("refs/remotes/") {
            followed.stdout
        } else {
            match self.remote_of(cwd, branch).await {
                Some(remote) => format!("refs/remotes/{remote}/{branch}"),
                None => return false,
            }
        };
        self.is_under(cwd, commit, &theirs).await
    }

    /// How many commits `head` has that `base` doesn't: kept where both are ids and the history is whole.
    pub async fn count_between(
        &self,
        cwd: &Path,
        base: &str,
        head: &str,
    ) -> Result<u64, GitFailed> {
        if !(is_id(base) && is_id(head)) {
            return self.commits_ahead(cwd, base, head).await;
        }
        let ask = |git: Self| async move { git.commits_ahead(cwd, base, head).await };
        self.kept_by_ids(cwd, &["count", base, head], ask).await
    }

    /// The commits `head` has that `base` doesn't, oldest first, one line each in `format`: kept as `count_between` is.
    pub async fn log_between(
        &self,
        cwd: &Path,
        base: &str,
        head: &str,
        format: &str,
    ) -> Result<String, GitFailed> {
        let (shown, range) = (format!("--format={format}"), format!("{base}..{head}"));
        let args = ["log", "--reverse", &shown, &range];
        if !(is_id(base) && is_id(head)) {
            return self.git(cwd, args).await;
        }
        let ask = |git: Self| async move { git.git(cwd, args).await };
        self.kept_by_ids(cwd, &["log", base, head, format], ask)
            .await
    }

    /// How many commits `head` has that a base doesn't.
    pub async fn commits_ahead(
        &self,
        cwd: &Path,
        base: &str,
        head: &str,
    ) -> Result<u64, GitFailed> {
        let range = format!("{base}..{head}");
        let args = ["rev-list", "--count", &range];
        let said = self.git(cwd, args).await?;
        said.parse()
            .map_err(|_| GitFailed::telling(&args, cwd, format!("a count git wrote: {said}")))
    }

    /// Whether `commit` is the worktree's head or behind it.
    pub async fn on_head(&self, cwd: &Path, commit: &str) -> bool {
        self.git(cwd, ["merge-base", "--is-ancestor", commit, "HEAD"])
            .await
            .is_ok()
    }
}

//! What git said of tasks' worktrees, kept while each looks the same, so a screen read again starts no git where nothing
//! moved (`keeper` and `worktreeFacts`, packages/runtime/src/read/queries/worktrees.ts; `keptIn`, workflow/changes/
//! shipping.ts; `keptCards`, read/queries/cards.ts).
//!
//! Each fact is kept by what it follows from, its key: the commits of the worktree's head and of the refs it is read
//! against, which `Git` keeps itself while their files are untouched, and for the files a task changed, the index as git
//! last wrote it and the lead's tool calls. A file changed by hand and not staged shows at the next commit, stage or tool
//! call, or as the person looks (`fresh`). And each question's whole answer is kept with what it stands on
//! ([`althar_git::stands_on`]), given out again while all of that says the same, for `KEPT_FOR` at most. Nothing that acts
//! goes by what is kept: it reads afresh ([`crate::Queries::read_afresh`]).

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_git::Git;
use althar_git::stands_on::{Look, Seen, StandsOn, holds};
use althar_wire::generated::ChangedFile;
use tokio::sync::watch;

use super::asked::{Answer, Question};
use super::on_git::{Against, Landed};
use super::unshipped::Unshipped;
use crate::looked::KEPT_FOR;

/// How many questions' answers are kept, before the oldest go: more than any screen's cards ask.
const ANSWERS: usize = 4_000;

/// How many screens' last questions are kept.
const SCREENS: usize = 500;

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The task a worktree is for: what is kept of it goes as its task leaves the screens, and a folder a later task reuses
/// isn't taken for the earlier one's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Owner {
    pub task_id: String,
    pub project_id: String,
}

struct Fact<A> {
    owner: Owner,
    key: String,
    value: A,
    time: u64,
}

type Facts<A> = Arc<Mutex<HashMap<PathBuf, Fact<A>>>>;

/// One kind of fact about worktrees, by path: the same key, the same fact, without asking git. A failure isn't kept.
pub struct Keeper<A> {
    named: &'static str,
    kept: Facts<A>,
    times: AtomicU64,
}

/// Which time a path's fact was worked out: an answer made of it holds while it is the same one, and not once it is worked
/// out again, as a person looking reads it afresh, or let go of.
fn time_of<A>(kept: &Facts<A>, path: &Path) -> String {
    let kept = lock(kept);
    kept.get(path)
        .map_or_else(String::new, |fact| fact.time.to_string())
}

impl<A: Clone + Send + 'static> Keeper<A> {
    fn new(named: &'static str) -> Self {
        Self {
            named,
            kept: Arc::default(),
            times: AtomicU64::new(0),
        }
    }

    /// What is kept of `path` for `key`, else what `work` says with the git it is given, kept; `fresh` works it out
    /// whatever is kept.
    pub async fn of<E>(
        &self,
        git: &Git,
        (path, owner): (&Path, &Owner),
        key: String,
        fresh: bool,
        work: impl AsyncFnOnce(&Git) -> Result<A, E>,
    ) -> Result<A, E> {
        let found = {
            let kept = lock(&self.kept);
            let fact = kept.get(path);
            fact.filter(|fact| !fresh && fact.key == key && fact.owner == *owner)
                .map(|fact| fact.value.clone())
        };
        let value = match found {
            Some(value) => value,
            None => {
                // Its answer stands on its key, whoever asks git for it; where git can't tell, what is made of that isn't
                // kept.
                let value = work(&git.noting(git.notes().unnoted()))
                    .await
                    .inspect_err(|_| git.notes().unsure("git failed"))?;
                let fact = Fact {
                    owner: owner.clone(),
                    key,
                    value: value.clone(),
                    time: self.times.fetch_add(1, Ordering::Relaxed) + 1,
                };
                lock(&self.kept).insert(path.to_owned(), fact);
                value
            }
        };
        let (kept, looked) = (self.kept.clone(), path.to_owned());
        let said = time_of(&self.kept, path);
        let again = move || {
            let now = time_of(&kept, &looked);
            async move { Ok(now) }
        };
        let look = format!("kept {} {}", self.named, path.display());
        git.notes().look(Look::new(look, said, again));
        Ok(value)
    }

    fn forget(&self, gone: &impl Fn(&Owner) -> bool) {
        lock(&self.kept).retain(|_, fact| !gone(&fact.owner));
    }
}

/// What git said of the worktrees here, a kind of fact each.
pub struct Trees {
    /// Where a worktree's branch meets its default branch, and how many commits it has since.
    pub forks: Keeper<(String, u64)>,
    /// The files a task changed in it.
    pub files: Keeper<Arc<Vec<ChangedFile>>>,
    /// Where its head landed: here, only on its remote, or neither.
    pub landed: Keeper<Option<Landed>>,
    /// How its head stands against its pull request's.
    pub against: Keeper<Against>,
    /// Its commits in no pull request yet.
    pub unshipped: Keeper<Option<Unshipped>>,
    /// By a worktree whose branch was last read as written again after it went up, what more its unshipped follows from.
    again: Mutex<HashMap<PathBuf, Vec<String>>>,
    /// Where each worktree was, by its path and its branch, when its remote last said where that branch is.
    asked_remotes: AskedRemotes,
}

type AskedRemotes = Arc<Mutex<HashMap<(PathBuf, String), String>>>;

fn asked_at(asked: &AskedRemotes, of: &(PathBuf, String)) -> String {
    lock(asked).get(of).cloned().unwrap_or_default()
}

impl Trees {
    /// Whether a branch's remote said where the branch is while its worktree was at `head`. What is worked out from it
    /// stands on it: one under way as the remote says it isn't kept past that.
    pub fn remote_asked(&self, git: &Git, path: &Path, branch: &str, head: &str) -> bool {
        let of = (path.to_owned(), branch.to_owned());
        let at = asked_at(&self.asked_remotes, &of);
        let asked = at == head;
        let look = format!("remote asked {} {branch}", path.display());
        let remotes = self.asked_remotes.clone();
        let again = move || {
            let now = asked_at(&remotes, &of);
            async move { Ok(now) }
        };
        git.notes().look(Look::new(look, at, again));
        asked
    }

    pub(super) fn written_again(&self, path: &Path) -> Vec<String> {
        lock(&self.again).get(path).cloned().unwrap_or_default()
    }

    pub(super) fn now_written_again(&self, path: &Path, follows: Vec<String>) {
        let mut again = lock(&self.again);
        if follows.is_empty() {
            again.remove(path);
        } else {
            again.insert(path.to_owned(), follows);
        }
    }
}

impl Default for Trees {
    fn default() -> Self {
        Self {
            forks: Keeper::new("fork"),
            files: Keeper::new("files"),
            landed: Keeper::new("landed"),
            against: Keeper::new("against"),
            unshipped: Keeper::new("unshipped"),
            again: Mutex::default(),
            asked_remotes: Arc::default(),
        }
    }
}

/// A question's answer, with what it stands on and when it was asked.
struct Answered {
    answer: Answer,
    on: StandsOn,
    at: i64,
}

#[derive(Default)]
struct Answers {
    kept: HashMap<Arc<Question>, Answered>,
    /// The questions kept, the oldest first.
    order: VecDeque<Arc<Question>>,
    /// Those being answered now: whoever asks one meanwhile waits for it, and reads it as kept.
    going: HashMap<Arc<Question>, watch::Receiver<()>>,
}

/// A question a screen asked as it was last read, and whether its answer was kept.
pub type LastAsked = (Arc<Question>, bool);

/// What is kept of git's word on tasks' worktrees, for a runtime.
#[derive(Default)]
pub struct Keeping {
    pub trees: Trees,
    answers: Mutex<Answers>,
    /// What each screen read again and again asked the last time, by its name.
    asked: Mutex<HashMap<String, Vec<LastAsked>>>,
}

/// Takes a question off those being answered as whoever answers it ends, or leaves: those who wait are told as the sender
/// goes with it.
struct Going<'a> {
    keeping: &'a Keeping,
    question: Arc<Question>,
    _done: watch::Sender<()>,
}

impl Drop for Going<'_> {
    fn drop(&mut self) {
        lock(&self.keeping.answers).going.remove(&self.question);
    }
}

impl Keeping {
    /// Lets go of what is kept of the worktrees of tasks `gone` says the screens no longer show.
    pub fn forget(&self, gone: impl Fn(&Owner) -> bool) {
        let trees = &self.trees;
        trees.forks.forget(&gone);
        trees.files.forget(&gone);
        trees.landed.forget(&gone);
        trees.against.forget(&gone);
        trees.unshipped.forget(&gone);
    }

    /// A branch's remote said where the branch is, its worktree at `head`: what isn't pushed is counted from that
    /// ([`Trees::remote_asked`]).
    pub fn remote_said(&self, path: &Path, branch: &str, head: &str) {
        let of = (path.to_owned(), branch.to_owned());
        lock(&self.trees.asked_remotes).insert(of, head.to_owned());
    }

    /// The answer kept to a question, where all it stands on still says the same; what it stood on is noted in what is
    /// worked out from it.
    pub(crate) async fn held(&self, git: &Git, question: &Question, seen: &Seen) -> Option<Answer> {
        let now = git.notes().time_aside();
        let (answer, on) = {
            let answers = lock(&self.answers);
            let kept = answers.kept.get(question)?;
            // A clock set back leaves no answer kept for longer.
            let fresh = (0..KEPT_FOR).contains(&(now - kept.at))
                && kept.on.until.is_none_or(|until| now < until);
            fresh.then(|| (kept.answer.clone(), kept.on.clone()))?
        };
        holds(&on.looks, seen).await.then(|| {
            git.notes().all(&on);
            answer
        })
    }

    /// What a screen asked as it was last read.
    pub(crate) fn asked_by(&self, screen: &str) -> Vec<LastAsked> {
        lock(&self.asked).get(screen).cloned().unwrap_or_default()
    }

    pub(crate) fn now_asks(&self, screen: &str, questions: Vec<LastAsked>) {
        let mut asked = lock(&self.asked);
        // All go at once now and then: each is only read the longer way the next time.
        if asked.len() >= SCREENS {
            asked.clear();
        }
        asked.insert(screen.to_owned(), questions);
    }

    pub(crate) fn has(&self, question: &Question) -> bool {
        lock(&self.answers).kept.contains_key(question)
    }

    fn keep(&self, question: Arc<Question>, answered: Answered) {
        let mut answers = lock(&self.answers);
        if answered.on.unsure.is_some() {
            if answers.kept.remove(&question).is_some() {
                answers.order.retain(|one| *one != question);
            }
            return;
        }
        if answers.kept.insert(question.clone(), answered).is_none() {
            answers.order.push_back(question);
        }
        if answers.order.len() > ANSWERS
            && let Some(oldest) = answers.order.pop_front()
        {
            answers.kept.remove(&oldest);
        }
    }

    /// A question's answer: as kept, where it still holds, else as `work` says with the git it is given, once, whoever asks
    /// meanwhile. `seen` is what this read looked at so far. One asked `fresh` is worked out whatever is kept.
    pub async fn answer(
        &self,
        git: &Git,
        question: &Question,
        seen: &Seen,
        work: impl AsyncFnOnce(&Git) -> Answer,
    ) -> Answer {
        let asked = Arc::new(question.kept_as());
        if !question.is_fresh() {
            if let Some(answer) = self.held(git, &asked, seen).await {
                return answer;
            }
            let under = lock(&self.answers).going.get(&asked).cloned();
            if let Some(mut under) = under {
                // An error as its sender goes, which is how it ends.
                let _ = under.changed().await;
                // Looked at afresh: what this read took before it would refuse what that one says now.
                if let Some(answer) = self.held(git, &asked, &Seen::default()).await {
                    return answer;
                }
            }
        }
        let (done, going) = watch::channel(());
        lock(&self.answers).going.insert(asked.clone(), going);
        let _going = Going {
            keeping: self,
            question: asked.clone(),
            _done: done,
        };
        let at = git.notes().time_aside();
        let worked = git.notes().worked_out(async |noting| {
            Ok::<_, std::convert::Infallible>(work(&git.noting(noting)).await)
        });
        let Ok((answer, on)) = worked.await;
        let answered = Answered {
            answer: answer.clone(),
            on,
            at,
        };
        self.keep(asked, answered);
        answer
    }
}

//! What is kept of what git said of tasks' worktrees (`standing/keeping.rs`): given out again only while all it stands on
//! says the same, never where git couldn't tell, and worked out once however many ask meanwhile. That it is kept and let go
//! of as the TypeScript's is, on real worktrees, is held by `compare/keptGit.test.ts`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use althar_git::environment::Environment;
use althar_git::stands_on::{Look, Seen};
use althar_git::{Git, Parts};
use althar_kit::background::AfterOpen;
use althar_kit::clock::SteppedClock;
use althar_kit::machine::spawner::Lanes;
use althar_rt_read::standing::asked::{Answer, Question};
use althar_rt_read::standing::keeping::Keeping;

/// What is asked, the thing its answer stands on, and how often it was worked out.
struct Of {
    clock: Arc<SteppedClock>,
    git: Git,
    keeping: Keeping,
    says: Arc<AtomicUsize>,
    worked: AtomicUsize,
}

impl Of {
    fn new() -> Self {
        let clock = Arc::new(SteppedClock::new());
        let git = Git::new(Parts {
            spawner: Arc::new(Lanes::new()),
            clock: clock.clone(),
            opened: AfterOpen::immediate(),
            environment: Environment::of_this_process(),
        });
        Self {
            clock,
            git,
            keeping: Keeping::default(),
            says: Arc::default(),
            worked: AtomicUsize::new(0),
        }
    }

    async fn asks(&self, sure: bool) -> usize {
        let question = Question::Checkout(PathBuf::from("a checkout"));
        let work = async |git: &Git| {
            tokio::task::yield_now().await;
            let says = self.says.clone();
            let now = move || says.load(Ordering::SeqCst).to_string();
            let said = now();
            let again = move || {
                let now = now();
                async move { Ok(now) }
            };
            git.notes().look(Look::new("it", said, again));
            if !sure {
                git.notes().unsure("git failed");
            }
            let worked = self.worked.fetch_add(1, Ordering::SeqCst) + 1;
            Answer::Checkout(worked.to_string())
        };
        let seen = Seen::default();
        let answer = self.keeping.answer(&self.git, &question, &seen, work).await;
        match answer {
            Answer::Checkout(worked) => worked.parse().unwrap(),
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn an_answer_is_kept_while_what_it_stands_on_says_the_same() {
    let of = Of::new();
    assert_eq!((of.asks(true).await, of.asks(true).await), (1, 1));
    of.says.store(7, Ordering::SeqCst);
    assert_eq!((of.asks(true).await, of.asks(true).await), (2, 2));
    // For ten seconds at most, whatever else holds.
    of.clock.advance(Duration::from_secs(9)).await;
    assert_eq!(of.asks(true).await, 2);
    of.clock.advance(Duration::from_secs(1)).await;
    assert_eq!(of.asks(true).await, 3);
}

#[tokio::test]
async fn an_answer_git_was_not_sure_of_is_never_kept() {
    let of = Of::new();
    assert_eq!((of.asks(false).await, of.asks(false).await), (1, 2));
    // One kept before goes with it.
    of.asks(true).await;
    of.says.store(1, Ordering::SeqCst);
    assert_eq!(of.asks(false).await, 4);
    of.says.store(0, Ordering::SeqCst);
    assert_eq!(of.asks(true).await, 5);
}

#[tokio::test]
async fn those_who_ask_meanwhile_wait_for_the_one_answer() {
    let of = Of::new();
    let all = futures_util::future::join_all((0..5).map(|_| of.asks(true))).await;
    assert_eq!(all, [1; 5]);
    // One who leaves before it is answered holds nobody up.
    let of = Of::new();
    {
        let mut leaves = Box::pin(of.asks(true));
        assert!(futures_util::poll!(&mut leaves).is_pending());
    }
    assert_eq!(of.asks(true).await, 1);
}

#[tokio::test]
async fn an_answer_under_way_as_its_remote_says_where_the_branch_is_is_not_kept_past_it() {
    let (of, tree) = (Of::new(), Path::new("a worktree"));
    let asks = async |meanwhile: &dyn Fn()| {
        let question = Question::Checkout(tree.to_owned());
        let work = async |git: &Git| {
            let asked = (of.keeping.trees).remote_asked(git, tree, "althar/refunds", "a head");
            meanwhile();
            Answer::Checkout(asked.to_string())
        };
        let seen = Seen::default();
        match of.keeping.answer(&of.git, &question, &seen, work).await {
            Answer::Checkout(asked) => asked,
            other => panic!("{other:?}"),
        }
    };
    let said = || (of.keeping).remote_said(tree, "althar/refunds", "a head");
    assert_eq!(asks(&said).await, "false");
    assert_eq!(asks(&|| ()).await, "true");
    // Said again of the same commit, it stays.
    said();
    assert_eq!(asks(&|| panic!("worked out again")).await, "true");
}

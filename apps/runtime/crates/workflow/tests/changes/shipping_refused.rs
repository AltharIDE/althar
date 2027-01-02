//! What a Ship on its way to merged does where its host refuses it, or the person takes it back, at each step of the way: it
//! waits only on checks that can still pass, says every other refusal, and never merges what was called off.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use althar_connectors::errors::Reason;
use althar_connectors::model::CheckState;
use althar_connectors::testing::{FakeFailure, MergedHow, WaitsFor};
use althar_kit::errors::ShipRefusal;
use althar_rt_workflow::changes::ship::MergeHow;
use futures_util::FutureExt as _;
use tokio::sync::Semaphore;

use crate::opening::{BRANCH, NEXT, Ready};
use crate::pushing::head;
use crate::shipping::{OVER, RUNS, is_refused, route};
use crate::shipping_far::{NOT_NOW, WAITS, requires, requires_on};
use crate::stage::{TASK, check, person};

const EXPECTED: &str = "Pull request Required status check \"test\" is expected.";

/// The host's answers to one method, held once asked until the test lets them go.
#[derive(Clone)]
pub struct Held {
    method: Arc<Mutex<Option<&'static str>>>,
    asked: Arc<Semaphore>,
    goes: Arc<Semaphore>,
}

impl Held {
    fn new() -> Self {
        Self {
            method: Arc::default(),
            asked: Arc::new(Semaphore::new(0)),
            goes: Arc::new(Semaphore::new(0)),
        }
    }

    pub fn holds(&self, method: &'static str) {
        *self.method.lock().unwrap() = Some(method);
    }

    /// Over once it is asked.
    pub async fn is_asked(&self) {
        self.asked.acquire().await.unwrap().forget();
    }

    pub fn lets_go(&self) {
        *self.method.lock().unwrap() = None;
        self.goes.add_permits(100);
    }

    fn beside(&self, others: Option<WaitsFor>) -> WaitsFor {
        let held = self.clone();
        Arc::new(move |method| {
            let first = others.as_ref().map(|others| others(method));
            let holds = held.method.lock().unwrap().is_some_and(|one| one == method);
            let held = held.clone();
            async move {
                if let Some(first) = first {
                    first.await;
                }
                if holds {
                    held.asked.add_permits(1);
                    held.goes.acquire().await.unwrap().forget();
                }
            }
            .boxed()
        })
    }
}

/// One whose host answers when the test lets it.
pub async fn held() -> (Ready, Held) {
    let held = Held::new();
    let its = held.clone();
    let on =
        requires_on(move |options| options.waits_for = Some(its.beside(options.waits_for.take())));
    (on.await, held)
}

fn refuses(message: &str) -> FakeFailure {
    FakeFailure {
        status: Some(200),
        message: Some(message.to_owned()),
        ..FakeFailure::default()
    }
}

impl Ready {
    /// Ships as far as merged, answered once it is under way.
    async fn begins(&self) {
        let changes = &self.stage.changes;
        let shipped = changes.ship(person(), TASK.to_owned(), None, route("merge"));
        shipped.await.unwrap();
    }

    /// Its route changed as it goes on.
    async fn routes(&self, far: &str) -> Result<(), althar_rt_workflow::failed::Failed> {
        let changes = &self.stage.changes;
        changes
            .route_ship(person(), TASK.to_owned(), route(far).unwrap().into())
            .await
            .map(drop)
    }

    fn asked(&self, method: &str) -> usize {
        let calls = self.stage.host.calls().into_iter();
        calls.filter(|one| one == method).count()
    }
}

#[tokio::test]
async fn taken_back_as_it_first_reads_the_checks_nothing_merges() {
    let (on, held) = held().await;
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    held.holds("mergeRules");
    on.begins().await;
    held.is_asked().await;
    on.routes("ready").await.unwrap();
    held.lets_go();
    on.stage.home.background.settled().await;
    assert_eq!(on.asked("merge"), 0);
    assert_eq!(on.lines(), [NOT_NOW]);
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

#[tokio::test]
async fn taken_back_while_its_host_answers_anything_before_the_merge_it_ends_and_nothing_merges() {
    for method in [
        "repository",
        "pushTarget",
        "change",
        "markReady",
        "mergeWays",
        "checks",
    ] {
        let (on, held) = held().await;
        on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
        held.holds(method);
        on.begins().await;
        held.is_asked().await;
        on.routes("ready").await.unwrap();
        held.lets_go();
        on.stage.home.background.settled().await;
        assert_eq!(on.asked("merge"), 0, "{method}");
        assert_eq!(on.stage.column::<String>(RUNS), OVER, "{method}");
    }
}

#[tokio::test]
async fn once_its_merge_is_on_its_way_it_can_t_be_taken_back() {
    let (on, held) = held().await;
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    held.holds("merge");
    on.begins().await;
    held.is_asked().await;
    let refused = on.routes("ready").await.unwrap_err();
    assert!(is_refused(refused, ShipRefusal::Merging));
    held.lets_go();
    on.stage.home.background.settled().await;
    assert_eq!(on.stage.merges(), [(2, MergedHow::Merge)]);
}

#[tokio::test]
async fn refused_by_its_queue_before_its_checks_start_it_waits_and_queues_once_they_pass() {
    let on = requires().await;
    on.stage.host.merge_queue();
    on.stage
        .host
        .fail_next("merge", Reason::Rejected, refuses(EXPECTED));
    on.ship("merge").await.unwrap();
    assert_eq!(on.lines(), [WAITS]);
    assert_eq!(on.asked("merge"), 1);
    on.stage.host.set_checks(2, &[check(CheckState::Running)]);
    on.waits().await;
    on.waits().await;
    assert_eq!(on.asked("merge"), 1);
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    on.waits().await;
    assert_eq!(on.stage.merges(), [(2, MergedHow::Queue)]);
    assert_eq!(on.asked("merge"), 2);
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

#[tokio::test]
async fn a_check_that_never_starts_is_waited_for_no_longer_than_a_while() {
    let on = requires().await;
    on.stage.host.merge_queue();
    let refuses = || {
        let host = &on.stage.host;
        host.fail_next("merge", Reason::Rejected, refuses(EXPECTED));
    };
    refuses();
    on.ship("merge").await.unwrap();
    for _ in 0..22 {
        refuses();
        on.waits().await;
    }
    let lines = on.lines();
    assert_eq!(lines[0], WAITS);
    let refused = |line: &String| line.starts_with("Shipped, but not merged: ");
    assert_eq!(
        lines.iter().filter(|line| refused(line)).count(),
        1,
        "{lines:?}"
    );
    assert_eq!(on.stage.merges(), []);
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

#[tokio::test]
async fn a_denial_or_a_conflict_is_said_at_once_with_nothing_waited_for() {
    for (reason, conflicts, words) in [
        (
            Reason::Forbidden,
            false,
            "Resource not accessible by integration",
        ),
        (Reason::Rejected, true, "it has conflicts"),
    ] {
        let on = requires().await;
        on.stage.host.merge_queue();
        on.stage.host.set_checks(2, &[check(CheckState::Running)]);
        if conflicts {
            on.stage.host.conflict(2, Some(true));
        }
        on.stage.host.fail_next("merge", reason, refuses(words));
        on.ship("merge").await.unwrap();
        let lines = on.lines();
        let said =
            |line: &String| line.starts_with("Shipped, but not merged: ") && line.contains(words);
        assert!(lines.iter().any(said), "{lines:?}");
        assert!(!lines.iter().any(|line| line == WAITS), "{lines:?}");
        assert_eq!(on.stage.merges(), []);
        assert_eq!(on.stage.column::<String>(RUNS), OVER);
    }
}

#[tokio::test]
async fn a_draft_its_host_won_t_mark_ready_is_said_and_merged_by_nobody() {
    let on = requires().await;
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    on.stage
        .host
        .fail_next("markReady", Reason::Rejected, refuses("Not now."));
    on.ship("ready").await.unwrap();
    let lines = on.lines();
    assert!(
        lines[0].starts_with("Shipped, but PR #2 is still a draft: "),
        "{lines:?}"
    );
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

#[tokio::test]
async fn what_is_committed_while_the_host_opens_the_next_stays_here() {
    let after = Arc::new(AtomicUsize::new(0));
    let (said, its) = (
        after.clone(),
        Arc::new(Mutex::new(None::<std::path::PathBuf>)),
    );
    let work = its.clone();
    let on = Ready::hosted(move |options| {
        let others = options.waits_for.take();
        options.waits_for = Some(Arc::new(move |method| {
            if method == "openChange"
                && let Some(work) = work.lock().unwrap().take()
            {
                crate::waiting::commit(&work, "late.txt", "late");
                said.fetch_add(1, Ordering::Relaxed);
            }
            others
                .as_ref()
                .map_or_else(|| std::future::ready(()).boxed(), |others| others(method))
        }));
    });
    let on = on.await.with_plan("");
    on.open().await.unwrap();
    on.merges(2).await;
    on.commits("c.txt", "three");
    on.holds();
    *its.lock().unwrap() = Some(on.work.clone());
    on.ship("push").await.unwrap();
    assert_eq!(after.load(Ordering::Relaxed), 1);
    assert_eq!(
        on.files_past_main(NEXT),
        ["c.txt"],
        "{:?}",
        on.stage.lines()
    );
    let held = "SELECT count(*) FROM folders WHERE held_at IS NOT NULL";
    assert_eq!(on.stage.one::<i64>(held), 1);
    assert_ne!(on.there(BRANCH), on.there(NEXT));
}

#[tokio::test]
async fn what_is_committed_as_the_press_waits_for_a_look_stays_and_waits_for_the_next() {
    for now in [false, true] {
        let (on, held) = held().await;
        let (pressed, seen) = (head(&on.work, "HEAD"), on.there(BRANCH));
        held.holds("change");
        on.stage.changes.refresh(TASK);
        held.is_asked().await;
        let pressing = async {
            match now {
                true => on.merges_waiting(MergeHow::Now, &seen).await.unwrap(),
                false => on.ship("push").await.unwrap(),
            }
        };
        tokio::pin!(pressing);
        // Behind the look, which has the task's lock while its host answers.
        let a_while = std::time::Duration::from_secs(2);
        assert!(tokio::time::timeout(a_while, &mut pressing).await.is_err());
        on.commits("d.txt", "four");
        held.lets_go();
        pressing.await;
        assert_eq!(on.there(BRANCH), pressed, "{now}");
        assert_eq!(on.stage.one::<i64>(HOLDS), 1, "{now}");
        assert_eq!(on.asked("merge"), usize::from(now));
    }
}

/// How many folders wait for Ship.
const HOLDS: &str = "SELECT count(*) FROM folders WHERE held_at IS NOT NULL";

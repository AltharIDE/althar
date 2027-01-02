//! A Ship as far as merged: once the checks its target requires pass, at what the person shipped, and never once they said
//! not to.

use std::sync::{Arc, Mutex};

use althar_connectors::errors::Reason;
use althar_connectors::model::{CheckState, MergeRules, RequiredChecks};
use althar_connectors::testing::{FakeCheck, FakeFailure, FakeServiceOptions};
use althar_kit::errors::ShipRefusal;
use althar_record::Writing;
use althar_record::json::Json;
use althar_rt_read::thread::ship::Route;
use althar_rt_workflow::changes::ship::MergeHow;
use althar_rt_workflow::changes::ship::skipping::without_review;
use althar_rt_workflow::failed::Failed;
use serde_json::{Value, json};

use crate::merging::is_moved;
use crate::opening::{BRANCH, Ready};
use crate::pushing::head;
use crate::shipping::{OVER, RUNS, is_refused, route};
use crate::stage::{TASK, check, person};
use crate::waiting::git;

const LINES: &str =
    "SELECT content ->> '$.title' FROM thread_items WHERE kind = 'notice' ORDER BY sequence";
pub const WAITS: &str = "PR #2 merges once test passes, as main requires.";
pub const NOT_NOW: &str = "Not merged: the Ship goes as far as ready for review now.";

fn requiring(checks: &[&str]) -> MergeRules {
    let named = checks.iter().map(|name| (*name).to_owned());
    MergeRules {
        required_checks: RequiredChecks::Named(named.collect()),
        needs: Vec::new(),
        can_bypass_queue: None,
    }
}

/// One whose pull request, #2, is open and requires `test`, with a commit that waits.
pub async fn requires() -> Ready {
    requires_on(|_| {}).await
}

/// One whose host is said more of.
pub async fn requires_on(says: impl FnOnce(&mut FakeServiceOptions)) -> Ready {
    let on = Ready::hosted(|options| {
        says(options);
        let required = |_| requiring(&["test"]);
        options.rules_of.get_or_insert_with(|| Arc::new(required));
    });
    let on = on.await.with_plan("");
    on.open().await.unwrap();
    // The look its opening asks for is over: it has its task's lock while its host answers, which a test may hold back.
    on.stage.home.background.settled().await;
    on.commits("c.txt", "three");
    on.holds();
    on
}

impl Ready {
    pub fn lines(&self) -> Vec<String> {
        self.stage.column(LINES)
    }

    /// So long that the Ship looks at what it waits for again.
    pub async fn waits(&self) {
        self.stage.later(31).await;
    }

    /// The Ship alone looks at what it waits for, not the listening, which is due as often.
    async fn looks_at_its_merge(&self) {
        let background = &self.stage.home.background;
        background.tick("Ship.awaitMerge").await.unwrap();
        background.settled().await;
    }

    pub async fn reroutes(&self, far: &str) -> Result<(), Failed> {
        let changes = &self.stage.changes;
        let routed = changes
            .route_ship(person(), TASK.to_owned(), route(far).unwrap().into())
            .await;
        self.stage.home.background.settled().await;
        routed.map(drop)
    }

    pub async fn merges_waiting(&self, how: MergeHow, head: &str) -> Result<(), Failed> {
        let changes = &self.stage.changes;
        let at = (head.to_owned(), None);
        let merged = changes
            .merge_waiting(person(), TASK.to_owned(), how, at)
            .await;
        self.stage.home.background.settled().await;
        merged
    }

    pub fn times(&self) -> usize {
        self.stage.merges().len()
    }
}

#[tokio::test]
async fn it_waits_for_the_checks_its_target_requires_and_merges_once() {
    let on = requires().await;
    on.ship("merge").await.unwrap();
    assert!(!on.opened()[0].draft);
    assert_eq!(on.lines(), [WAITS]);
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
    let running = [
        FakeCheck::new("lint", CheckState::Passed),
        check(CheckState::Running),
    ];
    on.stage.host.set_checks(2, &running);
    on.waits().await;
    assert_eq!(on.times(), 0);
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    on.waits().await;
    assert_eq!(on.times(), 1);
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
    assert_eq!(on.stage.one::<String>("SELECT state FROM tasks"), "done");
    on.waits().await;
    assert_eq!(on.times(), 1);
}

const AGAIN: &str = "Running a failed check on PR #2 again.";
const FAILED: &str = "Not merged: test failed on PR #2, so it stays ready for review.";

/// A Ship waiting on a check that has failed and that Althar runs again, whichever of the two saw it fail first: its own look
/// at the merge, or the listening (`listened`).
async fn failed_once(listened: bool) -> Ready {
    let on = requires().await;
    on.ship("merge").await.unwrap();
    on.stage.host.set_checks(2, &[check(CheckState::Failed)]);
    if listened {
        on.stage.look().await;
    }
    on.looks_at_its_merge().await;
    assert_eq!(on.times(), 0, "listened first: {listened}");
    assert_eq!(on.lines(), [WAITS, AGAIN], "listened first: {listened}");
    assert_eq!(on.stage.host.reruns().len(), 1);
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
    on
}

#[tokio::test]
async fn a_check_that_failed_by_chance_is_run_again_and_it_merges() {
    for listened in [false, true] {
        let on = failed_once(listened).await;
        on.stage.host.set_checks(2, &[check(CheckState::Running)]);
        on.looks_at_its_merge().await;
        assert_eq!(on.times(), 0);
        on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
        on.looks_at_its_merge().await;
        assert_eq!(on.times(), 1);
        assert_eq!(on.lines()[..2], [WAITS, AGAIN]);
        assert_eq!(on.stage.column::<String>(RUNS), OVER);
    }
}

#[tokio::test]
async fn a_check_that_fails_again_leaves_it_ready() {
    for listened in [false, true] {
        let on = failed_once(listened).await;
        on.stage.host.set_checks(2, &[check(CheckState::Running)]);
        on.waits().await;
        assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
        on.stage.host.set_checks(2, &[check(CheckState::Failed)]);
        if listened {
            on.stage.look().await;
        }
        on.looks_at_its_merge().await;
        assert_eq!(on.times(), 0);
        let lines = on.lines();
        assert_eq!(
            lines.iter().filter(|line| *line == FAILED).count(),
            1,
            "{lines:?}"
        );
        assert_eq!(on.stage.host.reruns().len(), 1);
        assert_eq!(on.stage.column::<String>(RUNS), OVER);
    }
}

#[tokio::test]
async fn a_failed_check_its_host_won_t_run_again_leaves_it_ready_at_once() {
    let on = requires_on(|options| options.reruns = false).await;
    on.ship("merge").await.unwrap();
    on.stage.host.set_checks(2, &[check(CheckState::Failed)]);
    on.looks_at_its_merge().await;
    assert_eq!(on.times(), 0);
    assert!(
        on.lines().iter().any(|line| line == FAILED),
        "{:?}",
        on.lines()
    );
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

fn ended(name: &str, state: CheckState, at: &str) -> FakeCheck {
    let mut check = FakeCheck::new(name, state);
    check.completed_at = Some(Some(at.to_owned()));
    check
}

const FIRST: &str = "2026-06-10T10:00:00Z";
const NEXT: &str = "2026-06-10T10:01:00Z";

/// A Ship to merge what requires `test` and `e2e`, and its checks, which say when they ended: as they are set.
async fn with_two() -> (Ready, Arc<Mutex<Vec<FakeCheck>>>) {
    let checks: Arc<Mutex<Vec<FakeCheck>>> = Arc::default();
    let ran = checks.clone();
    let on = requires_on(|options| {
        options.rules_of = Some(Arc::new(|_| requiring(&["test", "e2e"])));
        options.checks_for = Some(Arc::new(move |_, _| Some(ran.lock().unwrap().clone())));
    });
    let on = on.await;
    on.ship("merge").await.unwrap();
    (on, checks)
}

fn waiting() -> FakeCheck {
    FakeCheck::new("e2e", CheckState::Queued)
}

#[tokio::test]
async fn a_check_that_failed_while_another_runs_is_waited_for_until_it_is_run_again() {
    for state in [CheckState::Failed, CheckState::Cancelled] {
        let (on, checks) = with_two().await;
        let e2e = |state| ended("e2e", state, NEXT);
        *checks.lock().unwrap() = vec![ended("test", state, FIRST), waiting()];
        on.looks_at_its_merge().await;
        on.looks_at_its_merge().await;
        assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
        assert_eq!(on.stage.host.reruns().len(), 0, "{state:?}");
        *checks.lock().unwrap() = vec![ended("test", state, FIRST), e2e(CheckState::Passed)];
        on.looks_at_its_merge().await;
        assert_eq!(on.stage.host.reruns().len(), 1, "{state:?}");
        assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
        *checks.lock().unwrap() = vec![
            ended("test", CheckState::Passed, NEXT),
            e2e(CheckState::Passed),
        ];
        on.looks_at_its_merge().await;
        on.looks_at_its_merge().await;
        assert_eq!(on.times(), 1, "{state:?}: {:?}", on.lines());
    }
}

#[tokio::test]
async fn one_cancelled_beside_one_that_failed_is_run_again_by_nobody() {
    let (on, checks) = with_two().await;
    *checks.lock().unwrap() = vec![
        ended("test", CheckState::Failed, FIRST),
        ended("e2e", CheckState::Cancelled, FIRST),
        FakeCheck::new("lint", CheckState::Running),
    ];
    on.looks_at_its_merge().await;
    let said = FAILED.replace("test", "e2e");
    assert!(on.lines().contains(&said), "{:?}", on.lines());
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

/// One whose two checks failed, and were run again.
async fn both_again() -> (Ready, Arc<Mutex<Vec<FakeCheck>>>) {
    let (on, checks) = with_two().await;
    *checks.lock().unwrap() = ["test", "e2e"]
        .map(|name| ended(name, CheckState::Failed, FIRST))
        .to_vec();
    on.looks_at_its_merge().await;
    assert_eq!(on.stage.host.reruns().len(), 2);
    *checks.lock().unwrap() = vec![ended("test", CheckState::Failed, FIRST), waiting()];
    // Both show as running for a reading.
    on.looks_at_its_merge().await;
    on.looks_at_its_merge().await;
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
    (on, checks)
}

#[tokio::test]
async fn a_check_that_failed_again_is_final_though_another_run_again_still_waits_to_run() {
    let (on, checks) = both_again().await;
    *checks.lock().unwrap() = vec![ended("test", CheckState::Failed, NEXT), waiting()];
    on.looks_at_its_merge().await;
    assert!(
        on.lines().iter().any(|line| line == FAILED),
        "{:?}",
        on.lines()
    );
    assert_eq!(on.times(), 0);
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

#[tokio::test]
async fn an_old_run_that_still_shows_after_a_while_is_its_result() {
    let (on, _checks) = both_again().await;
    for _ in 0..5 {
        on.waits().await;
        assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
    }
    on.waits().await;
    assert!(
        on.lines().iter().any(|line| line == FAILED),
        "{:?}",
        on.lines()
    );
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

#[tokio::test]
async fn a_failed_check_that_couldn_t_be_looked_at_is_looked_at_again() {
    let on = requires().await;
    on.ship("merge").await.unwrap();
    on.stage.host.set_checks(2, &[check(CheckState::Failed)]);
    let fails = || {
        let said = FakeFailure {
            status: Some(502),
            ..FakeFailure::default()
        };
        on.stage
            .host
            .fail_next("activity", Reason::Unreachable, said);
    };
    fails();
    on.looks_at_its_merge().await;
    assert_eq!(on.lines(), [WAITS]);
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
    on.looks_at_its_merge().await;
    assert_eq!(on.lines(), [WAITS, AGAIN]);
}

#[tokio::test]
async fn one_whose_host_won_t_be_asked_is_left_ready_after_a_while() {
    let on = requires().await;
    on.ship("merge").await.unwrap();
    on.stage.host.set_checks(2, &[check(CheckState::Failed)]);
    let said = FakeFailure {
        retry_at: Some("2027-01-01T00:00:00Z".to_owned()),
        ..FakeFailure::default()
    };
    on.stage
        .host
        .fail_next("activity", Reason::RateLimited, said);
    on.looks_at_its_merge().await;
    // Ten minutes from the first look, of half a minute and a second each.
    for turn in 1..20 {
        on.waits().await;
        assert_eq!(on.lines(), [WAITS], "{turn}");
    }
    on.waits().await;
    assert_eq!(on.lines(), [WAITS, FAILED]);
    assert_eq!(on.stage.host.reruns().len(), 0);
    assert_eq!(on.times(), 0);
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

#[tokio::test]
async fn a_failed_check_is_over_once_another_has_run_for_good_beside_it() {
    for state in [CheckState::Failed, CheckState::Cancelled] {
        let (on, checks) = with_two().await;
        // A manual approval, which its pull request isn't held to and nobody gives.
        let approval = FakeCheck::new("approve", CheckState::Running);
        *checks.lock().unwrap() = vec![
            ended("test", state, FIRST),
            ended("e2e", CheckState::Passed, FIRST),
            approval,
        ];
        on.looks_at_its_merge().await;
        for _ in 0..6 {
            on.stage.later(7 * 60).await;
            assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
        }
        on.stage.later(7 * 60).await;
        assert!(on.lines().contains(&FAILED.to_owned()), "{:?}", on.lines());
        assert_eq!(on.times(), 0, "{state:?}");
        assert_eq!(on.stage.column::<String>(RUNS), OVER);
    }
}

/// One whose host says no more of what it requires, that ran a failed check again: its host then fails at `call`.
async fn red_then_unread(call: &'static str, reason: Reason) -> Ready {
    let on = failed_once(true).await;
    on.stage
        .host
        .fail_next(call, reason, FakeFailure::default());
    on.looks_at_its_merge().await;
    on
}

#[tokio::test]
async fn it_never_merges_past_a_check_seen_red_that_its_host_can_t_say_more_of() {
    for call in ["checks", "change", "repository"] {
        for reason in [Reason::Forbidden, Reason::Unreachable] {
            let on = red_then_unread(call, reason).await;
            assert_eq!(on.times(), 0, "{call} {reason:?}");
            let lines = on.lines();
            assert_eq!(lines, [WAITS, AGAIN], "{call} {reason:?}");
            on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
            on.looks_at_its_merge().await;
            assert_eq!(on.times(), 1, "{call} {reason:?}: {:?}", on.lines());
        }
    }
}

#[tokio::test]
async fn a_host_that_is_down_is_waited_for_and_then_said() {
    let on = requires().await;
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    let down = || {
        on.stage
            .host
            .fail_next("checks", Reason::Unreachable, FakeFailure::default());
    };
    down();
    on.ship("merge").await.unwrap();
    let waits = "PR #2 merges once its host answers: Althar couldn’t look at it.";
    assert_eq!(on.lines(), [waits]);
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
    down();
    on.looks_at_its_merge().await;
    assert_eq!(on.lines(), [waits]);
    assert_eq!(on.times(), 0);
    on.looks_at_its_merge().await;
    assert_eq!(on.times(), 1, "{:?}", on.lines());
}

const UNANSWERED: &str = "PR #2’s host didn’t answer as it was to merge, so Althar looks again.";

/// One whose checks passed, whose host fails as it is to merge.
async fn unanswered(reason: Reason) -> Ready {
    let on = requires().await;
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    on.stage
        .host
        .fail_next("merge", reason, FakeFailure::default());
    on.ship("merge").await.unwrap();
    assert_eq!(on.lines(), [UNANSWERED]);
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
    on
}

#[tokio::test]
async fn a_merge_its_host_didn_t_answer_is_looked_at_again_and_never_sent_while_it_may_still_land()
{
    // It went through.
    let on = unanswered(Reason::Unreachable).await;
    on.stage.host.merge_by_hand(2);
    on.looks_at_its_merge().await;
    assert_eq!(on.lines(), [UNANSWERED]);
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
    assert_eq!(on.times(), 0);

    // It didn't: asked for again only once the first can't land any more.
    let on = unanswered(Reason::Unreachable).await;
    on.looks_at_its_merge().await;
    assert_eq!(on.times(), 0);
    let refused = on.reroutes("ready").await.unwrap_err();
    assert!(is_refused(refused, ShipRefusal::Merging));
    on.waits().await;
    assert_eq!(on.times(), 0);
    on.waits().await;
    assert_eq!(on.times(), 1, "{:?}", on.lines());
    assert_eq!(on.lines()[0], UNANSWERED);
    assert!(!on.lines().iter().any(|line| line.contains("not merged")));
}

#[tokio::test]
async fn a_merge_never_answered_is_said_once_ten_minutes_have_passed() {
    let on = unanswered(Reason::Unreachable).await;
    let down = || {
        on.stage
            .host
            .fail_next("merge", Reason::Unreachable, FakeFailure::default());
    };
    for _ in 0..19 {
        down();
        on.waits().await;
    }
    assert_eq!(on.lines(), [UNANSWERED]);
    down();
    on.waits().await;
    down();
    on.waits().await;
    let lines = on.lines();
    assert!(
        lines[1].starts_with("Shipped, but not merged: "),
        "{lines:?}"
    );
    assert_eq!((lines.len(), on.times()), (2, 0));
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

#[tokio::test]
async fn what_someone_pushed_while_it_waited_isn_t_merged_for_it() {
    let on = requires().await;
    on.ship("merge").await.unwrap();
    let theirs = on.root.path().join("theirs");
    git(
        on.root.path(),
        &["clone", "-q", "-b", BRANCH, "remote.git", "theirs"],
    );
    crate::waiting::commit(&theirs, "f.txt", "theirs");
    git(&theirs, &["push", "-q", "origin", BRANCH]);
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    on.stage.look().await;
    on.waits().await;
    assert_eq!(on.times(), 0);
    let lines = on.lines();
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("Shipped, but not merged: "),
        "{lines:?}"
    );
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

#[tokio::test]
async fn dont_merge_ends_it_at_ready_and_no_further_back() {
    let on = requires().await;
    let not = on.reroutes("ready").await.unwrap_err();
    assert!(is_refused(not, ShipRefusal::NotShipping));
    on.ship("merge").await.unwrap();
    on.reroutes("push").await.unwrap();
    assert_eq!(on.lines(), [WAITS, NOT_NOW]);
    let far = "SELECT parameters ->> '$.ships.route.far' FROM runs ORDER BY rowid DESC LIMIT 1";
    assert_eq!(on.stage.one::<String>(far), "ready");
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    on.waits().await;
    assert_eq!(on.times(), 0);
}

#[tokio::test]
async fn a_review_taken_out_as_it_reads_is_to_stop_and_skipped_leaves_how_far_as_the_person_said_since()
 {
    let on = requires().await;
    on.ship("merge").await.unwrap();
    // As it stands while its review reads: no reviewer runs here.
    on.stage.run(
        "UPDATE nodes SET node_key = 'review' WHERE id = (SELECT node_id FROM node_attempts ORDER BY rowid DESC LIMIT 1);
         UPDATE runs SET parameters = json_set(json_remove(parameters, '$.ships.at'), '$.ships.route', json('{\"review\":true,\"far\":\"merge\"}'),
           '$.steps[1]', json('{\"key\":\"review\",\"agentId\":\"codex\",\"model\":null,\"skipped\":false}'))
           WHERE state = 'running'",
    );
    let goes = |review: bool| {
        let route = Route {
            review,
            far: "push".to_owned(),
        };
        on.stage
            .changes
            .route_ship(person(), TASK.to_owned(), route.into())
    };
    // It stays, as far as the push, which a skip that read its plan before then must leave so.
    assert!(!goes(true).await.unwrap().1);
    let run: String = on.stage.one("SELECT id FROM runs WHERE state = 'running'");
    let heads = Json::parse(r#"{"one":"two"}"#).unwrap();
    let skips = move |writing: &Writing<'_>| without_review(writing, &run, Some(heads));
    let ledger = &on.stage.home.ledger;
    let plan = ledger.write(Some(person()), skips).await.unwrap();
    let plan: Value = serde_json::from_str(&plan.text()).unwrap();
    let route = json!({ "review": false, "far": "push" });
    assert_eq!(plan["ships"]["route"], route);
    assert_eq!(plan["ships"]["heads"], json!({ "one": "two" }));
    assert_eq!(plan["steps"][1]["skipped"], true);
    // Taken out of the route, whoever has the reviewer stops it.
    assert!(goes(false).await.unwrap().1);
}

#[tokio::test]
async fn stopped_while_it_waits_it_waits_again_at_the_same_commit_with_nothing_said_twice() {
    let mut on = requires().await;
    on.ship("merge").await.unwrap();
    on.restarts(false).await;
    let carried = "Carried on after Althar restarted.";
    assert_eq!(on.lines(), [WAITS, carried]);
    let said = "SELECT count(*) FROM thread_items WHERE kind = 'step_result'";
    let before = on.stage.one::<i64>(said);
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    on.waits().await;
    assert_eq!(on.times(), 1, "{:?}", on.lines());
    assert_eq!(on.stage.one::<i64>(said), before);
}

#[tokio::test]
async fn refused_by_its_host_it_says_so_and_a_merge_whose_answer_is_lost_isn_t_asked_twice() {
    let on = requires().await;
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    let no = FakeFailure {
        message: Some("Two approvals are needed.".to_owned()),
        ..FakeFailure::default()
    };
    on.ship("ready").await.unwrap();
    on.commits("d.txt", "four");
    on.holds();
    on.stage.host.fail_next("merge", Reason::Rejected, no);
    on.ship("merge").await.unwrap();
    on.stage.host.set_checks(2, &[check(CheckState::Passed)]);
    on.waits().await;
    on.waits().await;
    let lines = on.lines();
    assert!(
        lines.last().unwrap().contains("Two approvals are needed."),
        "{lines:?}"
    );
    assert_eq!(on.times(), 0);
}

#[tokio::test]
async fn merge_now_sends_what_waits_and_merges_it_and_review_and_merge_is_a_ship() {
    let on = Ready::held().await;
    let was = on.opened()[0].head_sha.clone().unwrap();
    let moved = on.merges_waiting(MergeHow::Now, &"0".repeat(40)).await;
    assert!(is_moved(moved.unwrap_err()));
    assert_eq!(on.there(BRANCH), was);
    on.merges_waiting(MergeHow::Now, &was).await.unwrap();
    assert_eq!(on.there(BRANCH), head(&on.work, "HEAD"));
    assert_eq!(on.times(), 1);
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded"]);

    let on = Ready::held().await;
    let was = on.opened()[0].head_sha.clone().unwrap();
    on.merges_waiting(MergeHow::Review, &was).await.unwrap();
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
    assert_eq!(on.times(), 1, "{:?}", on.lines());
}

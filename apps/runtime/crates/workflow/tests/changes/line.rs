//! Merge when checks pass, pressed on a task's card: a merge errand of the line's, which the line takes step by step with no
//! agent's turn, through the host's queue or auto-merge where it has one, and in Althar's own line elsewhere
//! (packages/runtime/tests/coordinator/mergeWhenGreen.test.ts). Swept here by hand.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use althar_connectors::errors::Reason;
use althar_connectors::json::Num;
use althar_connectors::model::{CheckState, LeftQueue, Product};
use althar_connectors::products::info_of;
use althar_connectors::testing::{
    FakeCheck, FakeFailure, FakeListing, FakePullRequest, FakeServiceOptions, MergedHow,
};
use althar_rt_read::board::board;
use althar_rt_store::Lane;
use althar_rt_workflow::line::Pressed;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::merged::id;
use crate::merging::seen;
use crate::stage::{Stage, TASK};
use crate::support::home::PROJECT;

const ERRAND: &str =
    "SELECT state || ' ' || coalesce(reason, '') FROM errands ORDER BY created_at, rowid";
const CALLED_OFF: &str = "cancelled The person called it off.";
const FAILED: &str = "Not merged: its checks failed.";
const PUSHED: &str = "Not merged: new commits were pushed after you pressed.";

type States = Arc<Mutex<HashMap<String, CheckState>>>;
/// What ran on a commit, by name, each passed: over what `States` says.
type Ran = Arc<Mutex<HashMap<String, Vec<&'static str>>>>;

/// What the host is held at, by its call's name, until it is let on.
#[derive(Clone)]
pub struct Held {
    at: &'static str,
    on: Arc<AtomicBool>,
    waiting: Arc<AtomicUsize>,
    gate: Arc<Semaphore>,
}

impl Held {
    pub fn at(at: &'static str) -> Self {
        Self {
            at,
            on: Arc::default(),
            waiting: Arc::default(),
            gate: Arc::new(Semaphore::new(0)),
        }
    }

    pub fn options(&self) -> FakeServiceOptions {
        let held = self.clone();
        FakeServiceOptions {
            waits_for: Some(Arc::new(move |method| {
                let held = held.clone();
                let is_held = method == held.at && held.on.load(Ordering::SeqCst);
                Box::pin(async move {
                    if is_held {
                        held.waiting.fetch_add(1, Ordering::SeqCst);
                        drop(held.gate.acquire().await);
                    }
                })
            })),
            ..github()
        }
    }

    pub fn hold(&self) {
        self.on.store(true, Ordering::SeqCst);
    }

    pub async fn is_reached(&self) {
        while self.waiting.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
    }

    pub fn let_on(&self) {
        self.on.store(false, Ordering::SeqCst);
        self.gate.close();
    }
}

pub fn github() -> FakeServiceOptions {
    FakeServiceOptions::of(Product::GitHub)
}

/// One whose host holds its auto-merge to the head it was turned on at, as GitLab's.
fn auto_at_head() -> FakeServiceOptions {
    FakeServiceOptions {
        auto_merge: Some(true),
        rules_wait: Some(Arc::new(|_| true)),
        hosting: info_of(Product::GitLab).hosting,
        ..github()
    }
}

pub struct Lined {
    pub stage: Stage,
    checks: States,
    pub ran: Ran,
}

impl Lined {
    pub async fn new() -> Self {
        Self::on(github()).await
    }

    /// The task's pull request on a host as `options` say it, its checks running, and its project's repository known there.
    pub async fn on(options: FakeServiceOptions) -> Self {
        let checks: States = Arc::default();
        let ran: Ran = Arc::default();
        let of = |sha: &str, checks: &States, ran: &Ran| {
            if let Some(names) = ran.lock().unwrap().get(sha) {
                let passed = |name: &&str| FakeCheck::new(*name, CheckState::Passed);
                return Some(names.iter().map(passed).collect());
            }
            let state = checks.lock().unwrap().get(sha).copied();
            Some(vec![FakeCheck::new(
                "test",
                state.unwrap_or(CheckState::Passed),
            )])
        };
        let (its, others) = (checks.clone(), checks.clone());
        let (named, on_others) = (ran.clone(), ran.clone());
        let stage = Stage::on(FakeServiceOptions {
            checks_for: Some(Arc::new(move |_, sha| of(sha, &its, &named))),
            checks_on: Some(Arc::new(move |sha| of(sha, &others, &on_others))),
            ..options
        })
        .await;
        stage.run(&format!(
            "INSERT INTO repository_bindings (id, project_id, slug, role, display_name, remote_fingerprints, created_at)
               VALUES ('{}', '{PROJECT}', 'main', 'main', 'main', '[\"https://github.com/meridian/api\"]', '2026-11-02T08:00:00.000Z');
             UPDATE connections SET state = 'ready';
             UPDATE external_links SET snapshot = json_set(snapshot, '$.target', 'main');",
            id("repo", 1),
        ));
        stage.line.begin();
        let lined = Self { stage, checks, ran };
        lined.checks_are(CheckState::Running);
        lined
    }

    pub fn checks_are(&self, state: CheckState) {
        self.set(&seen("a"), state);
    }

    pub fn set(&self, sha: &str, state: CheckState) {
        self.checks.lock().unwrap().insert(sha.to_owned(), state);
    }

    pub fn pressed(&self, press: &str) -> Pressed {
        self.pressed_on(1, TASK, press)
    }

    pub fn pressed_on(&self, number: u64, task: &str, press: &str) -> Pressed {
        Pressed {
            project_id: PROJECT.to_owned(),
            task_id: task.to_owned(),
            url: self.stage.host.change_of(number).unwrap().url,
            press_id: press.to_owned(),
        }
    }

    pub async fn settled(&self) {
        self.stage.home.background.settled().await;
    }

    pub async fn press(&self, press: &str) {
        let pressed = self.pressed(press);
        self.stage.line.press(pressed, seen("a")).await.unwrap();
        self.settled().await;
    }

    pub async fn refusal(&self, pressed: Pressed, head: &str) -> String {
        let refused = self.stage.line.press(pressed, head.to_owned()).await;
        refused.unwrap_err().says()
    }

    pub async fn leave(&self) {
        let left = self.stage.line.unpress(self.pressed("leave"), None);
        left.await.unwrap();
        self.settled().await;
    }

    pub async fn sweep(&self) {
        let background = &self.stage.home.background;
        background.tick("MergeLine.tick").await.unwrap();
        self.settled().await;
    }

    /// Where a task's card says its pull request's merge stands, but for the errand it waits in, whose id is made anew.
    pub async fn shown_on(&self, task: &str) -> Value {
        let read = self
            .stage
            .queries
            .read(Lane::Interactive, |connection, reading| {
                board(connection, reading, PROJECT)
            });
        let cards = serde_json::to_value(read.await.unwrap().tasks).unwrap();
        let card = cards.as_array().unwrap().iter();
        let card = card
            .clone()
            .find(|card| card["taskId"] == task)
            .unwrap_or(&Value::Null);
        let mut green = card["change"]["whenGreen"].clone();
        if let Some(said) = green.as_object_mut() {
            let errand = said.remove("errand");
            assert!(errand.is_none() || said["state"] == "waiting", "{said:?}");
        }
        green
    }

    pub async fn shown(&self) -> Value {
        self.shown_on(TASK).await
    }

    pub fn errands(&self) -> Vec<String> {
        self.stage.column(ERRAND)
    }

    pub fn merged(&self) -> Vec<(u64, MergedHow)> {
        self.stage.merges()
    }

    /// Whether its host has it in its queue, or set to merge by itself.
    pub async fn is_held(&self) -> bool {
        let host = self.stage.host.adapter().host.unwrap();
        let path = ["meridian".to_owned(), "api".to_owned()];
        let repository = host.repository(&path).await.unwrap();
        let one = Num(1.0);
        let change = host.change(&repository, one, true).await.unwrap();
        change.queued == Some(true) || change.auto_merge == Some(true)
    }

    pub fn note(&self, payload: &Value) {
        let url = self.pressed("").url.to_lowercase();
        self.stage.run(&format!(
            "INSERT INTO observations (id, project_id, subject_type, subject_id, kind, payload, source, observed_at)
               VALUES ('{}', '{PROJECT}', 'merge_line', 'press {url}', 'press', '{payload}', 'althar', '2026-11-02T09:00:00.000Z')",
            id("obs", 900),
        ));
    }
}

pub fn waits(press: &str) -> Value {
    json!({ "state": "waiting", "head": seen("a"), "press": press })
}

pub fn back(reason: &str, press: &str) -> Value {
    json!({ "state": "sent_back", "reason": reason, "press": press })
}

#[tokio::test]
async fn it_waits_while_its_checks_run_then_merges_by_itself_and_once() {
    let on = Lined::new().await;
    on.press("one").await;
    assert_eq!(on.shown().await, waits("one"));
    on.sweep().await;
    assert_eq!(on.merged(), []);
    // Pressed again, as a press sent twice: the one errand goes on, and is said to the latest.
    on.press("two").await;
    on.sweep().await;
    assert_eq!(on.shown().await, waits("two"));
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    on.sweep().await;
    assert_eq!(on.merged(), [(1, MergedHow::Merge)]);
    let asked = on.stage.host.merged();
    assert_eq!(asked[0].head.as_deref(), Some(&*seen("a")));
    assert_eq!(on.errands(), ["done "]);
    assert_eq!(
        on.stage.column::<i64>("SELECT count(*) FROM user_inputs"),
        [0]
    );
}

#[tokio::test]
async fn failed_or_cancelled_checks_send_it_back_and_a_press_again_puts_it_back() {
    let on = Lined::new().await;
    on.press("one").await;
    on.checks_are(CheckState::Failed);
    on.sweep().await;
    assert_eq!(on.errands(), [format!("cancelled {FAILED}")]);
    assert_eq!(on.shown().await, back(FAILED, "one"));
    // Green again, nothing merges it: it was sent back.
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    assert_eq!(on.merged(), []);
    on.checks_are(CheckState::Running);
    on.press("two").await;
    on.checks_are(CheckState::Cancelled);
    on.sweep().await;
    let said = on.shown().await;
    assert_eq!(said["press"], "two");
    assert!(
        said["reason"].as_str().unwrap().contains("cancelled"),
        "{said}"
    );
    on.checks_are(CheckState::Passed);
    on.press("three").await;
    on.sweep().await;
    assert_eq!(on.merged(), [(1, MergedHow::Merge)]);
}

#[tokio::test]
async fn a_push_sends_it_back_unmerged_and_a_press_at_a_head_that_moved_is_refused() {
    let on = Lined::new().await;
    on.press("one").await;
    let pushed = on.stage.host.push_to(1, None);
    on.set(&pushed, CheckState::Passed);
    on.sweep().await;
    assert_eq!(on.merged(), []);
    assert_eq!(on.shown().await, back(PUSHED, "one"));
    // Its card still has the head the person saw: the press is taken, and the host's read sends it back behind it.
    on.press("two").await;
    assert_eq!(on.shown().await, back(PUSHED, "two"));
    let stale = on.refusal(on.pressed("three"), "old").await;
    assert_eq!(stale, "It moved on since you saw it. Look again.");
}

#[tokio::test]
async fn don_t_merge_calls_it_off_and_nothing_merges_it_once_green() {
    let on = Lined::new().await;
    // On one never pressed it takes nothing out, and says nothing.
    on.leave().await;
    assert_eq!(on.shown().await, Value::Null);
    on.press("one").await;
    on.leave().await;
    assert_eq!(on.errands(), [CALLED_OFF]);
    assert_eq!(on.shown().await, Value::Null);
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    assert_eq!(on.merged(), []);
    assert!(
        !on.stage
            .host
            .calls()
            .iter()
            .any(|call| call == "leaveQueue")
    );
}

#[tokio::test]
async fn it_goes_through_the_branch_s_queue_and_don_t_merge_takes_it_out() {
    let on = Lined::new().await;
    on.stage.host.merge_queue();
    on.press("one").await;
    on.sweep().await;
    assert_eq!(on.merged(), []);
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    assert_eq!(on.merged(), [(1, MergedHow::Queue)]);
    on.leave().await;
    assert_eq!(on.errands(), [CALLED_OFF]);
    assert!(!on.is_held().await);
    on.sweep().await;
    assert_eq!(on.shown().await, Value::Null);
}

#[tokio::test]
async fn where_the_host_won_t_let_go_or_can_t_be_read_back_don_t_merge_says_so() {
    for (method, after, reason) in [
        (
            "leaveQueue",
            0,
            "GitHub still has it set to merge: take it out on GitHub.",
        ),
        (
            "change",
            1,
            "Althar couldn’t confirm GitHub took it out: if it’s still set to merge there, it may still merge.",
        ),
    ] {
        let on = Lined::new().await;
        on.stage.host.merge_queue();
        on.press("one").await;
        on.checks_are(CheckState::Passed);
        on.sweep().await;
        let failure = FakeFailure {
            after,
            ..FakeFailure::default()
        };
        on.stage.host.fail_next(method, Reason::Rejected, failure);
        on.leave().await;
        assert_eq!(on.shown().await, back(reason, "leave"));
    }
}

#[tokio::test]
async fn a_press_merges_plainly_where_auto_merge_isn_t_held_to_its_head() {
    let waits = FakeServiceOptions {
        auto_merge: Some(true),
        rules_wait: Some(Arc::new(|_| true)),
        ..github()
    };
    for options in [waits, FakeServiceOptions::of(Product::GitHub)] {
        let on = Lined::on(options).await;
        on.press("one").await;
        on.checks_are(CheckState::Passed);
        on.sweep().await;
        assert_eq!(on.merged(), [(1, MergedHow::Merge)]);
        on.sweep().await;
        assert_eq!(on.errands(), ["done "]);
    }
}

#[tokio::test]
async fn once_the_host_has_it_set_to_merge_a_push_takes_it_out_there_before_it_is_sent_back() {
    let on = Lined::on(auto_at_head()).await;
    on.press("one").await;
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    assert_eq!(on.merged(), [(1, MergedHow::Auto)]);
    let pushed = on.stage.host.push_to(1, None);
    on.set(&pushed, CheckState::Passed);
    on.sweep().await;
    assert!(!on.is_held().await);
    assert_eq!(on.shown().await, back(PUSHED, "one"));
}

#[tokio::test]
async fn red_in_the_queue_it_is_taken_out_of_it_or_said_to_merge_there_still() {
    for refuses in [false, true] {
        let on = Lined::new().await;
        on.stage.host.merge_queue();
        on.press("one").await;
        on.checks_are(CheckState::Passed);
        on.sweep().await;
        on.checks_are(CheckState::Failed);
        if refuses {
            let no = FakeFailure::default();
            on.stage.host.fail_next("leaveQueue", Reason::Rejected, no);
        }
        on.sweep().await;
        let ended = on.errands().pop().unwrap();
        let still = "GitHub still has it set to merge: take it out on GitHub.";
        assert_eq!(on.is_held().await, refuses);
        assert_eq!(ended.ends_with(still), refuses, "{ended}");
        let not = ended.starts_with("cancelled Not merged: its checks failed");
        assert_eq!(not, !refuses, "{ended}");
    }
}

#[tokio::test]
async fn the_queue_sending_it_back_is_said() {
    let on = Lined::new().await;
    // A note without a reason says nothing.
    on.note(&json!({ "press": "nought", "state": "sent_back" }));
    assert_eq!(on.shown().await, Value::Null);
    on.stage.host.merge_queue();
    on.press("one").await;
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    on.stage.host.dequeue(1, LeftQueue::Checks);
    on.sweep().await;
    on.sweep().await;
    let said = on.shown().await;
    assert_eq!(said["state"], "sent_back");
    assert!(said["reason"].as_str().unwrap().contains("queue"), "{said}");
    assert_eq!(on.merged().len(), 1);
}

#[tokio::test]
async fn what_the_host_says_of_a_refusal_comes_back_and_a_conflict_too() {
    let on = Lined::new().await;
    let no = FakeFailure {
        status: Some(422),
        message: Some("Required status check \"deploy\" is expected".to_owned()),
        ..FakeFailure::default()
    };
    on.stage.host.fail_next("merge", Reason::Rejected, no);
    on.checks_are(CheckState::Passed);
    on.press("one").await;
    on.sweep().await;
    assert_eq!(on.merged(), []);
    let reason = "Not merged: GitHub refused it: Required status check \"deploy\" is expected.";
    assert_eq!(on.shown().await, back(reason, "one"));

    on.checks_are(CheckState::Running);
    on.press("two").await;
    on.stage.host.conflict(1, Some(true));
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    let said = on.shown().await;
    assert_eq!(said["press"], "two");
    assert!(
        said["reason"].as_str().unwrap().contains("conflict"),
        "{said}"
    );
    assert_eq!(on.merged(), []);
}

#[tokio::test]
async fn it_refuses_at_once_what_it_can_t_take() {
    let on = Lined::new().await;
    let other = Pressed {
        url: "https://github.com/meridian/api/pull/99".to_owned(),
        ..on.pressed("p")
    };
    let not_its = "That pull request isn’t this task’s.";
    assert_eq!(on.refusal(other.clone(), "x").await, not_its);
    let left = on.stage.line.unpress(other, None).await;
    assert_eq!(left.unwrap_err().says(), not_its);
    let refused = async |change: &str| {
        on.stage.run(&format!("UPDATE external_links SET {change}"));
        on.refusal(on.pressed("p"), &seen("a")).await
    };
    let draft = refused("snapshot = json_set(snapshot, '$.draft', json('true'))").await;
    assert_eq!(draft, "It’s a draft: mark it ready first.");
    let closed = "snapshot = json_set(snapshot, '$.state', 'closed'), state = 'closed'";
    assert_eq!(refused(closed).await, "It isn’t open.");
    assert!(
        refused("product = 'bitbucket_cloud'")
            .await
            .starts_with("Bitbucket Cloud")
    );
    assert_eq!(on.errands(), Vec::<String>::new());
}

#[tokio::test]
async fn one_the_host_closed_or_merged_meanwhile_keeps_nothing() {
    let on = Lined::new().await;
    on.stage.host.close(1);
    on.press("one").await;
    assert_eq!(
        on.shown().await,
        back("Not merged: PR #1 was closed.", "one")
    );
    on.stage.host.merge_by_hand(1);
    on.press("two").await;
    assert_eq!(on.errands(), Vec::<String>::new());
}

#[tokio::test]
async fn don_t_merge_while_the_press_or_its_step_is_on_its_way_keeps_it_from_merging() {
    for pressed_first in [false, true] {
        let held = Held::at("change");
        let on = Lined::on(held.options()).await;
        if pressed_first {
            on.press("one").await;
        }
        on.checks_are(CheckState::Passed);
        held.hold();
        let line = &on.stage.line;
        let on_its_way = async {
            if pressed_first {
                on.sweep().await;
            } else {
                on.press("one").await;
            }
        };
        let leaving = async {
            held.is_reached().await;
            line.unpress(on.pressed("leave"), None).await.unwrap();
            held.let_on();
        };
        tokio::join!(on_its_way, leaving);
        on.sweep().await;
        on.sweep().await;
        assert_eq!(on.merged(), []);
        assert!(!on.errands().iter().any(|errand| errand.starts_with("open")));
        assert_eq!(on.shown().await, Value::Null);
    }
}

#[tokio::test]
async fn an_older_don_t_merge_answered_after_a_newer_press_leaves_that_press_waiting() {
    let held = Held::at("leaveQueue");
    let on = Lined::on(held.options()).await;
    on.stage.host.merge_queue();
    on.press("one").await;
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    held.hold();
    let no = FakeFailure::default();
    on.stage.host.fail_next("leaveQueue", Reason::Rejected, no);
    let line = &on.stage.line;
    line.unpress(on.pressed("leave"), None).await.unwrap();
    held.is_reached().await;
    // Pressed again meanwhile: its errand waits for the project's lock, behind the older Don't merge.
    line.press(on.pressed("two"), seen("a")).await.unwrap();
    held.let_on();
    on.settled().await;
    assert_eq!(on.shown().await, waits("two"));
    assert!(on.errands()[1].starts_with("open"));
}

#[tokio::test]
async fn an_older_press_held_on_its_host_leaves_the_newer_one_said() {
    let held = Held::at("change");
    let on = Lined::on(held.options()).await;
    on.press("nought").await;
    held.hold();
    let line = &on.stage.line;
    line.press(on.pressed("a"), seen("a")).await.unwrap();
    held.is_reached().await;
    line.press(on.pressed("b"), seen("a")).await.unwrap();
    assert_eq!(on.shown().await["press"], "b");
    held.let_on();
    on.settled().await;
    assert_eq!(on.shown().await, waits("b"));
    assert_eq!(on.errands(), ["open "]);
}

#[tokio::test]
async fn a_newer_press_is_never_overwritten_as_the_older_one_s_merge_is_sent_back_or_taken_back() {
    let on = Lined::new().await;
    on.press("one").await;
    on.note(&json!({ "press": "nine", "state": "asked", "id": "test" }));
    on.checks_are(CheckState::Failed);
    on.sweep().await;
    assert_eq!(on.errands(), [format!("cancelled {FAILED}")]);
    let now = on.shown().await;
    assert_eq!(now, json!({ "state": "waiting", "press": "nine" }));

    // Don't merge noted, its errand not yet called off, as one that came between a read and a write.
    let on = Lined::new().await;
    on.press("one").await;
    on.note(&json!({ "press": "nine", "state": "left", "id": "test" }));
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    on.sweep().await;
    assert_eq!(on.merged(), []);
    assert!(!on.errands()[0].starts_with("open"));
}

#[tokio::test]
async fn a_merge_kept_without_a_press_noted_is_said_as_it_stands() {
    let on = Lined::new().await;
    on.press("one").await;
    on.stage
        .run("DELETE FROM observations WHERE kind = 'press'");
    assert_eq!(on.shown().await, waits("one"));
    on.checks_are(CheckState::Failed);
    on.sweep().await;
    assert_eq!(on.shown().await, back(FAILED, "one"));
}

#[tokio::test]
async fn the_next_in_line_waits_for_the_first_to_land_then_starts_from_the_branch_s_new_head() {
    let on = Lined::new().await;
    let host = &on.stage.host;
    let second = host.add_pull_request(FakePullRequest {
        path: vec!["meridian".to_owned(), "api".to_owned()],
        title: "Round down".to_owned(),
        author: "you".to_owned(),
        source: Some("althar/round-down".to_owned()),
        head_sha: Some(seen("b")),
        ..FakePullRequest::default()
    });
    let other = id("task", 2);
    on.stage.run(&format!(
        "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
           SELECT '{other}', project_id, 'Round down', 'round-down', state, created_by_actor_id, created_at FROM tasks WHERE id = '{TASK}';
         INSERT INTO threads (id, project_id, kind, task_id, created_at)
           VALUES ('{thread}', '{PROJECT}', 'task', '{other}', '2026-11-02T08:00:00.000Z');
         INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot,
             listening, cursor, created_at, updated_at, state)
           SELECT '{link}', project_id, '{other}', connection_id, product, kind, '{external}', 'meridian/api#2', '#2', '{url}',
             json_set(snapshot, '$.number', 2, '$.url', '{url}', '$.headSha', '{head}', '$.title', 'Round down'),
             listening, cursor, created_at, updated_at, state FROM external_links WHERE task_id = '{TASK}'",
        thread = id("thr", 2),
        link = id("xlink", 2),
        external = second.id,
        url = second.url,
        head = seen("b"),
    ));
    on.set(&seen("b"), CheckState::Passed);
    on.press("one").await;
    let line = &on.stage.line;
    let behind = on.pressed_on(2, &other, "two");
    line.press(behind.clone(), seen("b")).await.unwrap();
    on.settled().await;
    on.sweep().await;
    // Green already, but not its turn: the first holds the slot.
    assert_eq!(on.merged(), []);
    let head = format!("{}+merge-1", seen("b"));
    on.set(&head, CheckState::Running);
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    on.sweep().await;
    assert_eq!(host.branches_updated().len(), 1);
    assert_eq!(host.change_of(2).unwrap().head_sha.as_ref(), Some(&head));
    assert_eq!(on.merged().len(), 1);
    // The head Althar made is no push of someone else's: it merges at it.
    on.set(&head, CheckState::Passed);
    on.sweep().await;
    assert_eq!(on.merged(), [(1, MergedHow::Merge), (2, MergedHow::Merge)]);
    assert_eq!(on.stage.host.merged()[1].head.as_deref(), Some(&*head));
    on.sweep().await;
    assert_eq!(on.errands(), ["done ", "done "]);
    // Don't merge on one that landed calls nothing off.
    line.unpress(behind, None).await.unwrap();
    on.settled().await;
    assert_eq!(on.errands(), ["done ", "done "]);
}

#[tokio::test]
async fn one_from_a_branch_others_build_on_is_never_brought_up_to_date_there() {
    for by in ["default", "protected", "kept"] {
        never_brought_up(by).await;
    }
}

/// One from its repository's default branch, one its host protects, or one its task keeps as the person's to push.
async fn never_brought_up(by: &str) {
    let on = Lined::new().await;
    let (host, listing) = (&on.stage.host, FakeListing::default());
    match by {
        "default" => drop(host.add_repository_as(&["meridian", "api"], "althar/round-up", listing)),
        "protected" => host.protect("althar/round-up"),
        _ => {
            let kept = "UPDATE external_links SET snapshot = json_set(snapshot, '$.guarded', json('true'))";
            on.stage.run(kept);
        }
    }
    host.write_to("main", None);
    on.press("one").await;
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    on.sweep().await;
    assert!(host.branches_updated().is_empty());
    assert_eq!(on.merged(), []);
    let expected = back(
        "Not merged: it can’t be brought up to date with main.",
        "one",
    );
    assert_eq!(on.shown().await, expected);
    let noted = "SELECT payload ->> '$.reason' FROM observations WHERE payload ->> '$.reason' LIKE 'it is from%'";
    let why = "it is from althar/round-up, a default or protected branch, which only the person pushes to";
    assert_eq!(on.stage.one::<String>(noted), why);
}

#[tokio::test]
async fn a_press_a_stop_cut_short_is_said_and_don_t_merge_is_done_again() {
    let mut on = Lined::new().await;
    on.stage.host.merge_queue();
    on.press("one").await;
    on.checks_are(CheckState::Passed);
    on.sweep().await;
    assert!(on.is_held().await);
    // Don't merge, stopped before its host was asked.
    let url = on.pressed("").url;
    on.stage
        .run("UPDATE errands SET state = 'cancelled', reason = 'The person called it off.'");
    on.note(&json!({ "press": "leave", "state": "left", "id": "test" }));
    on.stage.run(&format!(
        "INSERT INTO observations (id, project_id, subject_type, subject_id, kind, payload, source, observed_at)
           VALUES ('{}', '{PROJECT}', 'merge_line', 'press {}', 'let_go',
             '{{\"press\":\"leave\",\"taskId\":\"{TASK}\",\"url\":\"{url}\",\"id\":\"let\"}}', 'althar', '2026-11-02T09:00:00.000Z')",
        id("obs", 901),
        url.to_lowercase(),
    ));
    on.stage.later(1).await;
    on.stage.starts_again().await;
    on.stage.line.begin();
    on.settled().await;
    assert!(!on.is_held().await);
    assert_eq!(on.shown().await, Value::Null);
}

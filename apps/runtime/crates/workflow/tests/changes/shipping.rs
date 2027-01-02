//! What waits on a task's branches shipped: exactly the commits the person pressed on, once, whatever stopped Althar on the
//! way, and what can't go left to them.

use althar_connectors::errors::Reason;
use althar_connectors::testing::FakeFailure;
use althar_kit::errors::{ErrorCode, ShipRefusal};
use althar_record::json::Json;
use althar_record::{Envelope, fields};
use althar_rt_place::policy::revisions::starting_rules;
use althar_rt_place::settings::NewProjectDefaults;
use althar_rt_read::thread::ship::Route;
use althar_rt_store::decided_from::Sender;
use althar_rt_workflow::changes::ship::recovery::StuckAnswer;
use althar_rt_workflow::failed::Failed;

use crate::merged::id;
use crate::merging::code;
use crate::opening::{BRANCH, NEXT, ON, Ready};
use crate::pushing::head;
use crate::stage::{TASK, person};
use crate::support::home::{PERSON, PROJECT};
use crate::waiting::{commit, git};

const AT: &str = "2026-11-02T08:00:00.000Z";
pub const RUNS: &str = "SELECT state FROM runs ORDER BY rowid";
pub const OVER: [&str; 2] = ["succeeded", "succeeded"];
pub const SAID: &str =
    "SELECT content ->> '$.summary' FROM thread_items WHERE kind = 'step_result' ORDER BY sequence";
const HELD: &str = "SELECT count(*) FROM folders WHERE held_at IS NOT NULL";
/// A Ship at its publishing still, as a stop leaves it, whatever this one said of the write that failed.
pub const LEFT: &str = "DELETE FROM attention_requests;
    UPDATE node_attempts SET state = 'running' WHERE state = 'waiting_attention'";
const CALLS: &str =
    "SELECT payload ->> '$.why' FROM attention_requests WHERE kind = 'stuck' AND state = 'open'";
const LINES: &str =
    "SELECT content ->> '$.title' FROM thread_items WHERE kind = 'notice' ORDER BY sequence";

pub fn route(far: &str) -> Option<Route> {
    Some(Route {
        review: false,
        far: far.to_owned(),
    })
}

pub fn is_refused(failed: Failed, why: ShipRefusal) -> bool {
    matches!(code(failed), ErrorCode::ShipRefused { why: said } if said == why)
}

impl Ready {
    /// One whose pull request, #2, merged, with a commit after it: its plan has a lead alone, ending in a draft.
    pub async fn planned() -> Self {
        Self::merged_with(&[("c.txt", "three")]).await.with_plan("")
    }

    /// Its plan, with `more` steps after its lead's.
    pub fn with_plan(self, more: &str) -> Self {
        self.stage.run(&format!(
            r#"INSERT OR IGNORE INTO policies (id, project_id, revision, rules, created_by_actor_id, created_at)
                 VALUES ('{policy}', '{PROJECT}', 1, '{rules}', '{PERSON}', '{AT}');
               INSERT INTO workflow_definitions (id, name, created_at) VALUES ('{definition}', 'Task', '{AT}');
               INSERT INTO workflow_versions (id, definition_id, version, content_hash, definition, created_at)
                 VALUES ('{version}', '{definition}', 1, '{hash}', '{{}}', '{AT}');
               UPDATE runs SET policy_id = (SELECT id FROM policies ORDER BY revision LIMIT 1), workflow_version_id = '{version}', parameters =
                 '{{"steps":[{{"key":"implement","agentId":"codex","model":null,"skipped":false}}{more}],"reason":null,"end":"draft"}}'"#,
            rules = serde_json::to_string(&starting_rules(&NewProjectDefaults::default())).unwrap(),
            policy = id("pol", 1),
            definition = id("wdef", 1),
            version = id("wver", 1),
            hash = "0".repeat(64),
        ));
        self
    }

    /// One with its pull request open, and a commit after it that waits for Ship.
    pub async fn held() -> Self {
        let on = Self::new().await.with_plan("");
        on.open().await.unwrap();
        // The look it woke is over, so nothing but what a test does next asks the host.
        on.stage.home.background.settled().await;
        on.commits("c.txt", "three");
        on.holds();
        on
    }

    /// The last line its thread has of a step.
    pub fn said(&self) -> String {
        self.stage.column::<String>(SAID).pop().unwrap_or_default()
    }

    pub fn holds(&self) {
        self.stage
            .run("UPDATE folders SET held_at = '2026-11-02T09:00:00.000Z' WHERE access = 'write'");
    }

    pub async fn ship(&self, far: &str) -> Result<(), Failed> {
        self.ships(None, route(far)).await
    }

    pub async fn ships(&self, change: Option<&str>, route: Option<Route>) -> Result<(), Failed> {
        let changes = &self.stage.changes;
        let change = change.map(str::to_owned);
        let shipped = changes.ship(person(), TASK.to_owned(), change, route).await;
        self.stage.home.background.settled().await;
        shipped
    }

    /// Althar stops, and starts again.
    pub async fn restarts(&mut self, after_crash: bool) {
        self.stage.starts_again().await;
        self.stage.changes.carry_ships_on(after_crash);
        self.stage.home.background.settled().await;
    }

    pub async fn answers(&self, answer: StuckAnswer) -> Result<(), Failed> {
        let call = "SELECT id FROM attention_requests WHERE kind = 'stuck' ORDER BY rowid DESC";
        let call = self.stage.column::<String>(call).remove(0);
        let said = Envelope {
            command_id: id(
                "cmd",
                self.stage.column::<i64>("SELECT count(*) FROM decisions")[0] as u32 + 1,
            ),
            command_type: "attention.answer_stuck",
            actor_id: PERSON.to_owned(),
            on_behalf_of: None,
            device_id: crate::stage::DEVICE.to_owned(),
            aggregate_id: None,
            payload: Json::Null,
        };
        let changes = &self.stage.changes;
        let answered = changes
            .answer_stuck(said, Some(Sender::Window), call, answer)
            .await;
        self.stage.home.background.settled().await;
        answered
    }
}

fn again() -> StuckAnswer {
    StuckAnswer::Retry(fields! { "kind" => "retry", "agentId" => "codex" })
}

#[tokio::test]
async fn one_that_stands_open_and_can_t_be_read_is_sent_nothing_once_its_plan_steps_back() {
    let on = Ready::held().await;
    let theirs = on.there(BRANCH);
    on.stage.run(&format!(
        "UPDATE runs SET parameters = json_set(parameters, '$.end', 'none');
         INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, state, parameters, proposed_by_actor_id, proposed_at)
           SELECT '{}', project_id, id, (SELECT id FROM workflow_versions LIMIT 1), 'accepted', '{{\"keptOpen\":true,\"end\":\"none\"}}', created_by_actor_id, created_at FROM tasks WHERE id = '{TASK}';
         CREATE TRIGGER unread AFTER INSERT ON runs BEGIN
           UPDATE external_links SET snapshot = json_remove(snapshot, '$.words') WHERE kind = 'change';
         END",
        id("plan", 7),
    ));
    on.ship("push").await.unwrap();
    assert_eq!(on.there(BRANCH), theirs);
    assert_eq!(on.stage.column::<String>(CALLS), [""; 0]);
    assert_eq!(on.said(), "Kept here: nothing went up.");
}

#[tokio::test]
async fn after_a_merge_the_next_opens_as_far_as_its_route_goes_and_then_nothing_waits() {
    let on = Ready::planned().await;
    on.holds();
    on.ship("push").await.unwrap();
    let opened = on.opened();
    assert_eq!(opened.len(), 2, "{:?}", on.stage.lines());
    assert!(opened[1].draft);
    assert_eq!(on.said(), "Opened draft pull request #3.");
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
    assert_eq!(on.files_past_main(NEXT), ["c.txt"]);
    assert_eq!(on.stage.one::<String>(ON), NEXT);
    // Its commits were made again there, and what is held goes by those.
    assert_eq!(on.stage.one::<i64>(HELD), 0);
    let kept = "SELECT parameters ->> '$.ships.heads.ws_00000000000000000000000000000001' FROM runs ORDER BY rowid DESC LIMIT 1";
    assert_eq!(on.stage.one::<String>(kept), on.there(NEXT));
    assert_eq!(on.stage.one::<String>("SELECT state FROM tasks"), "open");
    let nothing = on.ship("push").await.unwrap_err();
    assert!(is_refused(nothing, ShipRefusal::Nothing));

    let on = Ready::planned().await;
    on.ship("ready").await.unwrap();
    assert!(!on.opened()[1].draft);
}

#[tokio::test]
async fn what_waits_goes_to_the_open_one_up_to_the_commit_pressed_on_and_no_further() {
    let on = Ready::held().await;
    let pressed = head(&on.work, "HEAD");
    // Its lead commits more as it goes up.
    let work = on.work.clone();
    let commits = move || commit(&work, "d.txt", "four");
    *on.meanwhile.lock().unwrap() = Some(Box::new(commits));
    on.ship("push").await.unwrap();
    assert_eq!(on.there(BRANCH), pressed);
    assert_eq!(on.said(), "Shipped 1 commit to PR #2.");
    assert_eq!(
        on.stage.one::<i64>(HELD),
        i64::from(head(&on.work, "HEAD") != pressed)
    );
    assert_eq!(on.opened().len(), 1);
    // And what came since is the next Ship's.
    if head(&on.work, "HEAD") == pressed {
        on.commits("d.txt", "four");
        on.holds();
    }
    on.ship("push").await.unwrap();
    assert_eq!(on.there(BRANCH), head(&on.work, "HEAD"));
    assert_eq!(on.stage.one::<i64>(HELD), 0);
}

#[tokio::test]
async fn stopped_at_any_step_it_carries_on_and_nothing_goes_twice() {
    for at in [
        "INSERT ON repository_changes",
        "INSERT ON external_links",
        "UPDATE OF state ON runs",
        "INSERT ON thread_items WHEN NEW.kind = 'step_result'",
    ] {
        let mut on = Ready::planned().await;
        on.stops_at(at);
        on.ship("push").await.unwrap();
        on.goes_on();
        on.stage.run(LEFT);
        on.restarts(true).await;
        assert_eq!(on.opened().len(), 2, "{at}");
        assert_eq!(
            on.stage.column::<String>(RUNS),
            OVER,
            "{at}: {:?}",
            on.stage.lines()
        );
        assert_eq!(on.stage.one::<i64>(HELD), 0, "{at}");
        let lines = on.stage.column::<String>(LINES);
        assert!(
            lines
                .iter()
                .any(|line| line == "Carried on after Althar restarted."),
            "{at}: {lines:?}"
        );
    }
}

#[tokio::test]
async fn an_answer_lost_as_it_opens_or_pushes_needs_the_person_and_is_one_pull_request() {
    let on = Ready::planned().await;
    on.stage.host.lose_opened();
    on.ship("push").await.unwrap();
    assert_eq!(
        on.stage.column::<String>(CALLS),
        ["failed_to_start"],
        "{:?}",
        on.stage.lines()
    );
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
    on.answers(again()).await.unwrap();
    assert_eq!(on.opened().len(), 2);
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
    assert_eq!(on.stage.column::<String>(CALLS), Vec::<String>::new());
    let closed = on.answers(again()).await.unwrap_err();
    assert!(matches!(code(closed), ErrorCode::AttentionClosed));
}

#[tokio::test]
async fn an_answer_lost_as_it_opens_and_shipped_afresh_is_one_pull_request() {
    let on = Ready::planned().await;
    on.stage.host.lose_opened();
    on.ship("push").await.unwrap();
    on.ship("push").await.unwrap();
    assert_eq!(on.opened().len(), 2);
    let runs = ["succeeded", "cancelled", "succeeded"];
    assert_eq!(on.stage.column::<String>(RUNS), runs);
    assert_eq!(on.stage.column::<String>(CALLS), Vec::<String>::new());
}

#[tokio::test]
async fn gone_on_without_it_the_task_is_ready_on_its_branch() {
    let on = Ready::planned().await;
    let no = FakeFailure::default();
    on.stage.host.fail_next("openChange", Reason::Rejected, no);
    on.ship("push").await.unwrap();
    assert_eq!(on.stage.column::<String>(CALLS), ["failed_to_start"]);
    let waits = on.answers(StuckAnswer::Wait).await.unwrap_err();
    assert!(matches!(code(waits), ErrorCode::NothingToWaitFor));
    let without = StuckAnswer::Abandon(fields! { "kind" => "abandon" });
    on.answers(without).await.unwrap();
    assert_eq!(on.opened().len(), 1);
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
}

#[tokio::test]
async fn crashed_on_twice_in_a_row_it_needs_the_person() {
    let mut on = Ready::planned().await;
    on.stops_at("INSERT ON external_links");
    on.ship("push").await.unwrap();
    on.stage.run(LEFT);
    on.restarts(true).await;
    on.stage.run(LEFT);
    on.restarts(true).await;
    assert_eq!(on.stage.column::<String>(CALLS), ["restarted"]);
    on.goes_on();
    // Quit and started, it still waits on the person, as crashes paused it.
    on.restarts(false).await;
    assert_eq!(on.stage.column::<String>(CALLS), ["restarted"]);
    on.answers(again()).await.unwrap();
    assert_eq!(on.opened().len(), 2);
}

#[tokio::test]
async fn its_review_first_sends_nothing_until_it_is_over() {
    let review = r#",{"key":"review","agentId":"claude","model":null,"skipped":false}"#;
    let on = Ready::merged_with(&[("c.txt", "three")]).await;
    let on = on.with_plan(review);
    on.ships(None, None).await.unwrap();
    on.stage.home.background.settled().await;
    // Its run waits on the review, which the runs begin: nothing is pushed, nor opened.
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded", "running"]);
    assert_eq!(on.opened().len(), 1);
}

#[tokio::test]
async fn a_folder_on_another_branch_or_moved_back_sends_nothing() {
    let on = Ready::held().await;
    let was = on.there(BRANCH);
    git(&on.work, &["switch", "-q", "-c", "spike"]);
    on.commits("e.txt", "a spike");
    on.ship("push").await.unwrap_err();
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded"]);
    git(&on.work, &["switch", "-q", BRANCH]);
    // Someone else's push is there already: nothing of theirs is lost, and the person is told.
    let theirs = on.root.path().join("theirs");
    git(
        on.root.path(),
        &["clone", "-q", "-b", BRANCH, "remote.git", "theirs"],
    );
    commit(&theirs, "f.txt", "theirs");
    git(&theirs, &["push", "-q", "origin", BRANCH]);
    let theirs = on.there(BRANCH);
    assert_ne!(theirs, was);
    let _ = on.ship("push").await;
    assert_eq!(on.there(BRANCH), theirs);
    assert_eq!(on.stage.one::<i64>(HELD), 1);
}

#[tokio::test]
async fn stopped_as_it_goes_to_the_open_one_its_commits_go_once_and_are_said_once() {
    for at in [
        "UPDATE ON repository_changes",
        "UPDATE OF held_at ON folders",
        "UPDATE OF state ON tasks",
        "UPDATE OF state ON runs",
    ] {
        let mut on = Ready::held().await;
        on.stops_at(at);
        on.ship("push").await.unwrap();
        on.goes_on();
        on.stage.run(LEFT);
        // More is committed before Althar starts again: it isn't what was pressed on.
        let pressed = head(&on.work, "HEAD");
        on.commits("d.txt", "four");
        on.restarts(true).await;
        assert_eq!(on.there(BRANCH), pressed, "{at}: {:?}", on.stage.lines());
        assert_eq!(on.stage.column::<String>(RUNS), OVER, "{at}");
        // How many went isn't known where they are on the host already.
        let shipped = on.stage.column::<String>(SAID).into_iter();
        let shipped = shipped.filter(|line| line.starts_with("Shipped"));
        assert_eq!(shipped.count(), 1, "{at}");
        assert_eq!(on.opened().len(), 1, "{at}");
    }
}

#[tokio::test]
async fn each_change_of_several_ships_in_turn_with_a_pull_request_of_its_own() {
    let on = Ready::new().await.with_plan("");
    on.changes_web();
    on.stage.run("UPDATE folders SET name = CASE id WHEN 'ws_00000000000000000000000000000001' THEN 'api' ELSE 'web' END");
    on.holds();
    // One pressed goes alone.
    on.ships(Some("web"), route("push")).await.unwrap();
    let opened: Vec<_> = on.opened().into_iter().map(|one| one.url).collect();
    assert!(
        matches!(&opened[..], [one] if one.contains("/web/")),
        "{opened:?} {:?}",
        on.stage.lines()
    );
    on.stage.later(5).await;
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
    on.ship("push").await.unwrap();
    on.stage.later(5).await;
    assert_eq!(on.opened().len(), 2, "{:?}", on.stage.lines());
    let none = on.ships(Some("nothing"), route("push")).await.unwrap_err();
    assert!(is_refused(none, ShipRefusal::Nothing));
}

#[tokio::test]
async fn what_only_brings_the_base_in_goes_as_it_is_with_no_run() {
    let on = Ready::new().await.with_plan("");
    on.open().await.unwrap();
    let theirs = on.root.path().join("theirs");
    git(on.root.path(), &["clone", "-q", "remote.git", "theirs"]);
    commit(&theirs, "main.txt", "main went on");
    git(&theirs, &["push", "-q", "origin", "main"]);
    let remote = on.remote.to_str().unwrap();
    git(
        &on.work,
        &["fetch", "-q", remote, "main:refs/remotes/origin/main"],
    );
    git(&on.work, &["merge", "-q", "--no-edit", "origin/main"]);
    on.holds();
    on.ship("push").await.unwrap();
    assert_eq!(on.there(BRANCH), head(&on.work, "HEAD"));
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded"]);
    assert_eq!(on.stage.one::<i64>(HELD), 0);
}

//! A thread's goal, worked toward turn after turn by its lead (packages/runtime/tests/sessions/goals.test.ts): set, changed
//! and cleared as it is, its lead started for it, lost, or not there, and carried on after a restart.

use std::sync::Arc;

use althar_kit::background::Latch;
use althar_rt_sessions::goals::rounds::{GoalReport, Reported, Reporter, report_goal};
use althar_rt_sessions::goals::{GoalLead, GoalSetter};
use althar_rt_sessions::sessions::pursuing::GoalAsked;
use althar_rt_store::live::TurnStopper;
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::{GoalControl, ThreadGoal, ThreadGoalStatus};
use serde_json::{Value, json};

use crate::chats::prompts;
use crate::common::support::home::THREAD;
use crate::going_wrong::{INPUTS, SESSIONS, led};
use crate::meanwhile::stopping_at_work;
use crate::support::{Runtime, runs, until};
use crate::turns::at_work;

const OBJECTIVE: &str = "Verify the migration";
const SAID: &str = "SELECT json_extract(content, '$.title') FROM thread_items WHERE kind = 'notice' ORDER BY sequence";
const GOAL: &str = "SELECT status, rounds, detail FROM thread_goals";

impl Runtime {
    async fn controls(
        &self,
        control: Value,
        by: GoalSetter,
        lead: Option<&str>,
    ) -> Result<Option<ThreadGoal>, ActError> {
        let control: GoalControl = serde_json::from_value(control).unwrap();
        let asked = GoalAsked {
            thread_id: THREAD.to_owned(),
            control,
            by,
            lead: lead.map(|agent_id| GoalLead {
                agent_id: agent_id.to_owned(),
                model: None,
                effort: None,
            }),
        };
        self.sessions().control_goal(None, asked).await
    }

    /// The person sets the goal, on a lead where there is none.
    async fn sets(&self, lead: Option<&str>) -> ThreadGoal {
        let set = json!({ "action": "set", "objective": OBJECTIVE });
        let set = self.controls(set, GoalSetter::Window, lead).await;
        set.unwrap().unwrap()
    }

    async fn does(&self, action: &str) -> Option<ThreadGoal> {
        let does = self.controls(json!({ "action": action }), GoalSetter::Window, None);
        does.await.unwrap()
    }

    /// The lead reports on the goal in the turn running now.
    async fn reports(&self, status: Reported, detail: &str) -> Result<&'static str, ActError> {
        let running = self.sessions().on(THREAD).unwrap();
        let turn = running.now().turn.as_ref().map(|turn| turn.id.clone());
        let by = Reporter {
            thread_id: THREAD.to_owned(),
            session_id: running.session_id.clone(),
            turn_id: turn.clone(),
        };
        let report = GoalReport {
            turn,
            status,
            detail: detail.to_owned(),
        };
        let kept =
            (self.home.ledger).write(None, move |writing| report_goal(writing, &by, &report));
        kept.await
    }

    async fn becomes(&self, goal: &str) {
        let is = until(goal, || self.rows(GOAL) == goal);
        self.as_time_goes(is).await;
        self.settled().await;
    }
}

/// A turn that stays open until it is stopped, or its lead ends it.
fn stays_open(runtime: &Runtime) {
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_is_worked_toward_until_it_is_out_of_turns() {
    let runtime = led(&Arc::default()).await;
    for _ in 0..12 {
        runtime.script.then("lead", json!([{ "say": "Further." }]));
    }
    let goal = runtime.sets(None).await;
    assert_eq!((goal.status, goal.rounds), (ThreadGoalStatus::Active, 0));
    let turns = runtime.turns(13).await;
    assert!(turns.iter().all(|state| state == "completed"));
    assert_eq!(runtime.rows(GOAL), r#"[["limited",12,null]]"#);
    let given = prompts(&runtime);
    assert_eq!(given.len(), 13);
    assert!(given[1].contains(OBJECTIVE) && given[1].contains("The person set an Althar goal."));
    assert!(
        given[12].contains("Continue from the current work"),
        "{}",
        given[12]
    );
    assert_eq!(
        runtime.rows(SAID),
        r#"[["You set a goal: Verify the migration"]]"#
    );
    // Resumed, it has its turns again.
    stays_open(&runtime);
    runtime.does("resume").await;
    at_work(&runtime, 14).await;
    assert_eq!(runtime.rows(GOAL), r#"[["active",1,null]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_starts_the_lead_it_names_and_ends_as_its_lead_reports() {
    let runtime = Runtime::start().await;
    stays_open(&runtime);
    runtime.sets(Some("codex")).await;
    at_work(&runtime, 1).await;
    assert!(prompts(&runtime)[0].contains(OBJECTIVE));
    assert_eq!(runtime.rows(GOAL), r#"[["active",1,null]]"#);
    let said = runtime
        .reports(Reported::Blocked, "Need staging access.")
        .await;
    assert!(said.unwrap().contains("Goal blocker recorded"));
    let sessions = runtime.sessions();
    sessions.interrupt(THREAD, None, false).await.unwrap();
    runtime.turns(1).await;
    assert_eq!(
        runtime.rows(GOAL),
        r#"[["blocked",1,"Need staging access."]]"#
    );
    assert_eq!(prompts(&runtime).len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_changed_paused_or_cleared_stops_its_own_turn_alone() {
    let runtime = led(&Arc::default()).await;
    stays_open(&runtime);
    runtime.sets(None).await;
    at_work(&runtime, 2).await;
    // Changed: the turn for it as it was ends, and the next is told of it as it is.
    stays_open(&runtime);
    let edit = json!({ "action": "edit", "objective": "Verify production" });
    runtime
        .controls(edit, GoalSetter::Socket, None)
        .await
        .unwrap();
    assert_eq!(runtime.turns(2).await, ["completed", "interrupted"]);
    at_work(&runtime, 3).await;
    let told = prompts(&runtime)[2].clone();
    assert!(
        told.contains("Verify production") && !told.contains(OBJECTIVE),
        "{told}"
    );
    assert!(told.contains("set through the local socket"), "{told}");
    runtime.does("pause").await;
    assert_eq!(runtime.turns(3).await[2], "interrupted");
    assert_eq!(runtime.rows(GOAL), r#"[["paused",1,null]]"#);
    assert_eq!(prompts(&runtime).len(), 3);
    // A turn the person's message began isn't the goal's to stop.
    runtime.script.then("lead", json!([{ "steered": "takes" }]));
    runtime.say("Look at this first").await;
    at_work(&runtime, 4).await;
    runtime.does("resume").await;
    assert_eq!(runtime.does("clear").await, None);
    runtime.settled().await;
    assert_eq!(runtime.turns(3).await.len(), 3);
    assert_eq!(
        runtime.rows(SAID),
        concat!(
            r#"[["You set a goal: Verify the migration"],"#,
            r#"["The goal was changed from another connection: Verify production"],"#,
            r#"["You paused the goal."],["You resumed the goal."],["You cleared the goal."]]"#,
        )
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_goes_before_the_goals_own_turn() {
    let runtime = led(&Arc::default()).await;
    let sent = crate::support::message(THREAD, "Check the local result first");
    runtime.sessions().send(sent).await.unwrap();
    stays_open(&runtime);
    runtime.sets(None).await;
    at_work(&runtime, 2).await;
    let told = prompts(&runtime)[1].clone();
    assert!(told.contains("Check the local result first"), "{told}");
    assert!(
        told.contains("Prioritize the person’s latest message"),
        "{told}"
    );
    // It is the person's turn, which counts as none of the goal's.
    assert_eq!(runtime.rows(GOAL), r#"[["active",0,null]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_whose_lead_is_lost_is_blocked_and_resumes_on_a_new_session() {
    let runtime = Runtime::start().await;
    stays_open(&runtime);
    runtime.sets(Some("codex")).await;
    at_work(&runtime, 1).await;
    let pid = (runtime.sessions().on(THREAD).unwrap().process.as_ref()).map(|process| process.pid);
    let pid = pid.unwrap();
    let killed = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status();
    assert!(killed.unwrap().success());
    until("it is gone", || !runs(pid)).await;
    let blocked = until("the goal is blocked", || {
        runtime.rows(GOAL).contains("blocked")
    });
    runtime.as_time_goes(blocked).await;
    runtime.settled().await;
    stays_open(&runtime);
    runtime.does("resume").await;
    at_work(&runtime, 2).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","lost"],["codex","active"]]"#
    );
    assert_eq!(runtime.rows(GOAL), r#"[["active",2,null]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_whose_turn_failed_goes_on_once_it_is_resumed() {
    let runtime = led(&Arc::default()).await;
    runtime.script.then("lead", json!([{ "fail": "service" }]));
    runtime.sets(None).await;
    let why = "The agent could not continue. Resume the goal to try again.";
    runtime
        .becomes(&json!([["blocked", 1, why]]).to_string())
        .await;
    stays_open(&runtime);
    runtime.does("resume").await;
    at_work(&runtime, 3).await;
    assert_eq!(runtime.rows(GOAL), r#"[["active",2,null]]"#);
    assert_eq!(runtime.rows(SESSIONS), r#"[["codex","active"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_with_no_lead_or_one_that_cannot_start_says_so() {
    let runtime = Runtime::start().await;
    runtime.sets(None).await;
    let why = "Choose a lead, then resume the goal.";
    runtime
        .becomes(&json!([["blocked", 0, why]]).to_string())
        .await;
    let resume = json!({ "action": "resume" });
    let resumed = runtime.controls(resume, GoalSetter::Window, Some("no-such-agent"));
    resumed.await.unwrap();
    let why = "The lead could not start. Check its connection and resume the goal.";
    runtime
        .becomes(&json!([["blocked", 0, why]]).to_string())
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_is_carried_on_after_a_restart_with_what_was_reported() {
    let runtime = Runtime::start().await;
    stays_open(&runtime);
    runtime.sets(Some("codex")).await;
    at_work(&runtime, 1).await;
    let report = runtime
        .reports(Reported::Progress, "The local migration passed.")
        .await;
    assert!(report.unwrap().contains("Goal progress recorded"));
    let runtime = runtime.restart().await;
    stays_open(&runtime);
    runtime.sessions().recover_queued();
    runtime.sessions().recover_goals();
    at_work(&runtime, 2).await;
    assert_eq!(runtime.rows(GOAL), r#"[["active",2,null]]"#);
    let told = prompts(&runtime)[1].clone();
    assert!(
        told.contains(OBJECTIVE) && told.contains("The local migration passed."),
        "{told}"
    );
    let done = runtime.reports(Reported::Complete, "Both passed.").await;
    assert!(done.unwrap().contains("evidence recorded"));
    assert_eq!(runtime.rows(GOAL), r#"[["complete",2,"Both passed."]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_no_lead_can_work_toward_here_changes_nothing() {
    let runtime = Runtime::where_it_may(Arc::new(crate::may_run::None(true.into()))).await;
    let set = json!({ "action": "set", "objective": OBJECTIVE });
    let set = runtime
        .controls(set, GoalSetter::Window, Some("codex"))
        .await;
    assert!(
        matches!(set, Err(ActError::Read(ReadError::Owed(_)))),
        "{set:?}"
    );
    assert_eq!(runtime.rows(GOAL), "[]");
    assert_eq!(runtime.rows(SAID), "[]");
}

/// The next launch carries on what waits and the goals under way: here, nothing.
async fn starts_nothing(runtime: &Runtime) {
    let (sessions, turns) = (runtime.rows(SESSIONS), prompts(runtime).len());
    runtime.sessions().recover_queued();
    runtime.sessions().recover_goals();
    runtime.settled().await;
    assert_eq!(runtime.rows(SESSIONS), sessions);
    assert_eq!(prompts(runtime).len(), turns);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_the_person_stopped_is_not_carried_on_by_the_next_launch() {
    for crashes in [false, true] {
        let runtime = led(&Arc::default()).await;
        stays_open(&runtime);
        runtime.sets(None).await;
        at_work(&runtime, 2).await;
        let stop = runtime.sessions().stop(THREAD, TurnStopper::Person);
        runtime.as_time_goes(stop).await.unwrap();
        assert_eq!(runtime.rows(GOAL), r#"[["paused",1,null]]"#);
        let runtime = match crashes {
            true => runtime.crash().await,
            false => runtime.restart().await,
        };
        starts_nothing(&runtime).await;
        stays_open(&runtime);
        runtime.does("resume").await;
        at_work(&runtime, 3).await;
        assert_eq!(runtime.rows(GOAL), r#"[["active",2,null]]"#);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goals_turn_the_person_interrupts_is_its_last_until_they_resume_it() {
    let runtime = led(&Arc::default()).await;
    stays_open(&runtime);
    runtime.sets(None).await;
    at_work(&runtime, 2).await;
    // What they said meanwhile goes, and the goal isn't gone on with after it.
    runtime.say("What have you found?").await;
    runtime
        .script
        .then("lead", json!([{ "say": "Two of three." }]));
    let you = Some(TurnStopper::Person);
    let interrupted = runtime.sessions().interrupt(THREAD, you, true);
    interrupted.await.unwrap();
    let turns = runtime.turns(3).await;
    assert_eq!(turns, ["completed", "interrupted", "completed"]);
    runtime.settled().await;
    assert!(!runtime.rows(INPUTS).contains("queued"));
    assert_eq!(runtime.rows(GOAL), r#"[["paused",1,null]]"#);
    assert_eq!(prompts(&runtime).len(), 3);
    // Althar's own stop of a turn leaves the goal as it was.
    stays_open(&runtime);
    runtime.does("resume").await;
    at_work(&runtime, 4).await;
    let stop = runtime.sessions().stop_agent(THREAD, None);
    runtime.as_time_goes(stop).await.unwrap();
    assert_eq!(runtime.rows(GOAL), r#"[["active",2,null]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_stopped_as_its_lead_starts_is_paused_and_no_failure() {
    let runtime = Runtime::start().await;
    let held = Arc::new(Latch::default());
    let holds = Some(held.clone());
    runtime.now.agents.says(|says| says.held = holds);
    runtime.sets(Some("codex")).await;
    until("its lead starts", || {
        runtime.rows(SESSIONS).contains("starting")
    })
    .await;
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    held.open();
    runtime.settled().await;
    assert_eq!(runtime.rows(GOAL), r#"[["paused",0,null]]"#);
    starts_nothing(&runtime).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_goal_resumed_as_its_lead_stops_is_gone_on_with_once_that_has_gone() {
    let runtime = led(&Arc::default()).await;
    stays_open(&runtime);
    runtime.sets(None).await;
    at_work(&runtime, 2).await;
    let runtime = stopping_at_work(runtime, async |runtime| {
        until("it is paused", || runtime.rows(GOAL).contains("paused")).await;
        stays_open(runtime);
        runtime.does("resume").await;
    })
    .await;
    at_work(&runtime, 3).await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","completed"],["codex","active"]]"#
    );
    assert_eq!(runtime.rows(GOAL), r#"[["active",2,null]]"#);
}

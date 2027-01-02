//! What Althar does about a turn that stalls, goes round in circles or runs past its budget
//! (packages/runtime/tests/sessions/stalls/stalls.test.ts, stallEdges.test.ts and what of
//! packages/runtime/tests/coordinator/coordinator.test.ts is theirs), over sessions the test stands in for: what is said in
//! the thread, what the agent is told, and what is stopped or started afresh.

mod common;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use althar_agents::connection::{SessionEvent, ToolCall};
use althar_record::json::Json;
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::stalls::watch::{GaveUp, GiveUp, Tried};
use althar_rt_sessions::stalls::{
    StallOptions, StallParts, StalledSessions, Stalls, Steps, tree_cpus,
};
use althar_rt_store::Reads;
use althar_rt_store::follow_ups::TurnStart;
use althar_rt_store::live::{Live, LiveEvent, TurnStopper};
use futures_util::FutureExt as _;
use futures_util::future::{BoxFuture, pending, ready};
use serde_json::json;

use common::support::home::{Home, PERSON, PROJECT, THREAD, list, text};

const EVERY: Duration = Duration::from_secs(30);
const GRACE: Duration = Duration::from_secs(60);
const PID: u32 = 7;

/// What the sessions were asked, in order, and how they answer.
#[derive(Default)]
struct Asked {
    asked: Vec<String>,
    /// A turn asked to stop goes on as it was.
    wedged: bool,
    /// What is sent isn't taken.
    deaf: bool,
    /// No session starts.
    never_starts: bool,
    pids: HashMap<String, u32>,
}

#[derive(Clone, Default)]
struct Sessions(Arc<Mutex<Asked>>);

impl Sessions {
    fn of(&self) -> MutexGuard<'_, Asked> {
        self.0.lock().unwrap()
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.of().asked)
    }
}

fn done(well: bool) -> BoxFuture<'static, Result<(), String>> {
    let done = if well { Ok(()) } else { Err("No".to_owned()) };
    ready(done).boxed()
}

impl StalledSessions for Sessions {
    fn pid(&self, thread_id: &str) -> Option<u32> {
        self.of().pids.get(thread_id).copied()
    }

    fn name_of(&self, agent_id: &str) -> String {
        match agent_id {
            "codex" => "Fake codex".to_owned(),
            // An agent no longer among those Althar lists is named by its id.
            other => other.to_owned(),
        }
    }

    fn tell<'a>(&'a self, _: &'a str, words: String) -> BoxFuture<'a, Result<(), String>> {
        let mut asked = self.of();
        asked.asked.push(format!("tell: {words}"));
        done(!asked.deaf)
    }

    fn interrupt<'a>(&'a self, _: &'a str, by: TurnStopper) -> BoxFuture<'a, Result<(), String>> {
        let mut asked = self.of();
        asked.asked.push(format!("interrupt: {}", by.as_str()));
        if asked.wedged {
            return pending().boxed();
        }
        done(true)
    }

    fn stop<'a>(&'a self, _: &'a str, by: TurnStopper) -> BoxFuture<'a, Result<(), String>> {
        self.of().asked.push(format!("stop {}", by.as_str()));
        done(true)
    }

    fn start_afresh<'a>(
        &'a self,
        _: &'a str,
        lead: LeadChoice,
        said: String,
    ) -> BoxFuture<'a, Result<(), String>> {
        let mut asked = self.of();
        let on = [&lead.model, &lead.effort].map(|of| of.clone().unwrap_or_default());
        asked.asked.push(format!(
            "afresh: {} {} {}: {said}",
            lead.agent_id, on[0], on[1]
        ));
        done(!asked.never_starts)
    }
}

/// The steps' part: which threads are a step's, what the person was asked, and how much was heard.
#[derive(Clone, Default)]
struct Runs {
    of_a_step: bool,
    given_up: Arc<Mutex<Vec<GiveUp>>>,
    heard: Arc<Mutex<usize>>,
}

impl Steps for Runs {
    fn needs_person<'a>(&'a self, give_up: &'a GiveUp) -> BoxFuture<'a, bool> {
        self.given_up.lock().unwrap().push(give_up.clone());
        ready(self.of_a_step).boxed()
    }

    fn heard<'a>(&'a self, _: &'a LiveEvent) -> BoxFuture<'a, ()> {
        *self.heard.lock().unwrap() += 1;
        ready(()).boxed()
    }
}

struct Case {
    home: Home,
    live: Live,
    sessions: Sessions,
    runs: Runs,
    stalls: Stalls,
}

/// What a thread stands on: its project, its task and who made them.
const STANDS_ON: &str = "
  INSERT INTO devices (id, name, created_at) VALUES ('dev_00000000000000000000000000000001', 'Mac', '2026-11-02T08:59:00.000Z');
  INSERT INTO actors (id, kind, display_name, created_at)
    VALUES ('act_00000000000000000000000000000001', 'person', 'You', '2026-11-02T08:59:00.000Z');
  INSERT INTO projects (id, name, slug, created_by_actor_id, created_at)
    VALUES ('proj_00000000000000000000000000000001', 'Checkout', 'checkout', 'act_00000000000000000000000000000001', '2026-11-02T08:59:00.000Z');
  INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
    VALUES ('task_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'Fix the total', 'fix-the-total', 'open',
      'act_00000000000000000000000000000001', '2026-11-02T08:59:10.000Z');";
const TASK: &str = "task_00000000000000000000000000000001";

/// A thread of that kind, its agent's latest session on `lead`.
fn seeded(kind: &str, (agent, model, effort): (&str, Option<&str>, Option<&str>)) -> Home {
    let home = Home::of(&Json::Fields(Vec::new()));
    home.beside.execute_batch(STANDS_ON).unwrap();
    let (owner, task) = match kind {
        "coordinator" => (Some(PERSON), None),
        _ => (None, Some(TASK)),
    };
    let at = "2026-11-02T09:00:00.000Z";
    let threads = "INSERT INTO threads (id, project_id, kind, owner_actor_id, task_id, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
    (home.beside)
        .execute(threads, (THREAD, PROJECT, kind, owner, task, at))
        .unwrap();
    let sessions = "INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, model, effort, state, started_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)";
    let later = "2026-11-02T09:30:00.000Z";
    for (n, state, at, agent, model, effort) in [
        (1, "completed", at, "earlier", Some("small"), Some("low")),
        (2, "active", later, agent, model, effort),
    ] {
        let id = format!("sess_{n:032x}");
        (home.beside)
            .execute(
                sessions,
                (id, PROJECT, THREAD, agent, model, effort, state, at),
            )
            .unwrap();
    }
    home
}

impl Case {
    fn over(home: Home, options: StallOptions, of_a_step: bool) -> Self {
        let (live, sessions) = (Live::new(), Sessions::default());
        let runs = Runs {
            of_a_step,
            ..Runs::default()
        };
        let parts = StallParts {
            live: live.clone(),
            reads: Reads::new(home.ledger.store().clone()),
            ledger: home.ledger.clone(),
            background: home.background.clone(),
            scope: Arc::clone(&home.scope),
            sessions: Arc::new(sessions.clone()),
            steps: Arc::new(runs.clone()),
        };
        Self {
            stalls: Stalls::watch(parts, options),
            home,
            live,
            sessions,
            runs,
        }
    }

    fn of(kind: &str) -> Self {
        Self::over(
            seeded(kind, ("codex", None, None)),
            StallOptions::default(),
            false,
        )
    }

    async fn settled(&self) {
        self.home.background.settled().await;
    }

    /// Time goes by, a look at a time, with what each comes to done.
    async fn passes(&self, minutes: u32) {
        for _ in 0..minutes * 2 {
            self.home.clock.advance(EVERY).await;
            self.settled().await;
        }
    }

    /// Over once the sessions were asked that many things, one of which may not be done.
    async fn asked_of(&self, count: usize) {
        let asked = async {
            while self.sessions.of().asked.len() < count {
                tokio::task::yield_now().await;
            }
        };
        let within = Duration::from_secs(30);
        let done = tokio::time::timeout(within, asked).await;
        assert!(done.is_ok(), "{:?}", self.sessions.asked());
    }

    async fn turn(&self, id: &str) {
        self.live.tell(LiveEvent::TurnStarted(TurnStart {
            thread_id: THREAD.to_owned(),
            turn_id: id.to_owned(),
            by_person: Some(false),
            persons_word: None,
        }));
        self.settled().await;
    }

    async fn call(&self, id: &str, title: &str, status: &str, input: serde_json::Value) {
        let call = json!({ "toolCallId": id, "title": title, "kind": "execute", "status": status, "rawInput": input });
        let call: ToolCall = serde_json::from_value(call).unwrap();
        self.live.tell(LiveEvent::Agent {
            thread_id: THREAD.to_owned(),
            event: Arc::new(SessionEvent::ToolCall(Box::new(call))),
        });
    }

    /// The same command fails three times.
    async fn circles(&self, round: &str) {
        for at in 1..=3 {
            let id = format!("{round}-{at}");
            self.call(&id, "npm test", "failed", json!({ "command": "npm test" }))
                .await;
        }
        self.settled().await;
    }

    /// Each notice in the thread: its title, its description where it has one, and `aside` where it is one.
    fn notices(&self) -> Vec<String> {
        let read = self
            .home
            .read("SELECT content FROM thread_items ORDER BY sequence");
        let notice = |row: &Json| {
            let content = Json::parse(text(&list(Some(row))[0])).unwrap();
            let said = |name| content.text_of(name);
            assert_eq!(said("source"), Some("runtime"));
            assert_eq!(said("severity"), Some("warning"));
            assert_eq!(said("about"), Some("stall"));
            [said("title"), said("description"), said("role")]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" | ")
        };
        list(Some(&read)).iter().map(notice).collect()
    }
}

const TOLD: &str = "tell: Your last turn showed no sign of work for 10 minutes, so Althar stopped it. Carry on with the task from where it stands.";

#[tokio::test]
async fn a_quiet_turn_is_told_to_carry_on_then_started_afresh_as_it_was_then_stopped() {
    let home = seeded("task", ("codex", Some("large"), Some("high")));
    let case = Case::over(home, StallOptions::default(), false);
    case.turn("u1").await;
    case.passes(9).await;
    assert_eq!(case.notices(), Vec::<String>::new());
    case.passes(1).await;
    assert_eq!(case.sessions.asked(), [TOLD, "interrupt: stall"]);
    case.turn("u2").await;
    case.passes(10).await;
    let afresh = "afresh: codex large high: Fake codex went quiet again. Started it afresh.";
    assert_eq!(case.sessions.asked(), [afresh]);
    case.turn("u3").await;
    case.passes(10).await;
    assert_eq!(case.sessions.asked(), ["stop stall"]);
    assert_eq!(
        case.notices(),
        [
            "Fake codex went quiet for 10 minutes. Told it to carry on. | aside",
            "Fake codex went quiet again after a fresh start. Stopped. | Start the lead again to carry on.",
        ]
    );
    let given_up = case.runs.given_up.lock().unwrap().clone();
    assert_eq!(given_up.len(), 1);
    assert_eq!(given_up[0].tried, [Tried::CarriedOn, Tried::Restarted]);
}

#[tokio::test]
async fn a_turn_quiet_in_a_tool_is_let_be_for_longer_and_told_which() {
    let case = Case::of("task");
    case.turn("u1").await;
    let docs = json!({ "path": "docs" });
    case.call("a", "Read docs", "in_progress", docs).await;
    case.passes(19).await;
    assert_eq!(case.sessions.asked(), Vec::<String>::new());
    case.passes(1).await;
    let told = &case.sessions.asked()[0];
    assert!(told.contains("for 20 minutes"), "{told}");
    assert!(told.contains("it. Read docs was still running."), "{told}");
}

#[tokio::test]
async fn one_that_goes_round_in_circles_is_told_to_try_another_way_then_only_its_turn_stops() {
    let home = seeded("task", ("aider", None, None));
    let case = Case::over(home, StallOptions::default(), false);
    case.turn("u1").await;
    // However late its rounds begin, each event is heard and what it came to is done by the time the runtime settles.
    let late = case.home.background.late(20);
    case.circles("a").await;
    drop(late);
    let asked = case.sessions.asked();
    let told = "tell: You ran `npm test` 3 times in a row, and it came out the same each time";
    assert!(asked[0].starts_with(told), "{}", asked[0]);
    assert_eq!(asked[1..], ["interrupt: stall"]);
    assert_eq!(*case.runs.heard.lock().unwrap(), 4);
    case.turn("u2").await;
    case.circles("b").await;
    assert_eq!(case.sessions.asked(), ["interrupt: loop"]);
    assert_eq!(
        case.notices(),
        [
            "aider ran the same command 3 times. Told it to try another way. | aside",
            "aider kept repeating a command. Stopped its turn. | Say what to do instead.",
        ]
    );
}

#[tokio::test]
async fn a_coordinator_that_cant_be_started_afresh_is_stopped() {
    let case = Case::of("coordinator");
    case.sessions.of().never_starts = true;
    case.turn("u1").await;
    case.passes(10).await;
    case.turn("u2").await;
    case.passes(10).await;
    let asked = case.sessions.asked();
    assert_eq!(asked.last().unwrap(), "stop stall");
    assert_eq!(
        case.notices()[1],
        "Fake codex went quiet again after a fresh start. Stopped. | Say something to start it again."
    );
}

#[tokio::test]
async fn a_step_needs_the_person_with_only_carrying_on_tried_where_its_lead_cant_start_again() {
    let home = seeded("task", ("codex", None, None));
    let case = Case::over(home, StallOptions::default(), true);
    case.sessions.of().never_starts = true;
    case.turn("u1").await;
    case.passes(10).await;
    case.turn("u2").await;
    case.passes(10).await;
    assert_eq!(case.sessions.asked().last().unwrap(), "stop stall");
    let given_up = case.runs.given_up.lock().unwrap().clone();
    assert_eq!(
        given_up,
        [GiveUp {
            thread_id: THREAD.to_owned(),
            why: GaveUp::Stalled,
            detail: None,
            tried: vec![Tried::CarriedOn],
        }]
    );
    // The call says it: the thread only what Althar did before.
    assert_eq!(case.notices().len(), 1);
}

#[tokio::test]
async fn a_turn_that_doesnt_stop_when_asked_is_started_afresh_and_let_go() {
    let case = Case::of("task");
    case.sessions.of().wedged = true;
    case.turn("u1").await;
    for _ in 0..19 {
        case.home.clock.advance(EVERY).await;
        case.settled().await;
    }
    case.home.clock.advance(EVERY).await;
    case.asked_of(2).await;
    case.home.clock.advance(GRACE).await;
    case.asked_of(3).await;
    let asked = case.sessions.asked();
    assert_eq!(
        asked[2],
        "afresh: codex  : Fake codex didn't stop when asked. Started it afresh."
    );
    // What still waited for its turn to stop waits no longer than twice the grace.
    case.home.clock.advance(GRACE).await;
    case.settled().await;
}

/// Stalls told by a budget alone.
fn budget(turns: u32, work: Duration) -> StallOptions {
    StallOptions {
        quiet: Duration::MAX,
        quiet_in_tool: Duration::MAX,
        turns,
        work,
        ..StallOptions::default()
    }
}

#[tokio::test]
async fn work_outside_a_step_is_held_to_no_budget() {
    let home = seeded("task", ("codex", None, None));
    let case = Case::over(home, budget(1, Duration::MAX), false);
    for turn in ["u1", "u2", "u3"] {
        case.turn(turn).await;
    }
    case.passes(1).await;
    assert_eq!(case.notices(), Vec::<String>::new());
    assert_eq!(case.sessions.asked(), Vec::<String>::new());
    assert_eq!(case.runs.given_up.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_step_past_its_budget_whose_turn_wont_stop_is_stopped() {
    let home = seeded("task", ("codex", None, None));
    let case = Case::over(home, budget(40, EVERY * 2), true);
    case.sessions.of().wedged = true;
    case.turn("u1").await;
    case.home.clock.advance(EVERY).await;
    case.settled().await;
    // A step begun on the thread has its budget whole again.
    case.stalls.fresh(THREAD);
    case.home.clock.advance(EVERY).await;
    case.settled().await;
    assert_eq!(case.sessions.asked(), Vec::<String>::new());
    case.home.clock.advance(EVERY).await;
    case.asked_of(1).await;
    case.home.clock.advance(GRACE).await;
    case.settled().await;
    assert_eq!(case.sessions.asked(), ["interrupt: loop", "stop loop"]);
    let given_up = case.runs.given_up.lock().unwrap().clone();
    assert_eq!(
        (given_up[0].why, given_up[0].detail.as_deref()),
        (GaveUp::OverBudget, Some("a minute"))
    );
    assert_eq!(case.notices(), Vec::<String>::new());
}

#[tokio::test]
async fn a_turn_whose_processes_work_is_let_be_and_only_theirs_are_asked_about() {
    let asked = Arc::new(Mutex::new(HashSet::new()));
    let (seen, used) = (Arc::clone(&asked), Arc::new(Mutex::new(0)));
    let busy = Arc::clone(&used);
    let options = StallOptions {
        cpu_of: Arc::new(move |pids| {
            seen.lock().unwrap().extend(pids.iter().copied());
            let mut used = used.lock().unwrap();
            *used += 20_000;
            ready(pids.into_iter().map(|pid| (pid, *used)).collect()).boxed()
        }),
        ..StallOptions::default()
    };
    let case = Case::over(seeded("task", ("codex", None, None)), options, false);
    let pids = HashMap::from([(THREAD.to_owned(), PID), ("thr_idle".to_owned(), 8)]);
    case.sessions.of().pids = pids;
    case.turn("u1").await;
    let build = json!({ "command": "npm run build" });
    case.call("a", "npm run build", "in_progress", build).await;
    case.passes(60).await;
    assert_eq!(case.sessions.asked(), Vec::<String>::new());
    assert_eq!(*asked.lock().unwrap(), HashSet::from([PID]));
    assert!(*busy.lock().unwrap() > 0);
}

#[tokio::test]
async fn one_that_cant_be_told_has_its_turn_left_as_it_is() {
    let case = Case::of("task");
    case.sessions.of().deaf = true;
    case.turn("u1").await;
    case.passes(10).await;
    assert_eq!(case.sessions.asked(), [TOLD]);
}

#[tokio::test]
async fn a_thread_no_session_ever_had_is_left_alone() {
    let case = Case::of("task");
    (case.home.beside)
        .execute("DELETE FROM provider_sessions", [])
        .unwrap();
    case.turn("u1").await;
    case.circles("a").await;
    assert_eq!(case.sessions.asked(), Vec::<String>::new());
    assert_eq!(case.notices(), Vec::<String>::new());
}

#[tokio::test]
async fn reads_every_process_asked_for_from_the_machine_in_one_listing() {
    let own = std::process::id();
    let gone = (1 << 22) + 12_345;
    let used = tree_cpus(vec![own, gone]).await;
    assert_eq!(used.keys().copied().collect::<Vec<_>>(), [own]);
    assert!(tree_cpus(Vec::new()).await.is_empty());
}

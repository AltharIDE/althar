//! What the person asks an agent for, done once on their word (`Errands::execute`), where what came of it is lost, refused or
//! done already: what the harness's scenarios (packages/runtime-conformance/scenarios/errands.ts) can't hold of it. What is
//! kept, held and resumed is held to the TypeScript's there.

#[path = "../../store/tests/support/mod.rs"]
mod support;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::Product;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::errands::notes::Happened;
use althar_rt_place::errands::step_words::SaidStep;
use althar_rt_store::Instance;
use althar_rt_workflow::errands::Errands;
use althar_rt_workflow::errands::settling::{Closing, Left};
use althar_rt_workflow::errands::taking::{
    Answer, Asked, Fresh, NotTaken, Now, Sending, Takes, ToDo,
};
use althar_rt_workflow::failed::Failed;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use futures_util::future::BoxFuture;

use support::home::{Home, PERSON, PROJECT, SESSION};

const AT: &str = "2026-11-02T08:00:00.000Z";
const SYSTEM: &str = "act_00000000000000000000000000000002";
const DEVICE: &str = "dev_00000000000000000000000000000001";
const LAUNCH: &str = "rt_00000000000000000000000000000001";
const COORDINATOR: &str = "thr_00000000000000000000000000000001";
const MESSAGE: &str = "input_00000000000000000000000000000001";
const TURN: &str = "turn_00000000000000000000000000000001";
const TARGET: &str = "https://github.test/kestrel/api/pull/1";

/// A coordinator in a turn the person's message began.
struct Stage {
    home: Home,
    errands: Errands,
}

impl Stage {
    fn new() -> Self {
        let home = Home::of(&Json::Null);
        let seed = format!(
            "INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '{AT}'),
               ('{SYSTEM}', 'system', 'Althar', '{AT}');
             INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{PROJECT}', 'kestrel', 'Kestrel', '{PERSON}', '{AT}');
             INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at) VALUES ('{COORDINATOR}', '{PROJECT}', 'coordinator', '{PERSON}', '{AT}');
             INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) VALUES ('{LAUNCH}', '{DEVICE}', 1, '1', '{AT}');
             INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, body, author_actor_id, disposition, state, sender_kind, accepted_at)
               VALUES ('{MESSAGE}', '{PROJECT}', '{COORDINATOR}', 1, 'cmd_00000000000000000000000000000001', 'Ask Mara to read it.', '{PERSON}', 'after_current', 'delivered', 'window', '{AT}');
             INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, origin, state, controller_generation, requested_at)
               VALUES ('{TURN}', '{PROJECT}', '{COORDINATOR}', '{SESSION}', 'person', 'delivered', 1, '{AT}');
             INSERT INTO turn_delivery_inputs (delivery_id, user_input_id, project_id, position) VALUES ('{TURN}', '{MESSAGE}', '{PROJECT}', 1);"
        );
        home.beside.execute_batch(&seed).unwrap();
        let instance = Instance {
            workspace_id: "ws_1".to_owned(),
            device_id: DEVICE.to_owned(),
            person_id: PERSON.to_owned(),
            system_id: SYSTEM.to_owned(),
            coordinator_id: String::new(),
        };
        let errands = Errands::new(
            home.ledger.clone(),
            instance,
            LAUNCH.to_owned(),
            home.clock.shared(),
        );
        Self { home, errands }
    }

    async fn asks(&self, asked: Asked, host: &Host) -> Result<String, String> {
        let todo = ToDo {
            asked,
            by: Box::new(host.clone()),
        };
        let done = self.errands.execute(&access(), todo).await;
        done.map_err(|failed| failed.says())
    }

    /// The titles of its thread's lines, oldest first.
    fn lines(&self) -> String {
        let lines = "SELECT content ->> '$.title' FROM thread_items WHERE kind = 'notice' ORDER BY sequence";
        self.home.read(lines).text()
    }

    fn receipts(&self) -> String {
        let kept = "SELECT state FROM mutation_receipts ORDER BY rowid";
        self.home.read(kept).text()
    }

    /// Keeps `step` as an errand on the message, waiting for nothing any more.
    async fn keeps(&self, step: Json) -> String {
        let task = format!(
            "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
               VALUES ('task_00000000000000000000000000000001', '{PROJECT}', 'Retry', 'retry', 'open', '{PERSON}', '{AT}');
             INSERT INTO threads (id, project_id, kind, task_id, created_at) VALUES ('thr_00000000000000000000000000000009', '{PROJECT}', 'task', 'task_00000000000000000000000000000001', '{AT}');
             INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, step, content, created_at)
               VALUES ('item_{}', '{PROJECT}', 'thr_00000000000000000000000000000009', 1, 'step_result', 'implement', '{{}}', '{AT}');",
            "9".repeat(32)
        );
        self.home.beside.execute_batch(&task).unwrap();
        let steps = vec![step];
        self.errands.keep(&access(), MESSAGE, steps).await.unwrap()
    }
}

fn access() -> Access {
    Access {
        role: Role::Coordinator,
        project_id: PROJECT.to_owned(),
        thread_id: COORDINATOR.to_owned(),
        session_id: SESSION.to_owned(),
        task_id: None,
        turn: None,
    }
}

fn request() -> Json {
    fields! { "reviewers" => Json::List(vec!["mara".into()]) }
}

fn asked() -> Asked {
    Asked {
        tool: "request_pull_request_reviewers",
        message: Some(MESSAGE.to_owned()),
        errand: None,
        step: None,
        target: TARGET.to_owned(),
        head: None,
        branch: None,
        request: request(),
        recurs: false,
        lands_within: None,
    }
}

fn step(key: &str) -> Json {
    let wait = fields! { "kind" => "lead_done", "target" => "retry" };
    fields! {
        "key" => key, "tool" => "request_pull_request_reviewers", "target" => TARGET, "request" => request(),
        "waits" => Json::List(vec![wait]),
    }
}

fn fresh(now: Now) -> Fresh {
    Fresh {
        now,
        head: None,
        branch: None,
        pushed_by: None,
        reason: None,
        answer: None,
    }
}

/// What a host does when asked: each read as said, then what each call comes to.
#[derive(Clone, Default)]
struct Host(Arc<Mutex<Playing>>);

#[derive(Default)]
struct Playing {
    reads: VecDeque<Fresh>,
    calls: VecDeque<Result<&'static str, ConnectorFailed>>,
    asked: usize,
    /// Run as a read is made, as what the person does meanwhile.
    meanwhile: Option<Box<dyn FnOnce() + Send>>,
}

impl Host {
    fn of(
        reads: impl IntoIterator<Item = Fresh>,
        calls: impl IntoIterator<Item = Result<&'static str, ConnectorFailed>>,
    ) -> Self {
        Self(Arc::new(Mutex::new(Playing {
            reads: reads.into_iter().collect(),
            calls: calls.into_iter().collect(),
            ..Playing::default()
        })))
    }

    fn was_asked(&self) -> usize {
        self.0.lock().unwrap().asked
    }
}

impl Takes for Host {
    fn read(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        let mut playing = self.0.lock().unwrap();
        if let Some(meanwhile) = playing.meanwhile.take() {
            meanwhile();
        }
        let read = playing.reads.pop_front().expect("no read was expected");
        Box::pin(async move { Ok(read) })
    }

    fn act<'a>(
        &'a mut self,
        _: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>> {
        let playing = self.0.clone();
        Box::pin(sending.send(Box::new(|_| Ok(())), async move {
            let mut playing = playing.lock().unwrap();
            playing.asked += 1;
            let answer = playing.calls.pop_front().expect("no call was expected");
            answer.map(|said| Answer::Done(said.to_owned()))
        }))
    }
}

fn failed(reason: Reason) -> ConnectorFailed {
    ConnectorFailed::new(Product::GitHub, reason, "The host said so.")
}

#[tokio::test]
async fn what_is_asked_twice_on_one_word_is_done_and_said_once() {
    let stage = Stage::new();
    let host = Host::of([fresh(Now::Ready)], [Ok("Asked Mara.")]);
    assert_eq!(stage.asks(asked(), &host).await.unwrap(), "Asked Mara.");
    // Another call of the same: its answer, with nothing asked of the host.
    assert_eq!(stage.asks(asked(), &host).await.unwrap(), "Asked Mara.");
    assert_eq!(host.was_asked(), 1);
    assert_eq!(stage.lines(), r#"[["Asked Mara."]]"#);
    assert_eq!(stage.receipts(), r#"[["confirmed"]]"#);
}

#[tokio::test]
async fn an_answer_lost_is_said_as_not_known_and_isn_t_asked_again_until_it_is_read_as_absent() {
    let stage = Stage::new();
    let lost = Err(failed(Reason::Unreachable));
    let reads = [Now::Ready, Now::Ready, Now::Absent].map(fresh);
    let host = Host::of(reads, [lost, Ok("Asked Mara.")]);
    let said = stage.asks(asked(), &host).await.unwrap_err();
    let unsure = "The action’s answer is uncertain: The host said so. It will be read back before another attempt.";
    assert_eq!(said, unsure);
    assert!(stage.lines().contains("Not sure this went through"));
    let said = stage.asks(asked(), &host).await.unwrap_err();
    assert!(said.starts_with("The earlier answer was lost."), "{said}");
    assert_eq!(host.was_asked(), 1);
    assert_eq!(stage.asks(asked(), &host).await.unwrap(), "Asked Mara.");
    assert_eq!(host.was_asked(), 2);
    assert_eq!(stage.receipts(), r#"[["failed"],["confirmed"]]"#);
}

#[tokio::test]
async fn an_answer_lost_is_asked_anew_once_it_could_no_longer_land() {
    let stage = Stage::new();
    let within = || Asked {
        lands_within: Some(Duration::from_secs(600)),
        ..asked()
    };
    let reads = [Now::Ready, Now::Ready, Now::Ready].map(fresh);
    let lost = Err(failed(Reason::InvalidResponse));
    let host = Host::of(reads, [lost, Ok("Asked Mara.")]);
    stage.asks(within(), &host).await.unwrap_err();
    stage.home.clock.advance(Duration::from_secs(599)).await;
    stage.asks(within(), &host).await.unwrap_err();
    stage.home.clock.advance(Duration::from_secs(1)).await;
    assert_eq!(stage.asks(within(), &host).await.unwrap(), "Asked Mara.");
    assert_eq!(host.was_asked(), 2);
}

#[tokio::test]
async fn what_its_host_refused_or_never_heard_is_said_not_done_and_may_be_asked_again() {
    let stage = Stage::new();
    let unsent = ConnectorFailed {
        undone: true,
        ..failed(Reason::Unreachable)
    };
    let reads = [Now::Ready, Now::Ready, Now::Ready].map(fresh);
    let calls = [
        Err(failed(Reason::Forbidden)),
        Err(unsent),
        Ok("Asked Mara."),
    ];
    let host = Host::of(reads, calls);
    for _ in 0..2 {
        let said = stage.asks(asked(), &host).await.unwrap_err();
        assert_eq!(said, "The host said so.");
    }
    let lines = stage.lines();
    assert_eq!(lines.matches("Couldn’t do this").count(), 2, "{lines}");
    assert_eq!(stage.asks(asked(), &host).await.unwrap(), "Asked Mara.");
}

#[tokio::test]
async fn what_may_come_again_is_done_again_only_where_a_read_says_it_is_not_done() {
    let stage = Stage::new();
    let again = || Asked {
        recurs: true,
        ..asked()
    };
    let reads = [Now::Ready, Now::Done, Now::Ready, Now::Done].map(fresh);
    let host = Host::of(reads, [Ok("Asked once."), Ok("Asked twice.")]);
    assert_eq!(stage.asks(again(), &host).await.unwrap(), "Asked once.");
    assert_eq!(stage.asks(again(), &host).await.unwrap(), "Asked once.");
    assert_eq!(stage.asks(again(), &host).await.unwrap(), "Asked twice.");
    assert_eq!(stage.asks(again(), &host).await.unwrap(), "Asked twice.");
    assert_eq!(host.was_asked(), 2);
    assert_eq!(stage.receipts(), r#"[["confirmed"],["confirmed"]]"#);
}

#[tokio::test]
async fn a_turn_that_ends_as_its_target_is_read_does_nothing() {
    let stage = Stage::new();
    let host = Host::of([fresh(Now::Ready)], []);
    let beside =
        althar_record::rusqlite::Connection::open(stage.home.root().join("profile.sqlite"));
    let beside = beside.unwrap();
    host.0.lock().unwrap().meanwhile = Some(Box::new(move || {
        let ends = "UPDATE turn_deliveries SET state = 'completed'";
        beside.execute(ends, []).unwrap();
    }));
    let said = stage.asks(asked(), &host).await.unwrap_err();
    assert_eq!(said, "An asked-for tool runs only during a live turn.");
    assert_eq!((host.was_asked(), stage.receipts()), (0, "[]".to_owned()));
}

#[tokio::test]
async fn an_action_is_refused_without_the_person_s_word_or_at_a_head_that_moved() {
    let stage = Stage::new();
    let nothing = Host::default();
    let unnamed = Asked {
        message: None,
        ..asked()
    };
    let said = stage.asks(unnamed, &nothing).await.unwrap_err();
    assert_eq!(
        said,
        "Name the person's message, or an errand and its step."
    );
    let other = Asked {
        message: Some("input_none".to_owned()),
        ..asked()
    };
    let said = stage.asks(other, &nothing).await.unwrap_err();
    assert!(
        said.starts_with("This needs the person's message"),
        "{said}"
    );
    let bound = Asked {
        head: Some("one".to_owned()),
        ..asked()
    };
    let moved = Fresh {
        head: Some("two".to_owned()),
        ..fresh(Now::Ready)
    };
    let host = Host::of([moved], []);
    let said = stage.asks(bound, &host).await.unwrap_err();
    assert!(said.starts_with("The head moved."), "{said}");
}

#[tokio::test]
async fn an_errand_s_step_is_taken_as_it_was_kept_and_ends_the_errand() {
    let stage = Stage::new();
    let errand = stage.keeps(step("ask")).await;
    let its = |target: &str| Asked {
        message: None,
        errand: Some(errand.clone()),
        step: Some("ask".to_owned()),
        target: target.to_owned(),
        ..asked()
    };
    let host = Host::of([fresh(Now::Ready)], [Ok("Asked Mara.")]);
    let said = stage.asks(its("elsewhere"), &host).await.unwrap_err();
    assert!(said.starts_with("This call does not match"), "{said}");
    assert_eq!(stage.asks(its(TARGET), &host).await.unwrap(), "Asked Mara.");
    let state = "SELECT state FROM errands";
    assert_eq!(stage.home.read(state).text(), r#"[["done"]]"#);
    assert!(stage.lines().ends_with(r#"["Asked Mara. Errand done"]]"#));
    // Asked once more, it is the same answer, and nothing more is said.
    assert_eq!(stage.asks(its(TARGET), &host).await.unwrap(), "Asked Mara.");
    assert_eq!(host.was_asked(), 1);
}

#[tokio::test]
async fn an_errand_someone_objects_to_as_it_is_read_is_held_and_one_that_ended_is_called_off() {
    for (now, state) in [(Now::Objection, "paused"), (Now::Ended, "cancelled")] {
        let stage = Stage::new();
        let errand = stage.keeps(step("ask")).await;
        let its = Asked {
            message: None,
            errand: Some(errand),
            step: Some("ask".to_owned()),
            ..asked()
        };
        let read = Fresh {
            reason: Some("Mara objects.".to_owned()),
            ..fresh(now)
        };
        let host = Host::of([read], []);
        let said = stage.asks(its, &host).await.unwrap_err();
        assert_eq!(said, "Mara objects.");
        let kept = "SELECT state, reason FROM errands";
        let kept = stage.home.read(kept).text();
        assert_eq!(kept, format!(r#"[["{state}","Mara objects."]]"#));
    }
}

fn closing(revision: i64, done: &[&str], left: Option<Left>) -> Closing {
    let happened = |key: &&str| Happened {
        said: format!("{key} is done already"),
        links: Vec::new(),
    };
    Closing {
        revision,
        done: done.iter().map(|key| (*key).to_owned()).collect(),
        happened: done.iter().map(happened).collect(),
        left,
    }
}

#[tokio::test]
async fn an_errand_settles_by_what_became_of_its_steps_only_where_it_still_stands_as_read() {
    let stage = Stage::new();
    let id = stage.keeps(step("ask")).await;
    let state = || stage.home.read("SELECT state, reason FROM errands").text();
    // Moved since it was read.
    let late = closing(7, &["ask"], None);
    stage.errands.settle(&id, late).await.unwrap();
    assert_eq!(state(), r#"[["open",null]]"#);
    let done = closing(1, &["ask"], None);
    stage.errands.settle(&id, done).await.unwrap();
    assert_eq!(state(), r#"[["done",null]]"#);
    assert!(
        stage
            .lines()
            .ends_with(r#"["Errand done: ask is done already"]]"#)
    );
}

#[tokio::test]
async fn an_errand_that_can_t_go_on_closes_with_what_the_person_can_do_but_not_while_its_own_call_is_out()
 {
    let stage = Stage::new();
    let id = stage.keeps(step("ask")).await;
    let left = Left {
        steps: vec![SaidStep {
            tool: "request_pull_request_reviewers".to_owned(),
            target: TARGET.to_owned(),
            ..SaidStep::default()
        }],
        happened: Happened {
            said: "#1 was closed without merging".to_owned(),
            links: Vec::new(),
        },
        can: Some("Reopen it and ask again.".to_owned()),
    };
    let lost = Err(failed(Reason::Unreachable));
    let host = Host::of([fresh(Now::Ready)], [lost]);
    let its = Asked {
        message: None,
        errand: Some(id.clone()),
        step: Some("ask".to_owned()),
        ..asked()
    };
    stage.asks(its, &host).await.unwrap_err();
    let ended = closing(1, &[], Some(left.clone()));
    stage.errands.settle(&id, ended).await.unwrap();
    let state = || stage.home.read("SELECT state, reason FROM errands").text();
    assert_eq!(state(), r#"[["open",null]]"#);
    let reads = "UPDATE mutation_receipts SET state = 'failed'";
    stage.home.beside.execute(reads, []).unwrap();
    let ended = closing(1, &[], Some(left));
    stage.errands.settle(&id, ended).await.unwrap();
    assert_eq!(
        state(),
        r#"[["cancelled","It can’t go on: #1 was closed without merging. Reopen it and ask again."]]"#
    );
}

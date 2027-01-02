//! A home whose tasks' first steps wait for places, with sessions on their threads as a test says they are.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::background::Scope;
use althar_kit::machine::pressure::{Cores, Memory, MemoryLevel, PressureReading};
use althar_kit::machine::size::Size;
use althar_record::json::Json;
use althar_record::rusqlite::types::FromSql;
use althar_rt_place::connections::connectivity::Connectivity;
use althar_rt_read::standing::line::Agent;
use althar_rt_read::standing::line::minding::{Minding, Session};
use althar_rt_read::standing::line::queue::{Order, Waiter, Waits};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::ports::PlaceAsked;
use althar_rt_store::ActError;
use althar_rt_store::follow_ups::{End, FollowUps, SessionEnd};
use althar_rt_store::live::{LeftShown, Live, LiveEvent};
use althar_rt_workers::enrolled::{Enrolled, Listed, Resume, WorkersHere};
use althar_rt_workflow::busy::agents::{Agents, OnTask};
use althar_rt_workflow::busy::{self, Busy, Hold, Starts};
use althar_wire::generated::PlacesWhy;
use futures_util::future::BoxFuture;

use crate::support::home::{Home, PERSON, PROJECT};

const AT: &str = "2026-11-02T08:00:00.000Z";
const DEVICE: &str = "dev_00000000000000000000000000000001";

pub const MACHINE: Size = Size {
    cores: 8,
    memory: 32 << 30,
};

pub fn task(n: u32) -> String {
    format!("task_{n:032}")
}

pub fn thread(n: u32) -> String {
    format!("thr_{n:032}")
}

pub fn session(n: u32) -> String {
    format!("sess_{n:032}")
}

/// The end of a task's session, as the person stops it.
pub fn stopped(n: u32) -> End {
    End::SessionEnded(SessionEnd {
        thread_id: thread(n),
        session_id: session(n),
        state: "completed".to_owned(),
        reason: Some("stopped".to_owned()),
        stopped_by: Some("person".to_owned()),
    })
}

/// The sessions a test has on its tasks' threads.
#[derive(Default)]
pub struct Stand {
    on: Mutex<Vec<OnTask>>,
    pub woken: Mutex<Vec<String>>,
    pub started: Mutex<Vec<String>>,
    /// What is done as the sessions are asked about, by who asks.
    pub asked: Mutex<Option<Box<dyn FnMut() + Send>>>,
}

impl Agents for Stand {
    fn on_tasks(&self) -> Vec<OnTask> {
        if let Some(asked) = &mut *self.asked.lock().unwrap() {
            asked();
        }
        self.on.lock().unwrap().clone()
    }

    fn wake(&self, thread_id: &str) {
        self.woken.lock().unwrap().push(thread_id.to_owned());
    }

    fn retire_idle<'a>(&'a self, thread_id: &'a str, session_id: &'a str) -> BoxFuture<'a, bool> {
        let mut on = self.on.lock().unwrap();
        let before = on.len();
        on.retain(|one| one.session.thread_id != thread_id || one.session.session_id != session_id);
        Box::pin(std::future::ready(on.len() < before))
    }

    fn start_last<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<bool, SessionError>> {
        self.started.lock().unwrap().push(thread_id.to_owned());
        Box::pin(async { Ok(false) })
    }
}

/// The workspace's workers, as a test has them.
#[derive(Default)]
pub struct Workers {
    pub enrolled: Mutex<Vec<Enrolled>>,
    /// The folders a returning task can go on in, by worker.
    pub joins: Mutex<Vec<(String, String)>>,
}

impl WorkersHere for Workers {
    fn enrolled(&self) -> Option<Vec<Enrolled>> {
        Some(self.enrolled.lock().unwrap().clone())
    }

    fn list(&self, _: &str) -> Vec<Listed> {
        Vec::new()
    }

    fn resume_of(&self, worker_id: &str, folder_id: &str) -> Option<Resume> {
        let joins = self.joins.lock().unwrap();
        let is_one =
            |(worker, folder): &(String, String)| worker == worker_id && folder == folder_id;
        joins.iter().any(is_one).then_some(Resume::Ready)
    }

    fn addresses(&self) -> Option<Vec<String>> {
        None
    }

    fn adds(&self) -> bool {
        true
    }

    fn release(&self) -> Option<String> {
        None
    }
}

/// The steps that were started, each with its place until the test lets go of it.
#[derive(Default)]
pub struct Steps {
    begun: Mutex<Vec<(Waiter, Hold)>>,
    /// Only a first step can be started.
    pub only_first: AtomicBool,
}

impl Starts for Steps {
    fn takes(&self, waiter: &Waiter) -> bool {
        waiter.order == Order::New || !self.only_first.load(Ordering::Relaxed)
    }

    fn start(&self, waiter: Waiter, place: Hold) -> BoxFuture<'static, Result<(), ActError>> {
        self.begun.lock().unwrap().push((waiter, place));
        Box::pin(async { Ok(()) })
    }
}

pub struct Stage {
    pub home: Home,
    pub busy: Busy,
    pub stand: Arc<Stand>,
    pub steps: Arc<Steps>,
    pub online: Connectivity,
    pub live: Live,
    /// What the computer says of its memory; none while it can't be asked.
    pub level: Arc<Mutex<Option<MemoryLevel>>>,
    pub ends: FollowUps,
    pub workers: Arc<Workers>,
    pub minding: Minding,
    scope: Scope,
}

impl Stage {
    /// One where as many agents work at once as `most` says.
    pub async fn of(most: i64) -> Self {
        let stage = Self::launching(most).await;
        stage.busy.launched();
        stage.ends.resume().await;
        stage.home.background.settled().await;
        stage
    }

    /// As `of`, its launch still under way: what a restart stopped may not wait again yet.
    pub async fn launching(most: i64) -> Self {
        let home = Home::of(&Json::Null);
        home.beside
            .execute_batch(&format!(
                "INSERT INTO devices (id, name, created_at) VALUES ('{DEVICE}', 'This computer', '{AT}');
                 INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '{AT}');
                 INSERT INTO projects (id, slug, name, created_by_actor_id, created_at)
                   VALUES ('{PROJECT}', 'meridian', 'Meridian', '{PERSON}', '{AT}');
                 INSERT INTO settings (key, value, updated_at) VALUES ('agents_at_once', '{most}', '{AT}');"
            ))
            .unwrap();
        let (stand, steps) = (Arc::new(Stand::default()), Arc::new(Steps::default()));
        let (online, live) = (Connectivity::default(), Live::new());
        let level = Arc::new(Mutex::new(Some(MemoryLevel::Normal)));
        let (asked, clock) = (level.clone(), home.background.clock().clone());
        let read = Mutex::new(0.0);
        let (minding, workers) = (Minding::default(), Arc::new(Workers::default()));
        minding.workers_are(workers.clone());
        let busy = Busy::new(busy::Parts {
            ledger: home.ledger.clone(),
            machine: MACHINE,
            connectivity: online.clone(),
            minding: minding.clone(),
            agents: stand.clone(),
            gives: true,
            pressure: Some(Arc::new(move || {
                let Some(level) = *asked.lock().unwrap() else {
                    return Box::pin(async { None });
                };
                let mut total = read.lock().unwrap();
                *total += 1000.0;
                let reading = PressureReading {
                    at: clock.now_millis(),
                    cores: Cores {
                        busy: *total / 10.0,
                        total: *total,
                        count: 8,
                    },
                    memory: Some(Memory {
                        used: 50.0,
                        total: 100.0,
                    }),
                    level: Some(level),
                    contention: Some(0.5),
                };
                Box::pin(async move { Some(reading) })
            })),
        });
        busy.starts(Waits::Step, steps.clone());
        let scope = home.scope.child();
        let ends = FollowUps::new(
            home.ledger.clone(),
            home.background.clone(),
            scope.child(),
            "rt_00000000000000000000000000000001".to_owned(),
        );
        busy.begin(&home.background, &scope, &live, &ends);
        let stage = Self {
            home,
            busy,
            stand,
            steps,
            online,
            live,
            level,
            ends,
            workers,
            minding,
            scope,
        };
        stage.home.background.settled().await;
        stage
    }

    /// A task whose run's first step waits for a place since the `n`th second, as `how`; nothing looks at it yet.
    pub fn waits_as(&self, n: u32, how: &str, parameters: &str) {
        self.under_way(n, parameters, "held", Some(how));
    }

    pub fn waits(&self, n: u32) {
        self.waits_as(n, "start", "{}");
    }

    /// A task whose lead's step runs, its session on its thread.
    pub fn at_work(&self, n: u32) {
        self.under_way(n, "{}", "running", None);
        self.turn_reached(n);
        self.on(n, |session| session.in_turn = true);
    }

    fn under_way(&self, n: u32, parameters: &str, state: &str, how: Option<&str>) {
        let since = format!("2026-11-02T08:00:{n:02}.000Z");
        let waiting = how.map_or("NULL".to_owned(), |how| {
            format!(r#"'{{"place":{{"how":"{how}"}},"since":"{since}"}}'"#)
        });
        let reason = how.map_or("NULL", |_| "'machine_busy'");
        let (task, thread, session) = (task(n), thread(n), session(n));
        self.run(&format!(
            "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
               VALUES ('{task}', '{PROJECT}', 'Task {n}', 'task-{n}', 'open', '{PERSON}', '{AT}');
             INSERT INTO threads (id, project_id, kind, task_id, created_at)
               VALUES ('{thread}', '{PROJECT}', 'task', '{task}', '{AT}');
             INSERT INTO runs (id, project_id, task_id, plan_id, workflow_version_id, policy_id, parameters, state, created_at)
               VALUES ('run_{n:032}', '{PROJECT}', '{task}', 'plan_{n:032}', 'wver_00000000000000000000000000000001', 'pol_00000000000000000000000000000001', '{parameters}', 'running', '{AT}');
             INSERT INTO workflow_executions (id, project_id, run_id, workflow_version_id, graph_revision, state, created_at)
               VALUES ('wexe_{n:032}', '{PROJECT}', 'run_{n:032}', 'wver_00000000000000000000000000000001', 1, 'running', '{AT}');
             INSERT INTO nodes (id, project_id, execution_id, node_key, iteration, type, added_in_revision, config, state, created_at)
               VALUES ('node_{n:032}', '{PROJECT}', 'wexe_{n:032}', 'implement', 0, 'agent', 1, '{{}}', 'running', '{AT}');
             INSERT INTO node_attempts (id, project_id, node_id, attempt_number, run_attempt_id, controller_generation, state,
                 hold_reason, output, admitted_at, provider_session_id)
               VALUES ('natt_{n:032}', '{PROJECT}', 'node_{n:032}', 1, 'ratt_{n:032}', 1, '{state}', {reason}, {waiting}, '{since}',
                 {session});",
            session = how.map_or(format!("'{session}'"), |_| "NULL".to_owned()),
        ));
    }

    /// A task an automation's run made, still under way.
    pub fn automated(&self, n: u32) {
        self.run(&format!(
            "INSERT INTO automation_occurrences (id, project_id, automation_id, definition, cause, slot, state, due_at, fired_at,
                 task_id)
               VALUES ('occ_{n:032}', '{PROJECT}', 'auto_{n:032}', 1, 'schedule', '{n}', 'running', '{AT}', '{AT}', '{task}');",
            task = task(n),
        ));
    }

    /// A task's accepted plan places it on a worker.
    pub fn placed(&self, n: u32, worker_id: &str) {
        self.run(&format!(
            "INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, parameters, proposed_by_actor_id, state, proposed_at,
                 decided_at)
               VALUES ('plan_{n:032}', '{PROJECT}', '{task}', 'wver_00000000000000000000000000000001',
                 '{{\"workerId\":\"{worker_id}\"}}', '{PERSON}', 'accepted', '{AT}', '{AT}');",
            task = task(n),
        ));
    }

    /// A task's folder, as a worker keeps it under its id.
    pub fn has_folder(&self, n: u32) -> String {
        let folder = format!("ws_{n:032}");
        self.run(&format!(
            "INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at)
               VALUES ('{folder}', '{PROJECT}', '{task}', 'bind_{n:032}', '{DEVICE}', 'write', '/work/{n}', 'main', 'task-{n}', 'ready', '{AT}');",
            task = task(n),
        ));
        folder
    }

    /// An agent of a task has had a turn: it is under way.
    pub fn turn_reached(&self, n: u32) {
        self.run(&format!(
            "INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state,
                 requested_at, delivered_at)
               VALUES ('turn_{n:032}', '{PROJECT}', '{thread}', '{session}', 1, 'completed', '{AT}', '{AT}');",
            thread = thread(n),
            session = session(n),
        ));
    }

    /// The step a task's lead was on is done.
    pub fn step_done(&self, n: u32) {
        self.run(&format!(
            "UPDATE node_attempts SET state = 'succeeded' WHERE id = 'natt_{n:032}'"
        ));
    }

    /// Changes the session on a task's thread, one idle where there is none yet.
    pub fn on(&self, n: u32, change: impl FnOnce(&mut Session)) {
        let mut on = self.stand.on.lock().unwrap();
        let at = on.iter().position(|one| one.session.thread_id == thread(n));
        let at = at.unwrap_or_else(|| {
            on.push(OnTask {
                session: Session {
                    agent: Agent {
                        task_id: task(n),
                        ..Agent::default()
                    },
                    thread_id: thread(n),
                    session_id: session(n),
                    of: "fake".to_owned(),
                    takes_turns: true,
                    left_works: true,
                    ..Session::default()
                },
                pid: None,
            });
            on.len() - 1
        });
        change(&mut on[at].session);
    }

    /// How many sessions are on a task's thread.
    pub fn sessions_on(&self, n: u32) -> usize {
        let on = self.stand.on.lock().unwrap();
        on.iter()
            .filter(|one| one.session.thread_id == thread(n))
            .count()
    }

    pub fn gone(&self, n: u32) {
        let mut on = self.stand.on.lock().unwrap();
        on.retain(|one| one.session.thread_id != thread(n));
    }

    /// A task's session is stopped, and what follows from its end begins.
    pub fn stops(&self, n: u32) {
        self.gone(n);
        self.ends.unowed(&stopped(n));
    }

    /// The end of a task's session, owed in the store what follows from it, as whatever ends one writes it first.
    pub fn end_is_owed(&self, n: u32) {
        self.run(&format!(
            "INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, state, started_at, ended_at)
               VALUES ('{session}', '{PROJECT}', '{thread}', 'fake', 'completed', '{AT}', '2099-01-01T00:00:00.000Z');
             INSERT INTO work_items (id, project_id, kind, subject_type, subject_id, state, available_at, claimed_by_instance_id,
                 lease_expires_at, created_at, updated_at)
               VALUES ('work_{n:032}', '{PROJECT}', 'session_ended', 'provider_session', '{session}', 'claimed', '{AT}',
                 'rti_00000000000000000000000000000001', '2099-01-01T00:00:00.000Z', '{AT}', '{AT}');",
            session = session(n),
            thread = thread(n),
        ));
    }

    /// How many hold a place now.
    pub fn busy(&self) -> i64 {
        self.busy.now(&self.home.beside).unwrap().busy
    }

    /// Something a session left running.
    pub fn leaves(&self, n: u32) {
        self.on(n, |session| {
            session.in_turn = false;
            session.left = vec![LeftShown {
                id: "bg_1".to_owned(),
                command: "bun run test".to_owned(),
                label: "bun run test".to_owned(),
                started_at: AT.to_owned(),
                ..LeftShown::default()
            }];
        });
    }

    /// The queue is looked at, and all that follows is over.
    pub async fn look(&self) {
        self.busy.wake();
        self.home.background.settled().await;
    }

    /// So many seconds go by.
    pub async fn later(&self, seconds: u64) {
        self.home.clock.advance(Duration::from_secs(seconds)).await;
        self.home.background.settled().await;
    }

    /// The tasks whose steps were started, in order.
    pub fn started(&self) -> Vec<String> {
        let begun = self.steps.begun.lock().unwrap();
        begun
            .iter()
            .map(|(one, _)| one.agent.task_id.clone())
            .collect()
    }

    /// The tasks held back for this computer's memory, of the first nine.
    pub fn held_back(&self) -> Vec<String> {
        let minds = self.minding.now();
        let held = |task: &String| minds.held_back(task) == Some(PlacesWhy::Memory);
        (1..10).map(task).filter(held).collect()
    }

    /// What was started is under way: its place is its step's.
    pub async fn let_go(&self) {
        let begun = std::mem::take(&mut *self.steps.begun.lock().unwrap());
        for (waiter, _) in &begun {
            let id = &waiter.id;
            self.run(&format!(
                "UPDATE node_attempts SET state = 'admitted', hold_reason = NULL, output = NULL WHERE id = '{id}'"
            ));
        }
        drop(begun);
        self.home.background.settled().await;
    }

    /// A turn of a task's lead asks for a place.
    pub async fn asks(&self, n: u32, by_person: bool) -> Option<Hold> {
        let asked = PlaceAsked {
            task_id: task(n),
            thread_id: thread(n),
            session_id: session(n),
            by_person,
            ..PlaceAsked::default()
        };
        let place = self.busy.turn(asked).await;
        self.home.background.settled().await;
        place
    }

    pub fn tell(&self, event: LiveEvent) {
        self.live.tell(event);
    }

    pub fn run(&self, sql: &str) {
        self.home.beside.execute_batch(sql).unwrap();
    }

    pub fn column<T: FromSql>(&self, query: &str) -> Vec<T> {
        let mut statement = self.home.beside.prepare(query).unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    /// Every task that waits, in the order they stand.
    pub fn line(&self) -> Vec<Option<String>> {
        self.column("SELECT line_at FROM tasks ORDER BY id")
    }

    pub async fn closes(self) {
        self.scope.close().await;
    }
}

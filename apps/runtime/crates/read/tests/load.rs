//! How hard this computer works, and Althar's part (packages/runtime/tests/read/usage/machineLoad.test.ts): read when asked,
//! and in the background while the meter is on and no window asks, at most once a moment however often; each task's agents, a
//! project's coordinator and its runs, each with what they started, however it has left their trees, and what ended between
//! two readings; work an earlier launch left running; Althar itself; and the last readings, started afresh after a gap. The
//! computer is a stand-in, read as each test says, with the environments it says, around the processes the store records.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::registry::{Adapters, Registry};
use althar_agents::system::Computer as System;
use althar_domain::{MovePolicy, SeededRandom, TaskState};
use althar_kit::background::{Background, Scope};
use althar_kit::clock::{Clock, SharedClock, Sleep, SteppedClock};
use althar_kit::machine::pressure::{Cores, Memory, MemoryLevel};
use althar_kit::machine::reader::{Listed, Listing};
use althar_kit::machine::reading::{Reading, Swap};
use althar_record::states::tasks::new_task;
use althar_record::{Ledger, Making, Options, Store, WriteError, set, sql};
use althar_rt_place::agents::Agents;
use althar_rt_place::launches::RunningLaunch;
use althar_rt_read::load::{Computer, EVERY, HISTORY, MachineLoad, Parts, SAMPLE, SETTLE};
use althar_rt_store::Reads;
use althar_wire::generated::Load;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

const AT: &str = "2026-12-01T09:00:00.000Z";
const NOW: i64 = 1_796_126_400_000;
const MB: u64 = 1024 * 1024;
/// The lead's process, the coordinator's, and a run's.
const LEAD: u32 = 412;
const COORDINATOR: u32 = 413;
const RUN: u32 = 414;

fn numbered(kind: &str, n: usize) -> String {
    format!("{kind}_{n:032}")
}

fn one(kind: &str) -> String {
    numbered(kind, 1)
}

/// Waiting out a first reading's moment moves the clock on by it, as it goes by for a window that waits.
struct Settling(SteppedClock);

impl Clock for Settling {
    fn now_millis(&self) -> i64 {
        self.0.now_millis()
    }

    fn sleep(&self, duration: Duration) -> Sleep {
        assert_eq!(duration, SETTLE);
        let clock = self.0.clone();
        Box::pin(async move { clock.advance(SETTLE).await })
    }
}

type Readings = Box<dyn Fn(u64) -> Reading + Send + Sync>;
type Marks = Box<dyn Fn(u32) -> Option<String> + Send + Sync>;

/// A computer read as a test says: its `n`th reading, how many were asked for and how many of them lean, and the processes
/// whose environments were.
struct Stand {
    reads: Readings,
    marks: Marks,
    asked: Mutex<Asked>,
}

#[derive(Clone, Default)]
struct Asked {
    reads: u64,
    lean: u64,
    marks: Vec<u32>,
}

impl Computer for Stand {
    fn read(&self, _at: i64, lean: bool) -> BoxFuture<'static, Option<Reading>> {
        let mut asked = self.asked.lock().unwrap();
        asked.reads += 1;
        asked.lean += u64::from(lean);
        let reading = (self.reads)(asked.reads);
        Box::pin(async move { Some(reading) })
    }

    fn marks(&self, pids: Vec<u32>) -> BoxFuture<'static, BTreeMap<u32, String>> {
        self.asked.lock().unwrap().marks.extend(&pids);
        let marks = pids
            .iter()
            .filter_map(|&pid| Some((pid, (self.marks)(pid)?)));
        let marks = marks.collect();
        Box::pin(async move { marks })
    }
}

/// A process with `cpu` milliseconds used.
fn listed(parent: u32, cpu: u64, megabytes: u64) -> Listed {
    Listed {
        parent,
        cpu,
        memory: megabytes * MB,
        started: None,
    }
}

/// The `n`th reading of four cores, a quarter of them busy, with these processes; none where they can't be listed.
fn reading(n: u64, reaped: bool, processes: Option<Vec<(u32, Listed)>>) -> Reading {
    Reading {
        at: i64::try_from(n).unwrap() * 3_000,
        cores: Cores {
            busy: n as f64 * 3_000.0,
            total: n as f64 * 12_000.0,
            count: 4,
        },
        memory: Memory {
            used: (8_000 * MB) as f64,
            total: (16_000 * MB) as f64,
        },
        swap: None,
        level: Some(MemoryLevel::Normal),
        listing: processes.map(|processes| Listing {
            processes: processes.into_iter().collect(),
            reaped,
        }),
    }
}

/// A computer on which nothing of Althar's runs.
fn quiet() -> Readings {
    Box::new(|n| reading(n, false, Some(Vec::new())))
}

fn no_marks() -> Marks {
    Box::new(|_| None)
}

/// A store with a project, its task and its coordinator, each with an agent at work, over a stand-in computer.
struct Home {
    ledger: Ledger,
    load: MachineLoad,
    stand: Arc<Stand>,
    clock: SteppedClock,
    background: Background,
    _scope: Scope,
}

impl Home {
    async fn on(reads: Readings) -> Self {
        Self::with(reads, no_marks(), Vec::new(), None).await
    }

    async fn with(
        reads: Readings,
        marks: Marks,
        runs: Vec<RunningLaunch>,
        app: Option<u32>,
    ) -> Self {
        let store = Store::open(Options::memory()).unwrap();
        let clock = SteppedClock::at(NOW);
        let making = Making::random_by(
            Arc::new(|| NOW),
            MovePolicy::refusing(),
            SeededRandom::new(1),
        );
        let ledger = Ledger::new(store.clone(), making, || {});
        kept(&ledger).await;
        let registry = Registry::new(System::here(), Adapters::new("node", "/nowhere")).unwrap();
        let stand = Arc::new(Stand {
            reads,
            marks,
            asked: Mutex::default(),
        });
        let (background, scope) = (Background::new(clock.shared()), Scope::new());
        let settling: SharedClock = Arc::new(Settling(clock.clone()));
        let load = MachineLoad::begin(Parts {
            reads: Reads::new(store),
            launch_id: one("rt"),
            agents: Agents::new(registry.agents().iter().cloned()),
            runs: Arc::new(move || runs.clone()),
            computer: stand.clone(),
            app,
            clock: settling,
            background: background.clone(),
            scope: scope.child(),
        });
        Self {
            ledger,
            load,
            stand,
            clock,
            background,
            _scope: scope,
        }
    }

    async fn now(&self) -> Arc<Load> {
        self.load.now().await.unwrap()
    }

    fn asked(&self) -> Asked {
        self.stand.asked.lock().unwrap().clone()
    }

    /// Turns the meter on, or off, and waits until its counters are read.
    async fn meter(&self, on: bool) {
        self.load.meter(on);
        self.background.settled().await;
    }

    /// A while goes by, whatever the background does in it done before more does.
    async fn goes_by(&self, by: Duration) {
        for _ in 0..by.as_millis() / 500 {
            self.clock.advance(Duration::from_millis(500)).await;
            self.background.settled().await;
        }
    }
}

/// The project and what works in it, by what the store keeps.
async fn kept(ledger: &Ledger) {
    let write = |writing: &althar_record::Writing<'_>| {
        let at = || AT.to_owned();
        writing.insert(&set!("devices"; "id" => one("dev"), "name" => "This Mac".to_owned(), "created_at" => at()))?;
        writing.insert(&set!("actors"; "id" => one("act"), "kind" => "person".to_owned(), "display_name" => "You".to_owned(), "created_at" => at()))?;
        writing.insert(&set!("runtime_instances"; "id" => one("rt"), "device_id" => one("dev"), "pid" => 1, "app_version" => "test".to_owned(), "started_at" => at()))?;
        for (n, name) in [(1, "Meridian"), (2, "Harbor")] {
            writing.insert(&set!("projects";
                "id" => numbered("proj", n),
                "name" => name.to_owned(),
                "slug" => name.to_lowercase(),
                "ink" => "rose".to_owned(),
                "created_by_actor_id" => one("act"),
                "created_at" => at(),
            ))?;
        }
        let task = set!("tasks";
            "id" => one("task"),
            "project_id" => one("proj"),
            "slug" => "retry-checkout".to_owned(),
            "title" => "Retry checkout".to_owned(),
            "created_by_actor_id" => one("act"),
            "created_at" => at(),
        );
        new_task(writing, TaskState::Open, task, "tests")?;
        for (n, pid) in [(1, LEAD), (2, COORDINATOR)] {
            let leads = n == 1;
            writing.insert(&set!("threads";
                "id" => numbered("thr", n),
                "project_id" => one("proj"),
                "task_id" => leads.then(|| one("task")),
                "owner_actor_id" => (!leads).then(|| one("act")),
                "kind" => if leads { "task" } else { "coordinator" }.to_owned(),
                "created_at" => at(),
            ))?;
            writing.insert(&set!("provider_sessions";
                "id" => numbered("sess", n),
                "project_id" => one("proj"),
                "thread_id" => numbered("thr", n),
                "agent_id" => "claude-code".to_owned(),
                "state" => "active".to_owned(),
                "started_at" => at(),
            ))?;
            writing.insert(&set!("processes";
                "id" => numbered("proc", n),
                "project_id" => one("proj"),
                "device_id" => one("dev"),
                "runtime_instance_id" => one("rt"),
                "provider_session_id" => numbered("sess", n),
                "purpose" => "agent".to_owned(),
                "executable" => "node".to_owned(),
                "pid" => i64::from(pid),
                "state" => "running".to_owned(),
                "launched_at" => at(),
            ))?;
        }
        Ok::<_, WriteError>(())
    };
    ledger.write(None, write).await.unwrap();
}

/// The task's row, as a reading says it.
fn task_row(cpu: impl Into<Value>, megabytes: u64, processes: u64) -> Value {
    json!({
        "kind": "task",
        "projectId": one("proj"),
        "project": "Meridian",
        "taskId": one("task"),
        "threadId": one("thr"),
        "title": "Retry checkout",
        "agent": { "id": "claude-code", "name": "Claude Code" },
        "cpu": cpu.into(),
        "memory": megabytes * MB,
        "processes": processes,
    })
}

fn rows(load: &Load) -> Value {
    serde_json::to_value(&load.shares).unwrap()
}

fn works(load: &Load) -> Vec<f64> {
    load.history.iter().map(|point| point.work.get()).collect()
}

#[tokio::test]
async fn seeds_the_counters_as_the_meter_turns_on_so_the_first_window_read_doesnt_wait_for_its_own()
{
    let home = Home::on(quiet()).await;
    assert_eq!(home.asked().reads, 0);
    home.meter(true).await;
    assert_eq!(home.asked().reads, 1);
    let first = home.now().await;
    assert_eq!(home.asked().reads, 2);
    assert_eq!(first.cpu.get(), 0.25);
    assert_eq!(first.history.len(), 1);
    assert_eq!(home.clock.now_millis(), NOW);
}

#[tokio::test]
async fn says_swap_where_the_computer_has_any_and_nothing_of_it_where_it_has_none() {
    let swap = Swap {
        used: 2_000 * MB,
        total: 8_000 * MB,
    };
    let swapped = move |n| Reading {
        swap: Some(swap),
        ..reading(n, false, Some(Vec::new()))
    };
    let said = Home::on(Box::new(swapped)).await.now().await;
    let said = said
        .swap
        .as_ref()
        .map(|swap| (swap.used.get(), swap.total.get()));
    assert_eq!(said, Some(((2_000 * MB) as f64, (8_000 * MB) as f64)));
    assert_eq!(Home::on(quiet()).await.now().await.swap, None);
}

#[tokio::test]
async fn waits_for_a_usable_interval_where_the_first_two_readings_fall_within_one_tick() {
    let ticks = |n: u64| {
        let ticked = if n == 2 { 1 } else { n };
        Reading {
            cores: reading(ticked, false, None).cores,
            ..reading(n, false, Some(Vec::new()))
        }
    };
    let home = Home::on(Box::new(ticks)).await;
    home.meter(true).await;
    assert_eq!(home.now().await.cpu.get(), 0.25);
    assert_eq!(home.asked().reads, 3);
    assert_eq!(home.clock.now_millis(), NOW + 500);
}

#[tokio::test]
async fn gives_the_cpu_without_making_up_parts_where_only_one_of_two_readings_lists_the_processes()
{
    let reads = |n| reading(n, n > 1, Some(vec![(123, listed(1, 100, 10))]));
    let home = Home::on(Box::new(reads)).await;
    home.meter(true).await;
    let first = home.now().await;
    assert_eq!(first.cpu.get(), 0.25);
    assert_eq!((&first.shares, &first.althar), (&None, &None));
    assert!(first.history.is_empty());
    home.meter(false).await;
    home.goes_by(Duration::from_secs(3)).await;
    let next = home.now().await;
    assert!(next.shares.is_some());
    assert_eq!(next.history.len(), 1);
}

#[tokio::test]
async fn reads_nothing_until_asked_then_the_whole_of_it_and_each_works_part_with_what_each_started()
{
    let reads = |n| {
        let processes = vec![
            (1, listed(0, n * 9_000, 10)),
            // The lead, and the test suite it runs.
            (LEAD, listed(1, n * 600, 100)),
            (900_001, listed(LEAD, n * 600, 50)),
            (COORDINATOR, listed(1, n * 300, 80)),
            (RUN, listed(1, n * 1_200, 30)),
        ];
        reading(n, false, Some(processes))
    };
    let run = RunningLaunch {
        pid: RUN,
        project_id: numbered("proj", 2),
        task_id: None,
    };
    let home = Home::with(Box::new(reads), no_marks(), vec![run], None).await;
    assert_eq!(home.asked().reads, 0);
    let load = home.now().await;
    // A first reading, then a second to measure from it.
    assert_eq!(home.asked().reads, 2);
    assert_eq!(load.cpu.get(), 0.25);
    assert_eq!(load.memory_used.get(), (8_000 * MB) as f64);
    assert_eq!(load.memory_total.get(), (16_000 * MB) as f64);
    assert_eq!(load.pressure.map(|level| level.as_str()), Some("normal"));
    let agent = json!({ "id": "claude-code", "name": "Claude Code" });
    let other = |kind: &str, project: (usize, &str), agent: Value, cpu: f64, megabytes: u64| {
        json!({
            "kind": kind,
            "projectId": numbered("proj", project.0),
            "project": project.1,
            "taskId": null,
            "threadId": null,
            "title": null,
            "agent": agent,
            "cpu": cpu,
            "memory": megabytes * MB,
            "processes": 1,
        })
    };
    // Most CPU first; the same CPU, most memory first.
    let expected = json!([
        task_row(0.1, 150, 2),
        other("run", (2, "Harbor"), Value::Null, 0.1, 30),
        other("coordinator", (1, "Meridian"), agent, 0.025, 80),
    ]);
    assert_eq!(rows(&load), expected);
    assert_eq!(load.history.len(), 1);
    assert_eq!(load.history[0].cpu.get(), 0.25);
    assert!((works(&load)[0] - 0.225).abs() < 1e-9);
    // Asked again at once, as a second window would, it is the same reading.
    assert!(Arc::ptr_eq(&load, &home.now().await));
    assert_eq!(home.asked().reads, 2);
}

#[tokio::test]
async fn counts_a_tasks_run_as_the_tasks_and_its_lead_names_its_agent() {
    let reads = |n| {
        let processes = vec![
            (LEAD, listed(1, n * 300, 40)),
            (RUN, listed(1, n * 900, 20)),
        ];
        reading(n, false, Some(processes))
    };
    let run = RunningLaunch {
        pid: RUN,
        project_id: one("proj"),
        task_id: Some(one("task")),
    };
    let home = Home::with(Box::new(reads), no_marks(), vec![run], None).await;
    assert_eq!(rows(&*home.now().await), json!([task_row(0.1, 60, 2)]));
}

#[tokio::test]
async fn starts_the_readings_afresh_after_a_gap_and_keeps_two_minutes_of_them() {
    let home = Home::on(quiet()).await;
    for _ in 0..HISTORY + 5 {
        home.now().await;
        home.clock.advance(EVERY).await;
    }
    let kept = home.now().await;
    assert_eq!(kept.history.len(), HISTORY);
    // Nothing of Althar's runs: its part is none, not unknown.
    assert_eq!(kept.shares, Some(Vec::new()));
    // Not asked for a while: what it read last is too old to measure from.
    home.clock.advance(EVERY * 4 + SETTLE).await;
    let reads = home.asked().reads;
    assert_eq!(home.now().await.history.len(), 1);
    assert_eq!(home.asked().reads, reads + 2);
}

#[tokio::test]
async fn fills_the_history_while_no_window_asks_from_lean_readings_once_the_app_says_the_meter_is_on()
 {
    let home = Home::on(Box::new(|n| {
        reading(n, false, Some(vec![(LEAD, listed(1, 600, 5))]))
    }))
    .await;
    // The meter is off until the app says: nothing is read, however long it waits.
    home.goes_by(SAMPLE * 3).await;
    assert_eq!(home.asked().reads, 0);

    home.meter(true).await;
    home.goes_by(SAMPLE * 6).await;
    // Read on its own, and lean: no window asked.
    let asked = home.asked();
    assert_eq!((asked.reads, asked.lean), (7, 7));

    // A window opening now hears the trace from its start at once, for one full reading of its own.
    home.goes_by(EVERY).await;
    let load = home.now().await;
    assert_eq!(load.history.len(), 7);
    let asked = home.asked();
    assert_eq!((asked.reads, asked.lean), (8, 7));
    assert_eq!(load.memory_used.get(), (8_000 * MB) as f64);
    assert!(load.history.iter().all(|point| point.cpu.get() == 0.25));

    // Nor is it read on its own while a window just asked.
    home.goes_by(Duration::from_millis(500)).await;
    assert_eq!(home.asked().reads, 8);

    // The meter turned off, nothing is read again.
    home.meter(false).await;
    home.goes_by(SAMPLE * 4).await;
    assert_eq!(home.asked().reads, 8);

    // What was read last is too old to measure from by then: one point, where it begins, never padded.
    let afresh = home.now().await;
    assert_eq!(afresh.history.len(), 1);
    assert_eq!(home.asked().reads, 10);
}

#[tokio::test]
async fn says_althars_part_is_unknown_where_processes_cant_be_listed_and_measures_only_from_a_listing_before()
 {
    // The first two readings can't list processes; every one after can.
    let home = Home::on(Box::new(|n| {
        let processes = (n > 2).then(|| vec![(LEAD, listed(1, n * 600, 5))]);
        reading(n, false, processes)
    }))
    .await;
    assert_eq!(home.now().await.shares, None);
    // The listing is back: what each holds shows at once, and its CPU from the reading after.
    home.clock.advance(EVERY).await;
    assert_eq!(rows(&*home.now().await), json!([task_row(0, 5, 1)]));
    home.clock.advance(EVERY).await;
    assert_eq!(rows(&*home.now().await), json!([task_row(0.05, 5, 1)]));
}

#[tokio::test]
async fn counts_as_a_tasks_a_server_its_lead_left_in_the_background_and_what_ended_between_two_readings()
 {
    let reads = |n| {
        let born = |started, listed: Listed| Listed {
            started: Some(started),
            ..listed
        };
        // At the second reading the lead's time counts its test run's, which ended in between, and a check's that started
        // and ended in between: 600 its own, 300 and 900 the run's, 1,500 the check's.
        let lead = if n == 1 {
            600
        } else {
            1_200 + 300 + 900 + 1_500
        };
        let mut processes = vec![
            (1, born(0, listed(0, n * 9_000, 10))),
            (LEAD, born(1, listed(1, lead, 100))),
            // The dev server it started in the background, left to launchd once its shell ended.
            (900_002, born(3, listed(1, n * 300, 40))),
            // Someone else's, and another Althar's.
            (900_003, born(4, listed(1, n * 3_000, 500))),
            (900_004, born(5, listed(1, n * 3_000, 500))),
        ];
        if n == 1 {
            processes.push((900_001, born(2, listed(LEAD, 300, 50))));
        }
        reading(n, true, Some(processes))
    };
    let marks = |pid| match pid {
        900_002 => Some(format!("task:{}", one("task"))),
        900_004 => Some("task:another-althars".to_owned()),
        _ => None,
    };
    let home = Home::with(Box::new(reads), Box::new(marks), Vec::new(), None).await;
    // Its lead's work since, its run's and the check's, and its server's: 3,300 ms of 12,000.
    assert_eq!(rows(&*home.now().await), json!([task_row(0.275, 140, 2)]));
    // Each process no tree reaches has its environment read once, however many readings there are.
    home.clock.advance(EVERY).await;
    home.now().await;
    let asked = home.asked().marks;
    assert_eq!(asked.iter().filter(|&&pid| pid == 900_002).count(), 1);
    assert!(!asked.contains(&LEAD));
}

#[tokio::test]
async fn counts_what_an_earlier_launchs_agent_left_running_as_its_works_as_the_store_knows_it() {
    let reads = |n| {
        let processes = vec![
            (700, listed(1, n * 1_200, 30)),
            (701, listed(1, n * 600, 20)),
            (702, listed(1, n * 300, 10)),
        ];
        reading(n, false, Some(processes))
    };
    let marks = |pid| match pid {
        700 => Some(format!("task:{}", one("task"))),
        701 => Some(format!("coordinator:{}", one("proj"))),
        702 => Some(format!("run:{}", numbered("proj", 2))),
        _ => None,
    };
    let home = Home::with(Box::new(reads), Box::new(marks), Vec::new(), None).await;
    // Its agents are no longer this launch's, as after a restart: what they started still runs.
    let ended = sql!("UPDATE processes SET state = 'exited', ended_at = launched_at");
    let ended = home.ledger.write(None, move |writing| {
        writing.run(ended, [])?;
        Ok::<_, WriteError>(())
    });
    ended.await.unwrap();
    let load = home.now().await;
    let shares = load.shares.as_ref().unwrap();
    assert_eq!(
        serde_json::to_value(&shares[0]).unwrap(),
        task_row(0.1, 30, 1)
    );
    let rest: Vec<_> = (shares[1..].iter())
        .map(|share| {
            let agent = share.agent.as_ref().map(|agent| agent.name.as_str());
            (
                share.kind.as_str(),
                share.project.as_str(),
                agent,
                share.cpu.get(),
            )
        })
        .collect();
    assert_eq!(
        rest,
        [
            ("coordinator", "Meridian", Some("Claude Code"), 0.05),
            ("run", "Harbor", None, 0.025),
        ]
    );
}

#[tokio::test]
async fn counts_althar_itself_the_app_and_what_it_started_that_is_no_works() {
    let reads = |n| {
        let processes = vec![
            (50, listed(1, n * 900, 200)),
            // Its runtime, which started the lead.
            (51, listed(50, n * 300, 100)),
            (LEAD, listed(51, n * 600, 80)),
        ];
        reading(n, false, Some(processes))
    };
    let home = Home::with(Box::new(reads), no_marks(), Vec::new(), Some(50)).await;
    let load = home.now().await;
    assert_eq!(
        serde_json::to_value(&load.althar).unwrap(),
        json!({ "cpu": 0.1, "memory": 300 * MB, "processes": 2 })
    );
    assert_eq!(rows(&load), json!([task_row(0.05, 80, 1)]));
    assert!((works(&load)[0] - 0.15).abs() < 1e-9);
}

//! Tasks their plans placed on the workspace's workers (busyWorkerSideBySide.test.ts and busyWorkerUpdate.test.ts there): each takes a
//! place there, by the worker's own number, and none here.

use althar_kit::machine::pressure::MemoryLevel;
use althar_rt_read::standing::line::minding::Minding;
use althar_rt_read::standing::line::on_workers::{Load, loads};
use althar_rt_read::standing::line::{places, queued};
use althar_rt_workers::enrolled::Enrolled;
use althar_rt_workers::runs::pool::Connected;
use althar_rt_workers::runs::said::{Capacity, Platform};
use althar_rt_workers::runs::updates::UpdateState;
use althar_rt_workflow::busy::Entering;
use althar_rt_workflow::places::set_worker_at_once;
use serde_json::Value;

use crate::stage::{Stage, task};

const WORKER: &str = "wrk_77777777777777777777777777777777";

fn capacity(cores: u32, free_gb: u32, all_gb: Option<u32>) -> Capacity {
    Capacity {
        platform: Platform::Linux,
        architecture: "x64",
        cpu_cores: cores,
        free_memory_mib: free_gb * 1024,
        free_disk_mib: 50 * 1024,
        total_memory_mib: all_gb.map(|gb| gb * 1024),
        cpu_percent: None,
    }
}

/// One that runs tasks side by side.
fn worker(capacity: Option<Capacity>) -> Enrolled {
    Enrolled {
        worker_id: WORKER.to_owned(),
        name: Some("hermes-box".to_owned()),
        live: Some(Connected {
            worker_id: WORKER.to_owned(),
            is_side_by_side: true,
            capacity,
            ..Connected::default()
        }),
        ..Enrolled::default()
    }
}

/// One of an older release, holding a folder.
fn older(folder_id: Option<String>) -> Enrolled {
    let mut worker = worker(None);
    let live = worker.live.as_mut().unwrap();
    live.is_side_by_side = false;
    live.is_busy = folder_id.is_some();
    worker.folder_id = folder_id;
    worker
}

impl Stage {
    fn worker_is(&self, worker: Enrolled) {
        *self.workers.enrolled.lock().unwrap() = vec![worker];
    }

    fn waits_there(&self, n: u32) {
        self.waits(n);
        self.placed(n, WORKER);
    }

    fn load(&self) -> Load {
        let (connection, minding) = (&self.home.beside, &self.minding);
        let places = places(connection, crate::stage::MACHINE, minding).unwrap();
        let mut all = loads(connection, minding, &places.holders).unwrap();
        all.remove(WORKER).unwrap()
    }

    /// What a task's card says it waits for.
    fn says(&self, n: u32) -> Value {
        let (connection, minding) = (&self.home.beside, &self.minding);
        let places = places(connection, crate::stage::MACHINE, minding).unwrap();
        queued(connection, &places, &task(n)).unwrap().unwrap()
    }

    async fn number(&self, count: Option<i64>) {
        let ledger = &self.home.ledger;
        let set = ledger.write(None, move |writing| {
            set_worker_at_once(writing, WORKER, count)
        });
        set.await.unwrap();
        self.busy.says_again();
        self.home.background.settled().await;
    }
}

#[tokio::test]
async fn a_worker_takes_as_many_as_its_number_and_none_of_the_places_here() {
    let stage = Stage::of(1).await;
    stage.worker_is(worker(Some(capacity(8, 12, Some(16)))));
    stage.number(Some(2)).await;
    stage.at_work(1);
    for n in [2, 3, 4] {
        stage.waits_there(n);
    }
    stage.waits(5);
    stage.look().await;
    assert_eq!(stage.started(), [task(2), task(3)]);
    stage.let_go().await;
    let now = stage.busy.now(&stage.home.beside).unwrap();
    assert_eq!((now.busy, now.on_workers, now.waiting), (1, 2, 2));
    let load = stage.load();
    assert_eq!((load.running.len(), load.is_full), (2, true));
    let says = stage.says(4);
    assert_eq!(
        (&says["worker"], &says["busy"], &says["atOnce"]),
        (&"hermes-box".into(), &2.into(), &2.into())
    );
    assert_eq!(says["holders"].as_array().unwrap().len(), 2);
    // What waits for a place here says nothing of the worker, and counts none that runs there.
    let says = stage.says(5);
    assert_eq!((&says["busy"], says.get("worker")), (&1.into(), None));
    // Its number raised, what waits for it starts; its default takes three.
    stage.number(None).await;
    assert_eq!(stage.started(), [task(4)]);
    assert_eq!(stage.load().at_once.own, None);
}

#[tokio::test]
async fn work_on_a_worker_starts_though_this_computer_is_short_of_memory() {
    let stage = Stage::of(3).await;
    stage.worker_is(worker(Some(capacity(8, 12, Some(16)))));
    stage.number(Some(2)).await;
    *stage.level.lock().unwrap() = Some(MemoryLevel::Critical);
    stage.at_work(1);
    stage.look().await;
    stage.later(5).await;
    stage.waits(2);
    stage.waits_there(3);
    stage.look().await;
    assert_eq!(stage.started(), [task(3)]);
    assert_eq!(stage.held_back(), [task(2)]);
    stage.closes().await;
}

#[tokio::test]
async fn a_burst_stops_at_the_default_one_report_of_free_memory_gives() {
    let stage = Stage::of(4).await;
    // An older worker says only what is free: 8 GB, as though all it has but what its system keeps.
    stage.worker_is(worker(Some(capacity(16, 8, None))));
    for n in 1..=4 {
        stage.waits_there(n);
    }
    stage.look().await;
    assert_eq!(stage.started(), [task(1), task(2)]);
    // What runs there takes of what is free: its number stays where it was.
    stage.worker_is(worker(Some(capacity(16, 2, None))));
    assert_eq!(stage.load().at_once.count, 2);
    stage.look().await;
    assert_eq!(stage.started().len(), 2);
    let number = |capacity| {
        stage.worker_is(worker(capacity));
        stage.load().at_once.count
    };
    assert_eq!(number(Some(capacity(16, 8, Some(32)))), 6);
    assert_eq!(number(Some(capacity(16, 14, None))), 4);
    assert_eq!(number(None), 1);
}

#[tokio::test]
async fn what_the_person_says_waits_for_a_full_worker_too() {
    let stage = Stage::of(4).await;
    stage.worker_is(worker(None));
    stage.at_work(1);
    stage.placed(1, WORKER);
    stage.at_work(2);
    stage.placed(2, WORKER);
    stage.step_done(2);
    stage.on(2, |session| session.in_turn = false);
    assert!(stage.asks(2, true).await.is_none());
    stage.step_done(1);
    stage.on(1, |session| session.in_turn = false);
    stage.look().await;
    // Its place is kept for it now.
    assert!(stage.asks(2, true).await.is_some());
}

#[tokio::test]
async fn an_older_release_runs_one_and_a_finished_lead_at_rest_there_lets_it_go() {
    let stage = Stage::of(4).await;
    stage.at_work(1);
    stage.placed(1, WORKER);
    let folder = stage.has_folder(1);
    stage.worker_is(older(Some(folder)));
    stage.waits_there(2);
    stage.look().await;
    assert!(stage.started().is_empty());
    // At rest with its run going on, its lead stays, and the worker with it.
    stage.step_done(1);
    stage.on(1, |session| session.in_turn = false);
    stage.look().await;
    assert!(stage.started().is_empty());
    assert_eq!(stage.load().holds, Some(Some(task(1))));
    let sessions = || stage.sessions_on(1);
    assert_eq!(sessions(), 1);
    stage.run(
        "UPDATE runs SET state = 'completed' WHERE id = 'run_00000000000000000000000000000001'",
    );
    stage.look().await;
    assert_eq!(sessions(), 0);
    stage.worker_is(older(None));
    stage.look().await;
    assert_eq!(stage.started(), [task(2)]);
}

#[tokio::test]
async fn one_asked_to_update_takes_only_what_goes_on_there_and_agents_at_rest_let_it() {
    let stage = Stage::of(4).await;
    let mut asked = worker(Some(capacity(8, 12, Some(16))));
    asked.update = Some(UpdateState::Waiting);
    stage.worker_is(asked);
    let folder = stage.has_folder(1);
    (stage.workers.joins.lock().unwrap()).push((WORKER.to_owned(), folder));
    stage.waits_there(1);
    stage.waits_there(2);
    stage.look().await;
    assert_eq!(stage.started(), [task(1)]);
    assert!(stage.load().is_full);
    // One between turns there lets its session go, so the update needn't wait for it; one here keeps it.
    stage.at_work(3);
    stage.placed(3, WORKER);
    stage.at_work(4);
    for n in [3, 4] {
        stage.step_done(n);
        stage.on(n, |session| session.in_turn = false);
    }
    stage.later(5).await;
    assert_eq!((stage.sessions_on(3), stage.sessions_on(4)), (0, 1));
}

#[tokio::test]
async fn a_leads_place_on_a_worker_is_none_here_for_its_reviewer() {
    let stage = Stage::of(1).await;
    stage.worker_is(worker(None));
    stage.at_work(1);
    stage.at_work(2);
    stage.placed(2, WORKER);
    let busy = stage.busy.clone();
    let review = Entering {
        review: true,
        follows: Some(althar_rt_workflow::busy::Follows::Lead),
        ..Entering::first(&task(2))
    };
    let place = (stage.home.ledger).write(None, move |writing| busy.enter(writing, &review));
    assert!(place.await.unwrap().is_none());
}

#[test]
fn no_worker_is_there_until_one_says_so() {
    assert!(Minding::default().workers().enrolled().is_none());
}

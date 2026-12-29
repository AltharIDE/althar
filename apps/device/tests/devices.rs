//! Which task has which simulator, against a platform made up here.

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use althar_device::{
    devices::{Devices, Found, Platform},
    wire::{Act, Call, Error, Task},
};
use serde_json::{Value, json};
use tokio::time::sleep;

#[derive(Default)]
struct Made {
    there: Mutex<Vec<Found>>,
    boot_fails: AtomicBool,
    stop_fails: AtomicBool,
    act_fails: AtomicBool,
    sessions: AtomicUsize,
    acting: AtomicUsize,
    most_acting: AtomicUsize,
}

#[derive(Clone, Default)]
struct Fake(Arc<Made>);

fn failed() -> Error {
    Error::Failed {
        program: "fake".into(),
        said: "told to".into(),
    }
}

impl Fake {
    fn set(&self, device: &str, running: bool) {
        let mut there = self.0.there.lock().unwrap();
        there
            .iter_mut()
            .find(|one| one.device == device)
            .unwrap()
            .running = running;
    }

    fn running(&self) -> usize {
        self.0
            .there
            .lock()
            .unwrap()
            .iter()
            .filter(|one| one.running)
            .count()
    }
}

impl Platform for Fake {
    type Session = usize;

    async fn list(&self) -> Result<Vec<Found>, Error> {
        Ok(self.0.there.lock().unwrap().clone())
    }
    async fn make(&self, task: &Task) -> Result<String, Error> {
        let device = format!("device-{}", task.as_str());
        self.0.there.lock().unwrap().push(Found {
            task: task.clone(),
            device: device.clone(),
            running: false,
        });
        Ok(device)
    }
    async fn boot(&self, device: &str) -> Result<(), Error> {
        self.set(device, true);
        sleep(Duration::from_millis(10)).await;
        if self.0.boot_fails.load(Ordering::SeqCst) {
            Err(failed())
        } else {
            Ok(())
        }
    }
    fn session(&self, _: &str) -> Result<usize, Error> {
        Ok(self.0.sessions.fetch_add(1, Ordering::SeqCst) + 1)
    }
    async fn install(&self, _: &str, _: &Path) -> Result<(), Error> {
        Ok(())
    }
    async fn open(&self, _: &str, app: &str) -> Result<Value, Error> {
        Ok(json!({ "opened": app }))
    }
    async fn act(&self, session: &mut usize, _: &Act) -> Result<Value, Error> {
        let acting = self.0.acting.fetch_add(1, Ordering::SeqCst) + 1;
        self.0.most_acting.fetch_max(acting, Ordering::SeqCst);
        sleep(Duration::from_millis(10)).await;
        self.0.acting.fetch_sub(1, Ordering::SeqCst);
        if self.0.act_fails.load(Ordering::SeqCst) {
            Err(failed())
        } else {
            Ok(json!({ "session": session }))
        }
    }
    async fn screenshot(&self, _: &str, _: &Path) -> Result<(), Error> {
        Ok(())
    }
    async fn shut_down(&self, device: &str) -> Result<(), Error> {
        if self.0.stop_fails.load(Ordering::SeqCst) {
            return Err(failed());
        }
        self.set(device, false);
        Ok(())
    }
    async fn delete(&self, device: &str) -> Result<(), Error> {
        self.0
            .there
            .lock()
            .unwrap()
            .retain(|one| one.device != device);
        Ok(())
    }
}

fn task(id: &str) -> Task {
    Task::try_from(id.to_owned()).unwrap()
}
fn start(id: &str) -> Call {
    Call::Start { task: task(id) }
}
fn look(id: &str) -> Call {
    Call::Act {
        task: task(id),
        act: Act::Look,
    }
}
fn made(cap: usize) -> (Fake, Devices<Fake>) {
    let fake = Fake::default();
    (fake.clone(), Devices::new(fake, cap))
}

#[tokio::test]
async fn a_task_keeps_its_simulator_from_one_start_to_the_next() {
    let (fake, devices) = made(2);
    assert_eq!(
        devices.answer(start("a")).await.unwrap(),
        json!({ "made": true })
    );
    assert_eq!(
        devices.answer(start("a")).await.unwrap(),
        json!({ "made": false })
    );
    devices
        .answer(Call::Stop { task: task("a") })
        .await
        .unwrap();
    assert_eq!(fake.running(), 0);
    assert_eq!(
        devices.answer(look("a")).await.unwrap_err().code(),
        "notRunning"
    );
    assert_eq!(
        devices.answer(start("a")).await.unwrap(),
        json!({ "made": false })
    );
    assert_eq!(fake.0.there.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn one_that_stopped_by_itself_is_started_when_asked_again() {
    let (fake, devices) = made(1);
    devices.answer(start("a")).await.unwrap();
    fake.set("device-a", false);
    devices.answer(start("a")).await.unwrap();
    assert_eq!(fake.running(), 1);
}

#[tokio::test]
async fn no_more_than_the_cap_run_however_many_are_asked_for_at_once() {
    let (fake, devices) = made(2);
    let (a, b, c) = tokio::join!(
        devices.answer(start("a")),
        devices.answer(start("b")),
        devices.answer(start("c"))
    );
    let refused: Vec<_> = [a, b, c].into_iter().filter_map(Result::err).collect();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].code(), "full");
    assert_eq!(fake.running(), 2);
    devices
        .answer(Call::Stop { task: task("a") })
        .await
        .unwrap();
    devices.answer(start("d")).await.unwrap();
}

#[tokio::test]
async fn a_start_that_fails_leaves_nothing_running_and_gives_its_place_back() {
    let (fake, devices) = made(1);
    fake.0.boot_fails.store(true, Ordering::SeqCst);
    assert_eq!(
        devices.answer(start("a")).await.unwrap_err().code(),
        "failed"
    );
    assert_eq!(fake.running(), 0);
    fake.0.boot_fails.store(false, Ordering::SeqCst);
    devices.answer(start("b")).await.unwrap();
}

#[tokio::test]
async fn one_that_wont_stop_keeps_its_place_and_can_be_asked_again() {
    let (fake, devices) = made(1);
    devices.answer(start("a")).await.unwrap();
    fake.0.stop_fails.store(true, Ordering::SeqCst);
    assert!(
        devices
            .answer(Call::Remove { task: task("a") })
            .await
            .is_err()
    );
    assert_eq!(fake.0.there.lock().unwrap().len(), 1);
    assert_eq!(devices.answer(start("b")).await.unwrap_err().code(), "full");
    fake.0.stop_fails.store(false, Ordering::SeqCst);
    assert_eq!(
        devices
            .answer(Call::Remove { task: task("a") })
            .await
            .unwrap(),
        json!({ "removed": true })
    );
    assert_eq!(
        devices
            .answer(Call::Remove { task: task("a") })
            .await
            .unwrap(),
        json!({ "removed": false })
    );
    devices.answer(start("b")).await.unwrap();
}

#[tokio::test]
async fn a_session_is_kept_until_it_fails_and_never_used_after() {
    let (fake, devices) = made(1);
    devices.answer(start("a")).await.unwrap();
    assert_eq!(
        devices.answer(look("a")).await.unwrap(),
        json!({ "session": 1 })
    );
    assert_eq!(
        devices.answer(look("a")).await.unwrap(),
        json!({ "session": 1 })
    );
    fake.0.act_fails.store(true, Ordering::SeqCst);
    assert!(devices.answer(look("a")).await.is_err());
    fake.0.act_fails.store(false, Ordering::SeqCst);
    assert_eq!(
        devices.answer(look("a")).await.unwrap(),
        json!({ "session": 2 })
    );
}

#[tokio::test]
async fn a_tasks_acts_wait_for_each_other_and_not_for_another_tasks() {
    let (fake, devices) = made(2);
    devices.answer(start("a")).await.unwrap();
    devices.answer(start("b")).await.unwrap();
    let (one, two) = tokio::join!(devices.answer(look("a")), devices.answer(look("a")));
    assert!(one.is_ok() && two.is_ok());
    assert_eq!(fake.0.most_acting.load(Ordering::SeqCst), 1);
    let (one, two) = tokio::join!(devices.answer(look("a")), devices.answer(look("b")));
    assert!(one.is_ok() && two.is_ok());
    assert_eq!(fake.0.most_acting.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn what_a_killed_althar_left_is_shut_down_and_found_again() {
    let (fake, _) = made(1);
    fake.0.there.lock().unwrap().push(Found {
        task: task("a"),
        device: "device-a".into(),
        running: true,
    });
    let devices = Devices::new(fake.clone(), 1);
    devices.clear().await.unwrap();
    assert_eq!(fake.running(), 0);
    let listed = devices.answer(Call::List).await.unwrap();
    assert_eq!(
        listed,
        json!({ "devices": [{ "task": "a", "running": false }], "cap": 1 })
    );
    assert_eq!(
        devices.answer(start("a")).await.unwrap(),
        json!({ "made": false })
    );
}

#[tokio::test]
async fn closing_shuts_down_them_all_and_deletes_none() {
    let (fake, devices) = made(2);
    devices.answer(start("a")).await.unwrap();
    devices.answer(start("b")).await.unwrap();
    devices.close().await;
    assert_eq!(fake.running(), 0);
    assert_eq!(fake.0.there.lock().unwrap().len(), 2);
}

//! Which task has which simulator, and how many run at once.
//!
//! Nothing is kept of this apart from the simulators themselves: each is named by its task, in a set of Althar's own, so
//! one left by an Althar that was killed is found again by its name, and none of the person's is ever seen here.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Arc,
};

use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::wire::{Act, Call, Error, Task};

/// A simulator the platform has.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub task: Task,
    /// The platform's own name for it.
    pub device: String,
    pub running: bool,
}

/// What makes, starts and drives simulators of one kind. Each is asked one thing at a time ([`Devices`] sees to it).
pub trait Platform: Send + Sync + 'static {
    /// What holds a running simulator's input, let go of as it drops.
    type Session: Send + 'static;

    fn list(&self) -> impl Future<Output = Result<Vec<Found>, Error>> + Send;
    /// Makes one named by the task, not started, and says its name.
    fn make(&self, task: &Task) -> impl Future<Output = Result<String, Error>> + Send;
    /// Starts it, ready to be used once this answers. One already running is left as it is.
    fn boot(&self, device: &str) -> impl Future<Output = Result<(), Error>> + Send;
    fn session(&self, device: &str) -> Result<Self::Session, Error>;
    fn install(&self, device: &str, app: &Path) -> impl Future<Output = Result<(), Error>> + Send;
    fn open(&self, device: &str, app: &str) -> impl Future<Output = Result<Value, Error>> + Send;
    /// Does one thing. After an error the session is let go of, as what it says next may answer this.
    fn act(
        &self,
        session: &mut Self::Session,
        act: &Act,
    ) -> impl Future<Output = Result<Value, Error>> + Send;
    fn screenshot(&self, device: &str, to: &Path)
    -> impl Future<Output = Result<(), Error>> + Send;
    fn shut_down(&self, device: &str) -> impl Future<Output = Result<(), Error>> + Send;
    fn delete(&self, device: &str) -> impl Future<Output = Result<(), Error>> + Send;
}

/// A task's running simulator, as Althar holds it.
struct Held<S> {
    device: String,
    session: Option<S>,
}

type Slot<S> = Arc<Mutex<Option<Held<S>>>>;

/// Every task's simulator.
pub struct Devices<P: Platform> {
    platform: P,
    cap: usize,
    /// A lock a task, so its requests are done one after another and never wait for another task's.
    slots: Mutex<HashMap<Task, Slot<P::Session>>>,
    /// Those that run or are starting: counted before a start, so two at once can't both take the last place.
    places: std::sync::Mutex<HashSet<Task>>,
}

impl<P: Platform> Devices<P> {
    pub fn new(platform: P, cap: usize) -> Self {
        Self {
            platform,
            cap,
            slots: Mutex::default(),
            places: std::sync::Mutex::default(),
        }
    }

    /// Shuts down what an Althar that was killed left running, as nothing here holds it.
    pub async fn clear(&self) -> Result<(), Error> {
        for left in self
            .platform
            .list()
            .await?
            .into_iter()
            .filter(|one| one.running)
        {
            self.platform.shut_down(&left.device).await?;
        }
        Ok(())
    }

    pub async fn answer(&self, call: Call) -> Result<Value, Error> {
        match call {
            Call::List => {
                let found = self.platform.list().await?;
                let shown = found
                    .iter()
                    .map(|one| json!({ "task": one.task, "running": one.running }));
                Ok(json!({ "devices": shown.collect::<Vec<_>>(), "cap": self.cap }))
            }
            Call::Start { task } => self.start(task).await,
            Call::Install { task, app } => {
                let slot = self.slot(&task).await;
                let mut held = slot.lock().await;
                let held = held.as_mut().ok_or(Error::NotRunning)?;
                self.platform.install(&held.device, &app).await?;
                Ok(json!({}))
            }
            Call::Open { task, app } => {
                let slot = self.slot(&task).await;
                let mut held = slot.lock().await;
                let held = held.as_mut().ok_or(Error::NotRunning)?;
                self.platform.open(&held.device, &app).await
            }
            Call::Act { task, act } => {
                let slot = self.slot(&task).await;
                let mut held = slot.lock().await;
                let held = held.as_mut().ok_or(Error::NotRunning)?;
                // Taken out while it is used, so one that failed, or was dropped halfway, isn't used again.
                let mut session = match held.session.take() {
                    Some(session) => session,
                    None => self.platform.session(&held.device)?,
                };
                let done = self.platform.act(&mut session, &act).await?;
                held.session = Some(session);
                Ok(done)
            }
            Call::Screenshot { task, to } => {
                let slot = self.slot(&task).await;
                let mut held = slot.lock().await;
                let held = held.as_mut().ok_or(Error::NotRunning)?;
                self.platform.screenshot(&held.device, &to).await?;
                Ok(json!({ "to": to }))
            }
            Call::Stop { task } => {
                self.stop(&task).await?;
                Ok(json!({}))
            }
            Call::Remove { task } => self.remove(&task).await,
        }
    }

    /// Shuts down every simulator held here, as Althar stops. Each is kept for its task's next start.
    pub async fn close(&self) {
        let tasks: Vec<Task> = self.slots.lock().await.keys().cloned().collect();
        for task in tasks {
            if let Err(error) = self.stop(&task).await {
                eprintln!("{}: {error}", task.as_str());
            }
        }
    }

    async fn start(&self, task: Task) -> Result<Value, Error> {
        let slot = self.slot(&task).await;
        let mut held = slot.lock().await;
        if let Some(running) = held.as_ref() {
            // Asked again, as it may have stopped by itself since.
            self.platform.boot(&running.device).await?;
            return Ok(json!({ "made": false }));
        }
        let place = self.take_place(&task)?;
        let had = self.found(&task).await?;
        let made = had.is_none();
        let device = match had {
            Some(found) => found.device,
            None => self.platform.make(&task).await?,
        };
        if let Err(error) = self.platform.boot(&device).await {
            // It may have started halfway, and would then run with no place counted for it.
            if let Err(also) = self.platform.shut_down(&device).await {
                eprintln!("{}: {also}", task.as_str());
            }
            return Err(error);
        }
        place.keep();
        *held = Some(Held {
            device,
            session: None,
        });
        Ok(json!({ "made": made }))
    }

    async fn stop(&self, task: &Task) -> Result<(), Error> {
        let slot = self.slot(task).await;
        let mut held = slot.lock().await;
        self.let_go(task, &mut held).await
    }

    /// Held until it is known to have stopped: one that wouldn't shut down still takes its place, and can be asked again.
    async fn let_go(&self, task: &Task, held: &mut Option<Held<P::Session>>) -> Result<(), Error> {
        if let Some(running) = held {
            running.session = None;
            self.platform.shut_down(&running.device).await?;
            *held = None;
            self.places().remove(task);
        }
        Ok(())
    }

    async fn remove(&self, task: &Task) -> Result<Value, Error> {
        let slot = self.slot(task).await;
        let mut held = slot.lock().await;
        self.let_go(task, &mut held).await?;
        let had = self.found(task).await?;
        if let Some(found) = &had {
            self.platform.delete(&found.device).await?;
        }
        Ok(json!({ "removed": had.is_some() }))
    }

    async fn found(&self, task: &Task) -> Result<Option<Found>, Error> {
        Ok(self
            .platform
            .list()
            .await?
            .into_iter()
            .find(|one| one.task == *task))
    }

    async fn slot(&self, task: &Task) -> Slot<P::Session> {
        self.slots
            .lock()
            .await
            .entry(task.clone())
            .or_default()
            .clone()
    }

    fn places(&self) -> std::sync::MutexGuard<'_, HashSet<Task>> {
        self.places
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn take_place(&self, task: &Task) -> Result<Place<'_, P>, Error> {
        let mut places = self.places();
        if places.len() >= self.cap {
            return Err(Error::Full {
                running: places.len(),
                cap: self.cap,
            });
        }
        places.insert(task.clone());
        Ok(Place {
            devices: self,
            task: Some(task.clone()),
        })
    }
}

/// A place among those that run, given back as it drops unless it is kept.
struct Place<'a, P: Platform> {
    devices: &'a Devices<P>,
    task: Option<Task>,
}

impl<P: Platform> Place<'_, P> {
    fn keep(mut self) {
        self.task = None;
    }
}

impl<P: Platform> Drop for Place<'_, P> {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            self.devices.places().remove(&task);
        }
    }
}

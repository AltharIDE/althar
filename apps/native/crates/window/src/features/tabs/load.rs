//! How hard this computer works, for the meter in the window's bar (`features/tabs/useLoad.ts`): the runtime's reading
//! (`GetLoad`), asked for every three seconds while the person keeps the meter on and the window is on the workspace,
//! and never otherwise. The trace in its peek isn't made of these asks: while the meter is on the runtime reads the
//! computer on its own and keeps two minutes of it. Beside CPU and memory the peek shows this computer's agents
//! (`PlacesModel`), and under them the workspace's workers, each read alongside, so they are there as it opens. A row of
//! the peek opens its work: a task's thread, a project's conversation for its coordinator, its front for its default
//! branch running.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_contract::{
    Lane, Load, LoadShare, LoadShareKind, MemoryPressure, Places, Status, WorkspaceWorkers,
};
use althar_words::words;
use jiff::Timestamp;

use crate::model::{Scope, State, Task};
use crate::navigation::Place;
use crate::shared::computers::places::PlacesModel;
use crate::shared::computers::workers::{LoadWorker, load_worker_of};
use crate::shared::models::agents::brand_of;
use crate::shared::models::catalog::Brand;

/// How often the meter reads again while it shows, in milliseconds.
const EVERY: u64 = 3_000;

/// How many readings the peek's trace has room for: two minutes of them, as the runtime keeps.
pub const SLOTS: usize = 40;

const GB: f64 = 1024. * 1024. * 1024.;
const MB: f64 = 1024. * 1024.;

/// Memory as macOS shows it, in units of 1024: 19.5 GB, 32 GB, 640 MB; anything at all reads as 1 MB, and none as 0 MB.
pub fn memory_of(bytes: f64) -> String {
    let text = &words().app.projects.load;
    if bytes >= GB {
        return text.gigabytes((bytes / GB * 10.).round() / 10.);
    }
    text.megabytes(if bytes > 0. {
        (bytes / MB).round().max(1.)
    } else {
        0.
    })
}

/// One piece of Althar's work, and its share of this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub project: Option<String>,
    /// Whether it opens its work: Althar itself has none.
    pub opens: bool,
    pub agent: Option<String>,
    pub mark: Option<Brand>,
    pub cpu: f64,
    pub memory: String,
    pub processes: i64,
}

/// Swap in use, 0 to 1, that and all of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Swap {
    pub share: f64,
    pub used: String,
    pub total: String,
}

/// How far a share moves before the closed meter is drawn again: a quarter of one of its steps.
const NOTICED: f64 = 0.05;

/// The runtime's reading, as the meter draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Glance {
    pub cpu: f64,
    /// Althar's work's part of `cpu`; none where its processes can't be read.
    pub work: Option<f64>,
    pub memory: f64,
    pub work_memory: Option<f64>,
    pub memory_used: String,
    pub memory_total: String,
    pub swap: Option<Swap>,
    pub pressure: Option<MemoryPressure>,
    pub rows: Option<Vec<Row>>,
    /// The CPU's last readings: all of it, and Althar's work's part.
    pub history: Vec<(f64, f64)>,
}

/// A piece of work's row, by what it is: a task, a project's coordinator, or its default branch.
fn id_of(share: &LoadShare) -> String {
    match &share.task_id {
        Some(task) => format!("task {task}"),
        None => format!("{} {}", share.kind.as_str(), share.project_id),
    }
}

fn row_of(share: &LoadShare) -> Row {
    let text = &words().app.projects.load;
    let title = share.title.clone();
    Row {
        id: id_of(share),
        title: title.unwrap_or_else(|| match share.kind {
            LoadShareKind::Coordinator => text.coordinator.to_owned(),
            _ => text.default_branch.to_owned(),
        }),
        project: Some(share.project.clone()),
        opens: true,
        agent: share.agent.as_ref().map(|agent| agent.name.clone()),
        mark: (share.agent.as_ref()).and_then(|agent| brand_of(&agent.id)),
        cpu: share.cpu.get(),
        memory: memory_of(share.memory.get()),
        processes: share.processes,
    }
}

/// The runtime's reading, as the meter draws it.
pub fn glance_of(load: &Load) -> Glance {
    let total = load.memory_total.get();
    let part = |held: f64| {
        if total > 0. {
            (held / total).min(1.)
        } else {
            0.
        }
    };
    let (cpu, memory) = (load.cpu.get(), part(load.memory_used.get()));
    let own = load.althar.as_ref();
    let sum = |of_share: fn(&LoadShare) -> f64, of_own: f64| {
        let shares = load.shares.as_ref()?;
        Some(shares.iter().map(of_share).sum::<f64>() + of_own)
    };
    let work = sum(|share| share.cpu.get(), own.map_or(0., |own| own.cpu.get()));
    let held = sum(
        |share| share.memory.get(),
        own.map_or(0., |own| own.memory.get()),
    );
    let rows = load.shares.as_ref().map(|shares| {
        let mut rows: Vec<Row> = shares.iter().map(row_of).collect();
        // Althar's own row among its work's, by its CPU, as the runtime orders them.
        if let Some(own) = own {
            let cpu = own.cpu.get();
            let at = rows.iter().position(|row| row.cpu < cpu);
            let row = Row {
                id: "althar".to_owned(),
                title: words().app.projects.load.althar.to_owned(),
                project: None,
                opens: false,
                agent: None,
                mark: None,
                cpu,
                memory: memory_of(own.memory.get()),
                processes: own.processes,
            };
            rows.insert(at.unwrap_or(rows.len()), row);
        }
        rows
    });
    let swap = load.swap.as_ref().filter(|swap| swap.total.get() > 0.);
    Glance {
        cpu,
        work: work.map(|work| work.min(cpu)),
        memory,
        work_memory: held
            .filter(|_| total > 0.)
            .map(|held| (held / total).min(memory)),
        memory_used: memory_of(load.memory_used.get()),
        memory_total: memory_of(total),
        swap: swap.map(|swap| Swap {
            share: (swap.used.get() / swap.total.get()).min(1.),
            used: memory_of(swap.used.get()),
            total: memory_of(swap.total.get()),
        }),
        pressure: load.pressure,
        rows,
        history: (load.history.iter())
            .map(|point| (point.cpu.get(), point.work.get()))
            .collect(),
    }
}

/// What a row of the peek opens, by its id: a task's thread, or its project.
pub fn opened_by(load: &Load, id: &str) -> Option<Place> {
    let share = load.shares.as_ref()?.iter().find(|one| id_of(one) == id)?;
    Some(match &share.thread_id {
        Some(thread_id) => Place::thread(thread_id.clone()),
        None => Place::project(share.project_id.clone()),
    })
}

/// What the meter shows with its peek closed: its shares of the processor and of memory, and whether memory is short.
#[derive(Clone, Copy, PartialEq)]
struct Shut {
    shares: [Option<f64>; 4],
    pressure: Option<MemoryPressure>,
}

impl Shut {
    fn of(load: &Load) -> Shut {
        let glance = glance_of(load);
        Shut {
            shares: [
                Some(glance.cpu),
                glance.work,
                Some(glance.memory),
                glance.work_memory,
            ],
            pressure: glance.pressure,
        }
    }

    /// Far enough from what is drawn to draw again: the window isn't for a reading that moves none of its few steps.
    fn moved_from(&self, drawn: &Shut) -> bool {
        self.pressure != drawn.pressure
            || (self.shares.iter().zip(&drawn.shares)).any(|(now, was)| match (now, was) {
                (Some(now), Some(was)) => (now - was).abs() >= NOTICED,
                (now, was) => now.is_some() != was.is_some(),
            })
    }
}

struct Reading {
    load: Watch<Load>,
    workers: Watch<WorkspaceWorkers>,
    status: Watch<Status>,
    _polling: Task,
}

/// The meter of one workspace's bar.
pub struct LoadModel {
    workspace: Rc<Workspace>,
    scope: Scope,
    places: PlacesModel,
    reading: RefCell<Option<Reading>>,
    /// Its peek is open.
    pub open: State<bool>,
}

impl LoadModel {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> LoadModel {
        LoadModel {
            // Read every few seconds too, and drawn by its peek alone.
            places: PlacesModel::new(workspace.clone(), &scope.clone().apart()),
            workspace,
            scope: scope.clone(),
            reading: RefCell::default(),
            // Its peek's too: nothing else is another for it.
            open: State::new(false, &scope.clone().apart()),
        }
    }

    /// The window is on the workspace with the meter kept on, or no longer: turned off, nothing is read.
    pub fn set_shown(&self, shown: bool) {
        self.places.set_shown(shown);
        if self.reading.borrow().is_some() == shown {
            return;
        }
        let reading = shown.then(|| {
            let reads = self.workspace.reads().clone();
            // Read every few seconds, for the meter alone: the bar's end draws it, and nothing else is another for it.
            let alone = self.scope.clone().apart();
            let told = || {
                let scope = alone.clone();
                move || scope.changed()
            };
            let (load, workers) = (keys::load(), keys::workers());
            let moved = {
                let (scope, open) = (alone.clone(), self.open.clone());
                let (held, key) = (Rc::downgrade(&self.workspace), load.key.clone());
                let drawn = Cell::new(None::<Shut>);
                move || {
                    let held = held.upgrade();
                    let load = held.and_then(|workspace| workspace.reads().get::<Load>(&key));
                    let now = load.as_deref().map(Shut::of);
                    let moved = match (&now, drawn.get()) {
                        (Some(now), Some(drawn)) => now.moved_from(&drawn),
                        (now, drawn) => now.is_some() || drawn.is_some(),
                    };
                    if moved || *open.get() {
                        drawn.set(now);
                        scope.changed();
                    }
                }
            };
            let watching = (
                reads.watch(&load, true, moved),
                reads.watch(&workers, true, told()),
                // The agents a worker couldn't start, named as this workspace names them.
                reads.watch(&keys::status(), true, told()),
            );
            let scope = self.scope.clone();
            let polling = self.scope.spawn(async move {
                loop {
                    scope.sleep(EVERY).await;
                    reads.refetch(&load.key, Lane::Background);
                    reads.refetch(&workers.key, Lane::Background);
                }
            });
            Reading {
                load: watching.0,
                workers: watching.1,
                status: watching.2,
                _polling: polling,
            }
        });
        *self.reading.borrow_mut() = reading;
        if !shown {
            self.open.update_if(std::mem::take);
        }
    }

    fn load(&self) -> Option<Rc<Load>> {
        self.reading.borrow().as_ref()?.load.data()
    }

    /// What the meter draws; none while it is off, or before the first reading.
    pub fn glance(&self) -> Option<Glance> {
        self.load().map(|load| glance_of(&load))
    }

    /// This computer's agents, beside CPU and memory in the peek; none where they can't be read.
    pub fn agents(&self) -> Option<Rc<Places>> {
        self.places.places()
    }

    /// The workspace's workers, under its readings in the peek; none where they can't be read.
    pub fn workers(&self, now: Timestamp) -> Option<Vec<LoadWorker>> {
        let reading = self.reading.borrow();
        let reading = reading.as_ref()?;
        let (workers, status) = (reading.workers.data()?, reading.status.data());
        let named = |id: &str| {
            let agents = status.iter().flat_map(|status| &status.agents);
            let agent = agents.into_iter().find(|agent| agent.id == id);
            agent.map_or_else(|| id.to_owned(), |agent| agent.name.clone())
        };
        let all = workers.workers.iter();
        Some(all.map(|one| load_worker_of(one, named, now)).collect())
    }

    /// What a row of the peek opens, by its id.
    pub fn opens(&self, id: &str) -> Option<Place> {
        opened_by(&*self.load()?, id)
    }
}

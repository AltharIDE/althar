//! The bar's meter, drawn (`LoadMeter` in `features/tabs/TabsFrame.tsx`): the kit's own, with what a row opens.

use std::rc::Rc;

use althar_contract::{MemoryPressure as Pressure, Places, PlacesWhy};
use althar_kit::foundations::MemoryPressure;
use althar_kit::primitives::{AgentsWhy, LoadSwap};
use althar_kit_chrome::load_meter::{
    LoadAgents, LoadGlance, LoadMeter, LoadPoint, LoadRow, LoadWorker as KitWorker,
    WorkerState as KitState, load::WorkerAgents,
};
use jiff::Timestamp;

use super::load::{Glance, LoadModel, Row, SLOTS};
use crate::shared::computers::workers::{LoadWorker, WorkerState};
use crate::shared::window::preferences::PreferencesModel;
use crate::shared::words::name_of;
use crate::views::brands::model_mark;
use crate::views::live::Redraws;
use crate::views::{Goes, Going};
use althar_client::Workspace;

fn row_of(row: Row) -> LoadRow {
    LoadRow {
        id: row.id,
        title: row.title,
        project: row.project,
        opens: (!row.opens).then_some(false),
        agent: row.agent,
        mark: row.mark.map(model_mark),
        cpu: row.cpu as f32,
        memory: row.memory,
        processes: u32::try_from(row.processes).unwrap_or(0),
    }
}

/// A reading, as the kit draws it.
pub fn drawn_glance(glance: Glance) -> LoadGlance {
    LoadGlance {
        cpu: glance.cpu as f32,
        work: glance.work.map(|work| work as f32),
        memory: glance.memory as f32,
        work_memory: glance.work_memory.map(|held| held as f32),
        memory_used: glance.memory_used,
        memory_total: glance.memory_total,
        swap: glance.swap.map(|swap| LoadSwap {
            share: swap.share as f32,
            used: swap.used,
            total: swap.total,
        }),
        pressure: glance.pressure.map(|pressure| match pressure {
            Pressure::Normal => MemoryPressure::Normal,
            Pressure::Warning => MemoryPressure::Warning,
            Pressure::Critical => MemoryPressure::Critical,
        }),
        rows: (glance.rows).map(|rows| rows.into_iter().map(row_of).collect()),
        history: (glance.history.into_iter())
            .map(|(cpu, work)| LoadPoint {
                cpu: cpu as f32,
                work: work as f32,
            })
            .collect(),
    }
}

/// This computer's agents, as the peek has them.
pub fn agents_of(places: &Places) -> LoadAgents {
    let count = |n: i64| u32::try_from(n).unwrap_or(0);
    LoadAgents {
        busy: count(places.busy),
        configured: count(places.configured),
        at_once: count(places.at_once),
        why: places.why.map(|why| match why {
            PlacesWhy::Memory => AgentsWhy::Memory,
            PlacesWhy::Cpu => AgentsWhy::Cpu,
        }),
        waiting: count(places.waiting),
        on_workers: places.on_workers.map(count),
    }
}

fn worker_of(worker: LoadWorker) -> KitWorker {
    KitWorker {
        id: worker.id,
        name: worker.name,
        state: match worker.state {
            WorkerState::Working => KitState::Working,
            WorkerState::Free => KitState::Free,
            WorkerState::Unready => KitState::Unready,
            WorkerState::Full => KitState::Full,
            WorkerState::Offline => KitState::Offline,
            WorkerState::Updating => KitState::Updating,
        },
        agents: (worker.agents).map(|(running, at_once)| WorkerAgents { running, at_once }),
        cpu: worker.cpu,
        memory: worker.memory,
        away: worker.away,
        why: worker.why,
        update_next: worker.update_next.then_some(true),
    }
}

/// The meter; none while it is off, or before the first reading.
pub fn load_meter(
    model: &Rc<LoadModel>,
    preferences: &Rc<PreferencesModel>,
    workspace: &Workspace,
    goes: &Goes,
    now: Timestamp,
    redraws: &Redraws,
) -> Option<LoadMeter> {
    let glance = drawn_glance(model.glance()?);
    let (peeks, opens, closes) = (model.clone(), model.clone(), model.clone());
    let hides = preferences.clone();
    let (moves, goes_from) = (redraws.clone(), redraws.clone());
    let leaves = redraws.clone();
    let (goes, shows, on) = (goes.clone(), goes.clone(), workspace.id.clone());
    let workers = model.workers(now);
    Some(
        LoadMeter::new("load-meter", glance)
            .agents(model.agents().map(|places| agents_of(&places)))
            .workers(workers.map(|all| all.into_iter().map(worker_of).collect()))
            .slots(SLOTS)
            .machine(name_of(workspace).title)
            .open(*model.open.get())
            .on_open_change(move |open, _, cx| {
                peeks.open.update(|was| *was = open);
                moves(cx);
            })
            .on_worker(move |id, _, cx| {
                closes.open.update_if(std::mem::take);
                leaves(cx);
                shows.tell(Going::OpenComputer(Some(id.to_string())), cx);
            })
            .on_open(move |id, _, cx| {
                if let Some(place) = opens.opens(id) {
                    opens.open.update_if(std::mem::take);
                    goes_from(cx);
                    goes.go(place.in_workspace(on.clone()), cx);
                }
            })
            .on_hide(move |_, _| hides.set("showLoad", false)),
    )
}

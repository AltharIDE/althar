//! How hard the workspace's computer works, as the meter in the window's bar and Settings › Computers draw it
//! (`features/tabs/useLoad.ts`): its runtime's reading (`GetLoad`), asked for every three seconds while something shows
//! it. The trace isn't made of these asks: the runtime keeps two minutes of its own readings.

use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::keys;
use althar_contract::{Load, LoadShare, LoadShareKind, MemoryPressure as Pressure, Places};
use althar_kit::foundations::MemoryPressure;
use althar_kit::primitives::{AgentsWhy, LoadAgents, LoadGlance, LoadPoint, LoadRow, LoadSwap};
use althar_words::words;

use super::polled::Polled;
use crate::model::Scope;
use crate::shared::models::agents::brand_of;
use crate::views::brands::model_mark;

/// How many readings the trace has room for: two minutes of them, as the runtime keeps.
pub const SLOTS: usize = 40;

/// The computer's readings, while something shows them.
pub fn load(workspace: &Rc<Workspace>, scope: &Scope) -> Polled<Load> {
    Polled::new(workspace.clone(), keys::load, scope)
}

const GB: f64 = 1024. * 1024. * 1024.;
const MB: f64 = 1024. * 1024.;

/// Memory as macOS shows it, in units of 1024: 19.5 GB, 32 GB, 640 MB; anything at all reads as 1 MB, and none as 0 MB.
pub fn memory_of(bytes: f64) -> String {
    let t = words().app.projects.load;
    if bytes >= GB {
        return t.gigabytes((bytes / GB * 10.).round() / 10.);
    }
    t.megabytes(if bytes > 0. {
        (bytes / MB).round().max(1.)
    } else {
        0.
    })
}

/// A piece of work's row, by what it is: a task, a project's coordinator, or its default branch.
pub fn share_id(share: &LoadShare) -> String {
    match &share.task_id {
        Some(task) => format!("task {task}"),
        None => format!("{} {}", share.kind.as_str(), share.project_id),
    }
}

fn row_of(share: &LoadShare) -> LoadRow {
    let t = words().app.projects.load;
    LoadRow {
        id: share_id(share),
        title: share.title.clone().unwrap_or_else(|| {
            match share.kind {
                LoadShareKind::Coordinator => t.coordinator,
                _ => t.default_branch,
            }
            .to_owned()
        }),
        project: Some(share.project.clone()),
        opens: None,
        agent: share.agent.as_ref().map(|agent| agent.name.clone()),
        mark: (share.agent.as_ref())
            .and_then(|agent| brand_of(&agent.id))
            .map(model_mark),
        cpu: share.cpu.get() as f32,
        memory: memory_of(share.memory.get()),
        processes: u32::try_from(share.processes).unwrap_or_default(),
    }
}

/// The runtime's reading, as the meter draws it.
pub fn glance_of(load: &Load) -> LoadGlance {
    let (total, used) = (load.memory_total.get(), load.memory_used.get());
    let memory = if total > 0. {
        (used / total).min(1.)
    } else {
        0.
    };
    let sum = |part: fn(f64, f64) -> f64| {
        load.shares.as_ref().map(|shares| {
            let own = (load.althar.as_ref())
                .map_or(0., |althar| part(althar.cpu.get(), althar.memory.get()));
            shares.iter().fold(own, |all, share| {
                all + part(share.cpu.get(), share.memory.get())
            })
        })
    };
    let work = sum(|cpu, _| cpu);
    let held = sum(|_, memory| memory);
    let mut rows = load
        .shares
        .as_ref()
        .map(|shares| shares.iter().map(row_of).collect::<Vec<_>>());
    // Althar's own row among its work's, by its CPU, as the runtime orders them.
    if let (Some(rows), Some(althar)) = (&mut rows, &load.althar) {
        let own = LoadRow {
            id: "althar".into(),
            title: words().app.projects.load.althar.to_owned(),
            project: None,
            opens: Some(false),
            agent: None,
            mark: None,
            cpu: althar.cpu.get() as f32,
            memory: memory_of(althar.memory.get()),
            processes: u32::try_from(althar.processes).unwrap_or_default(),
        };
        let at = rows
            .iter()
            .position(|row| row.cpu < own.cpu)
            .unwrap_or(rows.len());
        rows.insert(at, own);
    }
    LoadGlance {
        cpu: load.cpu.get() as f32,
        work: work.map(|work| work.min(load.cpu.get()) as f32),
        memory: memory as f32,
        work_memory: held
            .filter(|_| total > 0.)
            .map(|held| (held / total).min(memory) as f32),
        memory_used: memory_of(used),
        memory_total: memory_of(total),
        swap: load
            .swap
            .as_ref()
            .filter(|swap| swap.total.get() > 0.)
            .map(|swap| LoadSwap {
                share: (swap.used.get() / swap.total.get()).min(1.) as f32,
                used: memory_of(swap.used.get()),
                total: memory_of(swap.total.get()),
            }),
        pressure: load.pressure.as_ref().map(|pressure| match pressure {
            Pressure::Normal => MemoryPressure::Normal,
            Pressure::Warning => MemoryPressure::Warning,
            Pressure::Critical => MemoryPressure::Critical,
        }),
        rows,
        history: load
            .history
            .iter()
            .map(|point| LoadPoint {
                cpu: point.cpu.get() as f32,
                work: point.work.get() as f32,
            })
            .collect(),
    }
}

/// The workspace's agents, beside its CPU and memory.
pub fn agents_of(places: &Places) -> LoadAgents {
    let count = |count: i64| u32::try_from(count).unwrap_or_default();
    LoadAgents {
        busy: count(places.busy),
        configured: count(places.configured),
        at_once: count(places.at_once),
        why: places.why.as_ref().map(|why| match why.as_str() {
            "memory" => AgentsWhy::Memory,
            _ => AgentsWhy::Cpu,
        }),
        waiting: count(places.waiting),
        on_workers: places.on_workers.map(count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn load(shares: serde_json::Value, althar: serde_json::Value) -> Load {
        serde_json::from_value(json!({
            "cpu": 0.5, "memoryUsed": 16.0 * GB, "memoryTotal": 32.0 * GB, "pressure": "normal",
            "swap": { "used": 512.0 * MB, "total": 2.0 * GB }, "history": [{ "cpu": 0.4, "work": 0.1 }],
            "shares": shares, "althar": althar,
        }))
        .unwrap()
    }

    #[test]
    fn says_memory_in_the_unit_that_fits_it() {
        assert_eq!(memory_of(19.5 * GB), "19.5 GB");
        assert_eq!(memory_of(32. * GB), "32 GB");
        assert_eq!(memory_of(640. * MB), "640 MB");
        assert_eq!(memory_of(10.), "1 MB");
        assert_eq!(memory_of(0.), "0 MB");
    }

    #[test]
    fn lists_althars_own_row_among_its_works_by_cpu_and_sums_them() {
        let share = |id: &str, cpu: f64| {
            json!({
                "agent": { "id": "codex", "name": "Codex" }, "cpu": cpu, "kind": "task", "memory": GB, "processes": 3,
                "project": "Tide", "projectId": "p1", "taskId": id, "threadId": "th", "title": "Fix it",
            })
        };
        let glance = glance_of(&load(
            json!([share("a", 0.3), share("b", 0.05)]),
            json!({ "cpu": 0.1, "memory": GB, "processes": 5 }),
        ));
        let rows = glance.rows.unwrap();
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["task a", "althar", "task b"]);
        assert_eq!(rows[1].opens, Some(false));
        assert!((glance.work.unwrap() - 0.45).abs() < 1e-6);
        assert!((glance.work_memory.unwrap() - 3. / 32.).abs() < 1e-6);
        assert!((glance.swap.unwrap().share - 0.25).abs() < 1e-6);
    }

    #[test]
    fn says_nothing_of_its_work_where_it_cant_be_known() {
        let glance = glance_of(&load(json!(null), json!(null)));
        assert_eq!(
            (glance.work, glance.work_memory, glance.rows),
            (None, None, None)
        );
    }
}

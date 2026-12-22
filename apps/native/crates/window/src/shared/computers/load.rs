//! How hard a computer works, as its meter and Settings › Computers draw it (`features/tabs/useLoad.ts`): its CPU and
//! memory, and how much of each is Althar's work.

use althar_words::words;

const GB: f64 = 1_073_741_824.;
const MB: f64 = 1_048_576.;

/// One figure after the point, none where it is a whole number.
fn tenths(value: f64) -> f64 {
    (value * 10.).round() / 10.
}

/// Memory as macOS shows it, in units of 1024: 19.5 GB, 32 GB, 640 MB; anything at all reads as 1 MB, and none as 0 MB.
pub fn memory_of(bytes: f64) -> String {
    let t = &words().app.projects.load;
    if bytes >= GB {
        return t.gigabytes(tenths(bytes / GB));
    }
    t.megabytes(if bytes > 0. {
        (bytes / MB).round().max(1.)
    } else {
        0.
    })
}

#[cfg(feature = "views")]
pub use glance::glance_of;

#[cfg(feature = "views")]
mod glance {
    use althar_contract::{Load, LoadShare, LoadShareKind, MemoryPressure as Pressure};
    use althar_kit::foundations::vocabulary::MemoryPressure;
    use althar_kit::primitives::{LoadGlance, LoadPoint, LoadRow, LoadSwap};
    use althar_words::words;

    use super::memory_of;
    use crate::shared::models::agents::brand_of;
    use crate::shared::thread::kit::brand;

    fn title_of(share: &LoadShare) -> String {
        let t = &words().app.projects.load;
        share.title.clone().unwrap_or_else(|| {
            if share.kind == LoadShareKind::Coordinator {
                t.coordinator.to_owned()
            } else {
                t.default_branch.to_owned()
            }
        })
    }

    /// A piece of work's row, by what it is: a task, a project's coordinator, or its default branch.
    fn row_of(share: &LoadShare) -> LoadRow {
        LoadRow {
            id: match &share.task_id {
                Some(task) => format!("task {task}"),
                None => format!("{} {}", share.kind.as_str(), share.project_id),
            },
            title: title_of(share),
            project: Some(share.project.clone()),
            opens: None,
            agent: share.agent.as_ref().map(|agent| agent.name.clone()),
            mark: share
                .agent
                .as_ref()
                .and_then(|agent| brand_of(&agent.id).and_then(|mark| brand(&format!("{mark:?}")))),
            cpu: share.cpu.0 as f32,
            memory: memory_of(share.memory.0),
            processes: u32::try_from(share.processes).unwrap_or_default(),
        }
    }

    /// The runtime's reading, as the meter draws it.
    pub fn glance_of(load: &Load) -> LoadGlance {
        let total = load.memory_total.0;
        let memory = if total > 0. {
            (load.memory_used.0 / total).min(1.)
        } else {
            0.
        };
        let own = load.althar.as_ref();
        let sum = |part: fn(&LoadShare) -> f64, althar: Option<f64>| {
            load.shares
                .as_ref()
                .map(|shares| shares.iter().map(part).sum::<f64>() + althar.unwrap_or_default())
        };
        let work = sum(|share| share.cpu.0, own.map(|own| own.cpu.0));
        let held = sum(|share| share.memory.0, own.map(|own| own.memory.0));
        let rows = load.shares.as_ref().map(|shares| {
            let mut rows: Vec<LoadRow> = shares.iter().map(row_of).collect();
            if let Some(own) = own {
                // Althar's own row among its work's, by its CPU, as the runtime orders them.
                let cpu = own.cpu.0 as f32;
                let at = rows
                    .iter()
                    .position(|row| row.cpu < cpu)
                    .unwrap_or(rows.len());
                rows.insert(
                    at,
                    LoadRow {
                        id: "althar".into(),
                        title: words().app.projects.load.althar.into(),
                        project: None,
                        opens: Some(false),
                        agent: None,
                        mark: None,
                        cpu,
                        memory: memory_of(own.memory.0),
                        processes: u32::try_from(own.processes).unwrap_or_default(),
                    },
                );
            }
            rows
        });
        LoadGlance {
            cpu: load.cpu.0 as f32,
            work: work.map(|work| work.min(load.cpu.0) as f32),
            memory: memory as f32,
            work_memory: held
                .filter(|_| total > 0.)
                .map(|held| (held / total).min(memory) as f32),
            memory_used: memory_of(load.memory_used.0),
            memory_total: memory_of(total),
            swap: load
                .swap
                .as_ref()
                .filter(|swap| swap.total.0 > 0.)
                .map(|swap| LoadSwap {
                    share: (swap.used.0 / swap.total.0).min(1.) as f32,
                    used: memory_of(swap.used.0),
                    total: memory_of(swap.total.0),
                }),
            pressure: match load.pressure {
                Some(Pressure::Normal) => Some(MemoryPressure::Normal),
                Some(Pressure::Warning) => Some(MemoryPressure::Warning),
                Some(Pressure::Critical) => Some(MemoryPressure::Critical),
                _ => None,
            },
            rows,
            history: load
                .history
                .iter()
                .map(|point| LoadPoint {
                    cpu: point.cpu.0 as f32,
                    work: point.work.0 as f32,
                })
                .collect(),
        }
    }
}

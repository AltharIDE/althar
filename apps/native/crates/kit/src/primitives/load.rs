//! `chrome/LoadMeter/load.ts`: what a readout of this computer's load is given, measured and formatted by the
//! consumer (the whole of it, Althar's work's part, and each piece of that work's share), how it is said under load,
//! and how a meter draws it in steps, held still through small changes.

use althar_words::types::LoadPeekText;
use serde::Deserialize;

use crate::foundations::{Brand, MemoryPressure};

/// One piece of Althar's work, and its share of this computer: a task's agents and runs, a project's coordinator, a
/// run of its default branch, or Althar itself.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadRow {
    pub id: String,
    /// What it is, as the person knows it: the task's title, the project's coordinator, or Althar.
    pub title: String,
    /// The project it is in; none for Althar itself.
    #[serde(default)]
    pub project: Option<String>,
    /// Whether the row opens its work: Althar itself has none to open.
    #[serde(default)]
    pub opens: Option<bool>,
    /// The agent leading it, by name; none for a run.
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub mark: Option<Brand>,
    /// Its share of all the CPU, 0 to 1.
    pub cpu: f32,
    /// The memory it holds, formatted: 1.8 GB.
    pub memory: String,
    /// How many processes it is, with everything it started.
    pub processes: u32,
}

/// A reading of the CPU, 0 to 1: all of it, and Althar's work's part.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct LoadPoint {
    pub cpu: f32,
    pub work: f32,
}

/// Swap, where the computer has any: how much of it is in use, 0 to 1, and that and all of it, formatted.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LoadSwap {
    pub share: f32,
    pub used: String,
    pub total: String,
}

/// A reading of this computer's load, as the meter and its peek are given it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadGlance {
    /// All the CPU in use, 0 to 1, across every core.
    pub cpu: f32,
    /// Althar's work's part of `cpu`; none where it can't be known.
    pub work: Option<f32>,
    /// Memory in use, 0 to 1, without what the system keeps as cache.
    pub memory: f32,
    /// Althar's work's part of `memory`; none where it can't be known.
    pub work_memory: Option<f32>,
    /// Memory in use and all of it, formatted: 21.4 GB, 32 GB.
    pub memory_used: String,
    pub memory_total: String,
    #[serde(default)]
    pub swap: Option<LoadSwap>,
    /// None where the system doesn't say.
    pub pressure: Option<MemoryPressure>,
    /// Althar's work, most CPU first; empty when none runs, none where it can't be known.
    pub rows: Option<Vec<LoadRow>>,
    /// The last readings, oldest first, the last of them this one.
    pub history: Vec<LoadPoint>,
}

/// Why fewer agents than the person's number may work for now: this computer's memory, or its CPU, is under pressure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentsWhy {
    Memory,
    Cpu,
}

impl AgentsWhy {
    /// As the words take it.
    pub fn as_str(self) -> &'static str {
        match self {
            AgentsWhy::Memory => "memory",
            AgentsWhy::Cpu => "cpu",
        }
    }
}

/// The agents this computer runs at once, as they stand: how many are at work of the person's number, how many may
/// work for now (fewer while the computer is under load, and why), and how many tasks wait for one.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadAgents {
    pub busy: u32,
    /// The person's number, Agents at once, or the default.
    pub configured: u32,
    /// How many may work for now: `configured`, or fewer while the computer is under load.
    pub at_once: u32,
    /// Why fewer, while it is.
    pub why: Option<AgentsWhy>,
    pub waiting: u32,
    /// Besides `busy`, the agents at work on the workspace's workers: they take none of this computer's places.
    #[serde(default)]
    pub on_workers: Option<u32>,
}

/// Where one of the workspace's workers stands: at work, on as many tasks as its own number lets, free for the next,
/// not ready for one (its own check found its agents' sandbox, or every agent signed in there, can't start), out of
/// memory or disk space, not connected, or updating.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkerState {
    Working,
    Free,
    Unready,
    Full,
    Offline,
    /// `'updating'`, which a worker's `state` may also be.
    Updating,
}

/// How busy a worker is against its own number: the workspace's tasks at work there, and how many it takes at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerAgents {
    pub running: u32,
    pub at_once: u32,
}

/// One of the workspace's workers, as the peek lists it under the workspace's own readings.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadWorker {
    pub id: String,
    /// As the person knows it: Linux worker 3f9a2c.
    pub name: String,
    pub state: WorkerState,
    /// How busy it is against its own number, where it says.
    #[serde(default)]
    pub agents: Option<WorkerAgents>,
    /// Its CPU in use, 0 to 1, where it reports it.
    #[serde(default)]
    pub cpu: Option<f32>,
    /// Its memory in use, 0 to 1, where it reports it.
    #[serde(default)]
    pub memory: Option<f32>,
    /// Offline: since when, in words (12m ago).
    #[serde(default)]
    pub away: Option<String>,
    /// Not ready: why, in words (Claude Code couldn’t start).
    #[serde(default)]
    pub why: Option<String>,
    /// An update waits to start there, once its tasks are done: it takes no new task meanwhile.
    #[serde(default)]
    pub update_next: bool,
}

/// Fewer than the number may work for now, and why; none while as many may as it says.
pub fn fewer_of(agents: &LoadAgents) -> Option<(u32, AgentsWhy)> {
    match agents.why {
        Some(why) if agents.at_once < agents.configured => Some((agents.at_once, why)),
        _ => None,
    }
}

/// Until when fewer may work: “until memory frees up”.
pub fn frees_up_words(why: AgentsWhy) -> String {
    althar_words::words().kit.chrome.load.frees_up(why.as_str())
}

/// Fewer for now, and until when, as the peek and the slider say it: “1 at a time until memory frees up”.
pub fn fewer_words(at_once: u32, why: AgentsWhy) -> String {
    althar_words::words()
        .kit
        .chrome
        .load
        .fewer(f64::from(at_once), why.as_str())
}

/// A task held back by it, as Up next and the task say it: “Held back until memory frees up”.
pub fn held_back_words(why: AgentsWhy) -> String {
    althar_words::words()
        .kit
        .chrome
        .load
        .held_back(why.as_str())
}

/// Where a worker stands, in a few words at its row's end: offline and since when, full, free, or its agents of its
/// number; and that an update waits, in place of Free, else beside where it stands.
pub fn worker_standing(worker: &LoadWorker, t: &LoadPeekText) -> String {
    let standing = worker_standing_now(worker, t);
    if !worker.update_next {
        return standing;
    }
    match standing == t.worker_state.free {
        true => t.worker_update_next.to_owned(),
        false => t.worker_standing_then(&standing, t.worker_update_next),
    }
}

fn worker_standing_now(worker: &LoadWorker, t: &LoadPeekText) -> String {
    let named = |state: WorkerState| {
        let names = &t.worker_state;
        match state {
            WorkerState::Working => names.working,
            WorkerState::Free => names.free,
            WorkerState::Unready => names.unready,
            WorkerState::Full => names.full,
            WorkerState::Offline => names.offline,
            WorkerState::Updating => names.updating,
        }
        .to_owned()
    };
    match worker.state {
        WorkerState::Offline => match &worker.away {
            Some(away) => t.worker_away(away),
            None => named(WorkerState::Offline),
        },
        state @ (WorkerState::Full | WorkerState::Updating | WorkerState::Unready) => named(state),
        state => match worker.agents {
            Some(agents) if !(agents.running == 0 && state == WorkerState::Free) => {
                t.worker_agents(f64::from(agents.running), f64::from(agents.at_once))
            }
            _ => named(state),
        },
    }
}

/// Whether memory is short enough to say: a Mac compressing it or moving it to disk.
pub fn strained(pressure: Option<MemoryPressure>) -> bool {
    match pressure {
        None | Some(MemoryPressure::Normal) => false,
        Some(MemoryPressure::Warning | MemoryPressure::Critical) => true,
    }
}

/// A share, 0 to 1, as a whole percent.
pub fn percent(share: f32) -> u32 {
    // `Math.round`: a half goes up.
    (share.clamp(0., 1.) * 100. + 0.5).floor() as u32
}

/// How many steps a meter has.
pub const STEPS: u32 = 5;

/// How far past the middle between two steps a share must go to change step: a fifth of a step, four points of the
/// load in five steps.
const MARGIN: f32 = 0.2;

/// How many of `of` steps a share lights, held at `held` until the share is well past the next step or well under
/// it: a load sitting on the line between two steps doesn't flick between them.
pub fn held_steps(share: f32, of: u32, held: Option<u32>) -> u32 {
    let exact = share.clamp(0., 1.) * of as f32;
    match held {
        Some(held) if (exact - held as f32).abs() < 0.5 + MARGIN => held,
        _ => (exact + 0.5).floor() as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AgentsWhy, LoadAgents, LoadWorker, WorkerAgents, WorkerState, fewer_of, fewer_words,
        held_steps, percent, strained, worker_standing,
    };
    use crate::foundations::MemoryPressure;

    /// The WithWorkers story's play, its words: offline since when, its agents of its number, Free; and an update
    /// waiting, in place of Free or beside where it stands.
    #[test]
    fn a_worker_says_where_it_stands() {
        let t = althar_words::words().kit.chrome.load_peek;
        let worker = |state, agents: Option<(u32, u32)>| LoadWorker {
            id: "w".into(),
            name: "Linux worker 3f9a2c".into(),
            state,
            agents: agents.map(|(running, at_once)| WorkerAgents { running, at_once }),
            cpu: None,
            memory: None,
            away: None,
            why: None,
            update_next: false,
        };
        let away = LoadWorker {
            away: Some("12m ago".into()),
            ..worker(WorkerState::Offline, None)
        };
        assert_eq!(worker_standing(&away, &t), "Offline 12m ago");
        assert_eq!(
            worker_standing(&worker(WorkerState::Offline, None), &t),
            "Offline"
        );
        assert_eq!(
            worker_standing(&worker(WorkerState::Working, Some((2, 6))), &t),
            "2 of 6"
        );
        assert_eq!(
            worker_standing(&worker(WorkerState::Full, Some((4, 4))), &t),
            "Full"
        );
        assert_eq!(
            worker_standing(&worker(WorkerState::Free, Some((0, 3))), &t),
            "Free"
        );
        let next = |worker: LoadWorker| LoadWorker {
            update_next: true,
            ..worker
        };
        assert_eq!(
            worker_standing(&next(worker(WorkerState::Free, Some((0, 3)))), &t),
            t.worker_update_next
        );
        assert_eq!(
            worker_standing(&next(worker(WorkerState::Working, Some((2, 3)))), &t),
            t.worker_standing_then("2 of 3", t.worker_update_next)
        );
    }

    /// `changes step only once the load is well past the middle between two`.
    #[test]
    fn it_changes_step_only_well_past_the_middle() {
        // Held at none: a load just over the middle stays there; well over it, it lights one.
        assert_eq!(held_steps(0.12, 5, Some(0)), 0);
        assert_eq!(held_steps(0.15, 5, Some(0)), 1);
        // Held at one: back under the middle it stays; well under, it goes out.
        assert_eq!(held_steps(0.09, 5, Some(1)), 1);
        assert_eq!(held_steps(0.05, 5, Some(1)), 0);
        // A jump goes straight to its step; nothing held, it rounds.
        assert_eq!(held_steps(0.9, 5, Some(1)), 5);
        assert_eq!(held_steps(0.5, 5, None), 3);
        assert_eq!(held_steps(1.4, 5, None), 5);
    }

    /// `holds its steps still through readings on the line between two`, as the meter keeps its step.
    #[test]
    fn it_holds_still_through_readings_on_the_line() {
        let mut lit = None;
        let steps: Vec<u32> = [0.09, 0.12, 0.15, 0.1, 0.04]
            .into_iter()
            .map(|cpu| {
                let now = held_steps(cpu, 5, lit);
                lit = Some(now);
                now
            })
            .collect();
        assert_eq!(steps, [0, 0, 1, 1, 0]);
    }

    /// `rounds a share to a whole percent, within 0 to 100`.
    #[test]
    fn a_share_is_a_whole_percent() {
        assert_eq!([percent(-0.1), percent(0.555), percent(2.)], [0, 56, 100]);
    }

    #[test]
    fn fewer_is_said_only_while_fewer_may_work() {
        let agents = LoadAgents {
            busy: 1,
            configured: 3,
            at_once: 1,
            why: Some(AgentsWhy::Memory),
            waiting: 2,
            on_workers: None,
        };
        assert_eq!(fewer_of(&agents), Some((1, AgentsWhy::Memory)));
        assert_eq!(
            fewer_of(&LoadAgents {
                at_once: 3,
                ..agents.clone()
            }),
            None
        );
        assert_eq!(
            fewer_words(1, AgentsWhy::Memory),
            "1 at a time until memory frees up"
        );
        assert!(strained(Some(MemoryPressure::Warning)));
        assert!(!strained(Some(MemoryPressure::Normal)) && !strained(None));
    }
}

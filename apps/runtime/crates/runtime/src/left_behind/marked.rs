//! What Althar lost track of, found and stopped by its mark alone (`stopMarked`, packages/runtime/src/workflow/tasks/
//! leftBehind.ts): a process whose environment says whose work it is, as all that Althar starts carries.
//!
//! Each stop is sure of what it stops: the process carries the mark of a piece of work this store knows and says is over, or
//! a marked one started it; it is in no tree of Althar's, nor what Althar runs under; and it is the same process, by when it
//! started, in two listings and again as each signal is sent. One with no mark, or the mark of work this store doesn't know,
//! as another Althar's, is never touched. Windows lets no process read another's environment, so nothing is found there.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use althar_kit::machine::owners::{ALTHAR, owners_of, same_process};
use althar_kit::machine::reader::{Listing, list_processes};
use althar_kit::machine::reading::marks_of;
use althar_kit::machine::stopping::{GRACE, Seen, stop_processes};
use althar_kit::machine::work::{RUN, WORK, WORKER, Work};
use althar_rt_place::worktrees::on_disk;
use althar_rt_read::Connection;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError, Reads};

/// A process's whole tree, as `owners_of` claims it, under this name: what Althar keeps track of, never stopped by its mark.
const KEPT: &str = "kept";

/// What runs beside this runtime that it must spare, though the ids of its work are the same: another runtime under the harness
/// that started both, or under another's.
#[derive(Clone, Debug, Default)]
pub struct Beside {
    /// The process that started this one, all of whose own is spared.
    pub harness: Option<u32>,
    /// This runtime's own home folder, which all it starts is given: what has another is another's.
    pub home: Option<String>,
}

impl Beside {
    /// As this process was started: nothing is beside it but under a harness.
    pub fn here() -> Self {
        #[cfg(all(unix, feature = "testing"))]
        let beside = Self {
            harness: Some(std::os::unix::process::parent_id()),
            home: std::env::var("HOME").ok(),
        };
        #[cfg(not(all(unix, feature = "testing")))]
        let beside = Self::default();
        beside
    }
}

/// Which marked work is to stop.
#[derive(Clone, Debug)]
pub enum Over {
    /// One task's, as it settles.
    Task(String),
    /// Whatever this store says is over: a task settled or its project removed, a project's that is removed, an agent's session
    /// or a run that has ended.
    Recorded,
}

/// A process and what it runs under, up to the first: what Althar must never stop.
fn forebears_of(listing: &Listing, pid: u32) -> BTreeSet<u32> {
    let mut forebears = BTreeSet::new();
    let mut at = Some(pid);
    while let Some(pid) = at.filter(|pid| forebears.insert(*pid)) {
        at = listing.processes.get(&pid).map(|listed| listed.parent);
    }
    forebears
}

/// What is never stopped by its mark: Althar and what it runs under, and, beside another under a `harness`, all of that.
fn spared_of(listing: &Listing, pid: u32, harness: Option<u32>) -> BTreeSet<u32> {
    let mut spared = forebears_of(listing, pid);
    if let Some(harness) = harness {
        let under = |one: &u32| forebears_of(listing, *one).contains(&harness);
        spared.extend(listing.processes.keys().copied().filter(under));
    }
    spared
}

/// What to stop by its mark: every process whose mark is one of `over`, with all it started, but nothing in Althar's own tree
/// (`app`, which holds what it keeps track of: its agents and its runs) and nothing `spared`.
fn doomed_of(
    listing: &Listing,
    marks: &BTreeMap<u32, String>,
    over: &HashSet<String>,
    app: u32,
    spared: &BTreeSet<u32>,
) -> Vec<u32> {
    let owners = owners_of(listing, &[(app, KEPT.to_owned())], None, marks).into_iter();
    let doomed = owners.filter(|(pid, work)| {
        work != KEPT && work != ALTHAR && !spared.contains(pid) && over.contains(work)
    });
    doomed.map(|(pid, _)| pid).collect()
}

/// Whether a mark is of work settled or removed in this store: one it doesn't know is someone else's.
fn is_over(connection: &Connection, name: &str, mark: &str) -> Result<bool, ReadError> {
    let (query, id) = match (name, Work::of(mark)) {
        (WORKER, _) => (
            "SELECT ended_at IS NOT NULL FROM provider_sessions WHERE id = ?1",
            mark,
        ),
        (RUN, _) => (
            "SELECT ended_at IS NOT NULL FROM processes WHERE id = ?1 AND purpose = 'run'",
            mark,
        ),
        (_, Some(Work::Task(task))) => (
            "SELECT k.state IN ('done', 'abandoned') OR p.archived_at IS NOT NULL
               FROM tasks k JOIN projects p ON p.id = k.project_id WHERE k.id = ?1",
            task,
        ),
        (_, Some(Work::Coordinator(project) | Work::Run(project))) => (
            "SELECT archived_at IS NOT NULL FROM projects WHERE id = ?1",
            project,
        ),
        (_, None) => return Ok(false),
    };
    let over = first(connection, query, [id], |row| row.get::<_, bool>(0))?;
    Ok(over.unwrap_or(false))
}

/// What carries a mark, by its variable, of the processes no tree of Althar's reaches.
struct Found {
    listing: Listing,
    spared: BTreeSet<u32>,
    marks: Vec<(&'static str, BTreeMap<u32, String>)>,
}

/// Blocks as long as the system takes to answer.
fn look(beside: &Beside, names: &[&'static str]) -> Option<Found> {
    let listing = list_processes()?;
    let app = std::process::id();
    let spared = spared_of(&listing, app, beside.harness);
    let kept = owners_of(&listing, &[(app, KEPT.to_owned())], None, &BTreeMap::new());
    // Only those no tree of Althar's reaches carry a mark worth reading.
    let pids = listing.processes.keys().copied();
    let candidates: Vec<u32> = pids
        .filter(|pid| !kept.contains_key(pid) && !spared.contains(pid))
        .collect();
    let marked = names.iter().map(|name| {
        let mut marks = marks_of(&candidates, name);
        if let Some(home) = beside.home.as_ref().filter(|_| !marks.is_empty()) {
            let homes = marks_of(&marks.keys().copied().collect::<Vec<_>>(), "HOME");
            marks.retain(|pid, _| homes.get(pid) == Some(home));
        }
        (*name, marks)
    });
    let marks: Vec<_> = marked.filter(|(_, marks)| !marks.is_empty()).collect();
    Some(Found {
        listing,
        spared,
        marks,
    })
}

/// Stops what carries work that is `over` in its environment, outside Althar's own tree; what outlived it.
pub async fn stop_marked(
    reads: &Reads,
    beside: &Beside,
    over: Over,
) -> Result<Vec<u32>, ReadError> {
    let names: &[&'static str] = match over {
        Over::Task(_) => &[WORK],
        // A command can escape its group before its agent exits: it still belongs to that session, or to that run.
        Over::Recorded => &[WORK, WORKER, RUN],
    };
    let here = beside.clone();
    let found = on_disk(move || look(&here, names)).await.flatten();
    let Some(Found {
        listing,
        spared,
        marks,
    }) = found.filter(|found| !found.marks.is_empty())
    else {
        return Ok(Vec::new());
    };
    let mut pids = BTreeSet::new();
    for (name, marks) in marks {
        let works: HashSet<String> = marks.values().cloned().collect();
        let over: HashSet<String> = match &over {
            Over::Task(task) => HashSet::from([Work::Task(task).said()]),
            Over::Recorded => {
                let read = move |connection: &Connection| {
                    let mut over = HashSet::new();
                    for work in works {
                        if is_over(connection, name, &work)? {
                            over.insert(work);
                        }
                    }
                    Ok::<_, ReadError>(over)
                };
                reads.run(Lane::Background, read).await?
            }
        };
        pids.extend(doomed_of(
            &listing,
            &marks,
            &over,
            std::process::id(),
            &spared,
        ));
    }
    if pids.is_empty() {
        return Ok(Vec::new());
    }
    let current = on_disk(list_processes).await.flatten().unwrap_or_default();
    let is_there = |pid: &u32| {
        let (was, now) = (listing.processes.get(pid), current.processes.get(pid));
        same_process(was, now)
    };
    let still: Vec<u32> = pids.into_iter().filter(is_there).collect();
    if still.is_empty() {
        return Ok(Vec::new());
    }
    tracing::info!(pids = ?still, "Stopping unowned processes");
    let seen: Vec<Seen> = (still.iter())
        .map(|pid| Seen::in_listing(&listing, *pid))
        .collect();
    Ok(stop_processes(&seen, GRACE).await)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet, HashSet};

    use althar_kit::machine::reader::{Listed, Listing};

    use super::{doomed_of, forebears_of, spared_of};

    /// Althar (20), under the shell it was started from (10), with an agent (30) and the server it started (31); a server that
    /// left its agent (40), and what it started, unmarked (41); another task's (50), and one no Althar started (60).
    const PARENTS: [(u32, u32); 9] = [
        (1, 1),
        (10, 1),
        (20, 10),
        (30, 20),
        (31, 30),
        (40, 1),
        (41, 40),
        (50, 1),
        (60, 1),
    ];

    fn listing(more: &[(u32, u32)]) -> Listing {
        let listed = |&(pid, parent): &(u32, u32)| {
            let listed = Listed {
                parent,
                cpu: 0,
                memory: 0,
                started: None,
            };
            (pid, listed)
        };
        Listing {
            processes: PARENTS.iter().chain(more).map(listed).collect(),
            reaped: true,
        }
    }

    fn marks(more: &[u32]) -> BTreeMap<u32, String> {
        let ours = [10, 20, 30, 31, 40].iter().chain(more);
        let ours = ours.map(|pid| (*pid, "task:task_a".to_owned()));
        ours.chain([(50, "task:task_b".to_owned())]).collect()
    }

    fn over(work: &str) -> HashSet<String> {
        HashSet::from([work.to_owned()])
    }

    #[test]
    fn what_stops_carries_the_work_outside_althars_tree_and_what_it_runs_under() {
        let listing = listing(&[]);
        let spared = forebears_of(&listing, 20);
        assert_eq!(spared, BTreeSet::from([1, 10, 20]));
        let doomed = |marks: BTreeMap<u32, String>, work| {
            doomed_of(&listing, &marks, &over(work), 20, &spared)
        };
        assert_eq!(doomed(marks(&[]), "task:task_a"), [40, 41]);
        assert!(doomed(marks(&[]), "task:task_c").is_empty());
        assert!(doomed(BTreeMap::new(), "task:task_a").is_empty());
    }

    #[test]
    fn nothing_of_another_runtimes_under_the_same_harness_stops_though_its_ids_are_the_same() {
        // The other runtime, under the harness that runs both, with an agent on the same task.
        let listing = listing(&[(70, 10), (71, 70)]);
        let stopped = |harness| {
            let spared = spared_of(&listing, 20, harness);
            doomed_of(&listing, &marks(&[71]), &over("task:task_a"), 20, &spared)
        };
        assert_eq!(stopped(None), [40, 41, 70, 71]);
        assert_eq!(stopped(Some(10)), [40, 41]);
    }
}

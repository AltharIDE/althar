//! Whose work each process is, and what each piece of work used between two listings (`ownersOf` and `usedOf`,
//! kit/machine/machine.ts).

use std::collections::{BTreeMap, HashMap, VecDeque};

use super::reader::{Listed, Listing};

/// Althar itself, as a piece of work: the app, its windows and the runtime.
pub const ALTHAR: &str = "althar";
/// How far up a process's forebears are followed.
const FOREBEARS: usize = 64;

/// Whether two listings' processes under one pid are the same process: by when it started where both say, else by its time
/// not falling.
pub fn same_process(was: Option<&Listed>, now: Option<&Listed>) -> bool {
    let (Some(was), Some(now)) = (was, now) else {
        return false;
    };
    match (was.started, now.started) {
        (Some(was), Some(now)) => was == now,
        _ => was.cpu <= now.cpu,
    }
}

/// Whose work each process is, by pid: everything the processes each piece of work was started as started, for the first
/// that reaches it; then the app's own ([`ALTHAR`]); then whatever is left that carries a piece of work in its environment
/// (`marks`), with everything it started. One none of these reaches is no one's.
pub fn owners_of(
    listing: &Listing,
    roots: &[(u32, String)],
    app: Option<u32>,
    marks: &BTreeMap<u32, String>,
) -> BTreeMap<u32, String> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (&pid, listed) in &listing.processes {
        if listed.parent != pid {
            children.entry(listed.parent).or_default().push(pid);
        }
    }
    let mut owners = BTreeMap::new();
    let mut claim = |root: u32, key: &str| {
        let mut queue = VecDeque::from([root]);
        while let Some(pid) = queue.pop_front() {
            if owners.contains_key(&pid) || !listing.processes.contains_key(&pid) {
                continue;
            }
            owners.insert(pid, key.to_owned());
            queue.extend(children.get(&pid).into_iter().flatten());
        }
    };
    for (pid, key) in roots {
        claim(*pid, key);
    }
    if let Some(app) = app {
        claim(app, ALTHAR);
    }
    // Those that started first first: each claims what it started, marked or not.
    let started = |pid: u32| {
        let listed = listing.processes.get(&pid);
        listed
            .and_then(|listed| listed.started)
            .unwrap_or(pid.into())
    };
    let mut marked: Vec<(&u32, &String)> = marks.iter().collect();
    marked.sort_by_key(|(pid, _)| started(**pid));
    for (pid, key) in marked {
        claim(*pid, key);
    }
    owners
}

/// What a piece of work used between two readings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Used {
    /// CPU time, in milliseconds.
    pub cpu: u64,
    /// Memory held now, in bytes.
    pub memory: u64,
    pub processes: i64,
}

/// What each piece of work used between two listings, by whose each process is now ([`owners_of`]): each process's time since
/// the first listing, or all of it for one new since. Where a process's time counts what its reaped children used, one that
/// ended in between has its time added to whichever of its forebears reaped it, the time it had then included, so that time is
/// taken off the forebear's, as it was counted before: what remains is what the ended one used since, and what anything that
/// started and ended in between used, all of it. A process reaped by one that isn't any work's, as an orphan is, takes the end
/// of its time with it; one whose parent ended before it, while the grandparent reaped the parent, is taken off once too
/// often, so a piece of work's time never falls below none.
pub fn used_of(
    owners: &BTreeMap<u32, String>,
    before: &Listing,
    after: &Listing,
) -> BTreeMap<String, Used> {
    let (was, now) = (
        |pid: u32| before.processes.get(&pid),
        |pid: u32| after.processes.get(&pid),
    );
    let same = |pid: u32| same_process(was(pid), now(pid));
    // Whole, below none too, until all that ended is taken off.
    let mut used: BTreeMap<&str, (i128, u64, i64)> = BTreeMap::new();
    for (&pid, key) in owners {
        let Some(listed) = now(pid) else { continue };
        let since = match was(pid) {
            Some(was) if same(pid) => i128::from(listed.cpu) - i128::from(was.cpu),
            _ => i128::from(listed.cpu),
        };
        let its = used.entry(key).or_default();
        its.0 += since;
        its.1 = its.1.saturating_add(listed.memory);
        its.2 += 1;
    }
    let ended = before
        .processes
        .iter()
        .filter(|(pid, _)| after.reaped && !same(**pid));
    for (_, ended) in ended {
        // Its nearest forebear still running, through any that ended with it.
        let mut forebear = ended.parent;
        for _ in 0..FOREBEARS {
            match was(forebear) {
                Some(up) if !same(forebear) && up.parent != forebear => forebear = up.parent,
                _ => break,
            }
        }
        let key = owners.get(&forebear).filter(|_| same(forebear));
        if let Some(its) = key.and_then(|key| used.get_mut(key.as_str())) {
            its.0 -= i128::from(ended.cpu);
        }
    }
    let used = used.into_iter().map(|(key, (cpu, memory, processes))| {
        let cpu = u64::try_from(cpu.max(0)).unwrap_or(u64::MAX);
        let used = Used {
            cpu,
            memory,
            processes,
        };
        (key.to_owned(), used)
    });
    used.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(parent: u32, cpu: u64, memory: u64) -> Listed {
        Listed {
            parent,
            cpu,
            memory,
            started: None,
        }
    }

    fn listing(reaped: bool, processes: &[(u32, Listed)]) -> Listing {
        Listing {
            processes: processes.iter().copied().collect(),
            reaped,
        }
    }

    fn owned<K: Copy + Ord>(owners: &[(K, &str)]) -> BTreeMap<K, String> {
        owners
            .iter()
            .map(|&(pid, key)| (pid, key.to_owned()))
            .collect()
    }

    #[test]
    fn gives_each_process_to_the_first_work_whose_tree_reaches_it_then_to_the_app_then_to_the_work_its_environment_names()
     {
        let parents = [
            (1, 0),
            // The lead, and the reviewer started under its tree: counted once, for the lead.
            (10, 1),
            (11, 10),
            // The app, its runtime, and the agent the runtime started.
            (50, 1),
            (51, 50),
            (52, 51),
            // A server the lead started in the background, left to launchd, and what it started.
            (60, 1),
            (61, 60),
            // Someone else's.
            (70, 1),
        ];
        let processes = parents.map(|(pid, parent)| (pid, listed(parent, 0, 0)));
        let roots = [
            (52, "task:t2"),
            (10, "task:t1"),
            (11, "task:t3"),
            // Gone: nothing.
            (20, "coordinator:p1"),
        ];
        let owners = owners_of(
            &listing(false, &processes),
            &roots.map(|(pid, key)| (pid, key.to_owned())),
            Some(50),
            // A mark on a process a tree reached doesn't take it.
            &owned(&[(60, "task:t1"), (11, "task:t9")]),
        );
        let whose = owned(&[
            (10, "task:t1"),
            (11, "task:t1"),
            (50, ALTHAR),
            (51, ALTHAR),
            (52, "task:t2"),
            (60, "task:t1"),
            (61, "task:t1"),
        ]);
        assert_eq!(owners, whose);
    }

    #[test]
    fn a_marked_process_that_started_first_claims_what_it_started() {
        let born = |parent: u32, started: u64| Listed {
            started: Some(started),
            ..listed(parent, 0, 0)
        };
        let processes = listing(
            true,
            &[(80, born(1, 2)), (90, born(1, 1)), (91, born(90, 3))],
        );
        let marks = owned(&[(80, "task:a"), (90, "task:b"), (91, "task:c")]);
        let owners = owners_of(&processes, &[], None, &marks);
        assert_eq!(
            owners,
            owned(&[(80, "task:a"), (90, "task:b"), (91, "task:b")])
        );
    }

    #[test]
    fn gives_each_piece_of_work_what_its_processes_used_all_of_it_for_one_new_since() {
        let before = [
            (10, listed(1, 1_000, 0)),
            (11, listed(10, 500, 0)),
            (30, listed(1, 9_000, 0)),
        ];
        let after = [
            (10, listed(1, 1_200, 100)),
            (11, listed(10, 1_500, 200)),
            (12, listed(11, 300, 50)),
            // A run whose pid was another process's before, with less time than that one had: all of its time is new.
            (30, listed(1, 40, 10)),
        ];
        let owners = owned(&[
            (10, "task:t1"),
            (11, "task:t1"),
            (12, "task:t1"),
            (30, "run:p1"),
        ]);
        let used = used_of(&owners, &listing(false, &before), &listing(false, &after));
        let task = Used {
            cpu: 200 + 1_000 + 300,
            memory: 350,
            processes: 3,
        };
        let run = Used {
            cpu: 40,
            memory: 10,
            processes: 1,
        };
        assert_eq!(used.get("task:t1"), Some(&task));
        assert_eq!(used.get("run:p1"), Some(&run));
        assert_eq!(used.len(), 2);
    }

    #[test]
    fn tells_a_process_from_a_later_one_given_its_pid_by_when_it_started_where_the_listing_says() {
        let was = Listed {
            started: Some(5),
            ..listed(1, 100, 0)
        };
        let later = |started, cpu| Listed {
            started: Some(started),
            cpu,
            ..was
        };
        assert!(same_process(Some(&was), Some(&later(5, 150))));
        // Started later, with more time than the one before had: another process all the same.
        assert!(!same_process(Some(&was), Some(&later(6, 150))));
        assert!(!same_process(
            Some(&listed(1, 100, 0)),
            Some(&listed(1, 50, 0))
        ));
        assert!(!same_process(None, Some(&was)));
    }

    #[test]
    fn counts_what_ended_between_two_listings_where_a_processs_time_counts_its_reaped_childrens() {
        let before = listing(
            true,
            &[
                (10, listed(1, 1_000, 0)),
                // A test run the lead started, and its worker: both end before the second listing, and the lead reaps them.
                (11, listed(10, 400, 0)),
                (12, listed(11, 2_000, 0)),
                // A command started by something that is no work's, ended since.
                (80, listed(1, 7_000, 0)),
            ],
        );
        let owners = owned(&[(10, "task:t1")]);
        let used = |reaped: bool, cpu: u64| {
            let after = listing(reaped, &[(10, listed(1, cpu, 100))]);
            let used = used_of(&owners, &before, &after);
            used.get("task:t1").map(|used| used.cpu)
        };
        // The lead's time now counts the run's and its worker's, all of them: 50 its own since, 300 the run's and 1,500 the
        // worker's since the first listing, and 4,000 of a check that started and ended between the two.
        let all = 1_000 + 50 + 400 + 300 + 2_000 + 1_500 + 4_000;
        assert_eq!(used(true, all), Some(50 + 300 + 1_500 + 4_000));
        // Where a listing's times count only each process's own, what ended is gone with it, and nothing is taken off.
        assert_eq!(used(false, 1_050), Some(50));
        // One taken off once too often, its parent having ended before it, never counts below none.
        assert_eq!(used(true, 1_000 + 400), Some(0));
    }
}

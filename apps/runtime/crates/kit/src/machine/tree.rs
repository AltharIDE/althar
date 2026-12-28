//! What is worked out from a listing of the computer's processes (kit/machine/ports.ts's `parentsOf` and `treeOf`,
//! processTree.ts): each process's parent, a process's descendants, the CPU time they used, and whether a tree did
//! work between two listings, the sign of life a turn shows while nothing it says reaches Althar, such as a long build
//! or a test run.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::reader::{Listed, Listing};

/// Each process and its parent, from a listing. Windows keeps a process's parent after that parent has gone, and gives
/// its pid to a later process: one said to be a parent that started after the process is that later one, not its
/// parent, as a server that took the pid of the process that started Windows' own services would have them all for its
/// children, and their ports for its own (#595). That link is left out; one whose start isn't known keeps its parent.
pub fn parents_of(listing: &Listing) -> BTreeMap<u32, u32> {
    listing
        .processes
        .iter()
        .filter(|(_, listed)| {
            let parent = listing.processes.get(&listed.parent).and_then(|parent| parent.started);
            !matches!((listed.started, parent), (Some(born), Some(parent_born)) if parent_born > born)
        })
        .map(|(&pid, listed)| (pid, listed.parent))
        .collect()
}

/// `roots` and everything they started, from each process's parent.
pub fn tree_of(parents: &BTreeMap<u32, u32>, roots: &[u32]) -> BTreeSet<u32> {
    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (&own, &parent) in parents {
        children.entry(parent).or_default().push(own);
    }
    let mut tree = BTreeSet::new();
    let mut queue: VecDeque<u32> = roots.iter().copied().collect();
    while let Some(next) = queue.pop_front() {
        if tree.insert(next) {
            queue.extend(children.get(&next).into_iter().flatten());
        }
    }
    tree
}

/// `ps`'s CPU time, `[[dd-]hh:]mm:ss[.cc]`, in milliseconds; none for anything else.
pub fn cpu_time_of(text: &str) -> Option<u64> {
    let text = text.trim();
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let (days, rest) = match text.split_once('-') {
        Some((days, rest)) if digits(days) => (days, rest),
        Some(_) => return None,
        None => ("0", text),
    };
    let parts: Vec<&str> = rest.split(':').collect();
    let (hours, minutes, seconds) = match parts[..] {
        [minutes, seconds] => ("0", minutes, seconds),
        [hours, minutes, seconds] if digits(hours) => (hours, minutes, seconds),
        _ => return None,
    };
    let (whole, fraction) = seconds
        .split_once('.')
        .map_or((seconds, None), |(whole, part)| (whole, Some(part)));
    if !digits(minutes) || !digits(whole) || fraction.is_some_and(|part| !digits(part)) {
        return None;
    }
    let number = |part: &str| part.parse::<f64>().ok();
    let total = ((number(days)? * 24.0 + number(hours)?) * 60.0 * 60.0
        + number(minutes)? * 60.0
        + number(seconds)?)
        * 1000.0;
    // Rounded as JavaScript's Math.round rounds a time, never negative.
    Some(total.round() as u64)
}

/// The processes in `ps -A -o pid=,ppid=,time=[,rss=]`'s lines, each with its own CPU time (`ps` counts no reaped
/// children's) and, where `rss` is there, its resident memory; a line that isn't one is left out.
pub fn ps_listing(text: &str) -> Listing {
    let mut processes = BTreeMap::new();
    for line in text.lines() {
        let columns: Vec<&str> = line.split_whitespace().collect();
        let (Some(pid), Some(parent), Some(cpu)) = (
            columns.first().and_then(|pid| pid.parse::<u32>().ok()),
            columns.get(1).and_then(|parent| parent.parse::<u32>().ok()),
            columns.get(2).and_then(|time| cpu_time_of(time)),
        ) else {
            continue;
        };
        let memory = match columns.get(3) {
            None => 0,
            Some(rss) => match rss.parse::<u64>() {
                Ok(kib) => kib.saturating_mul(1024),
                Err(_) => continue,
            },
        };
        processes.insert(
            pid,
            Listed {
                parent,
                cpu,
                memory,
                started: None,
            },
        );
    }
    Listing {
        processes,
        reaped: false,
    }
}

/// The CPU time of `pid` and each of its descendants, by process; none where `pid` isn't listed.
pub fn tree_members_of(listing: &Listing, pid: u32) -> Option<BTreeMap<u32, u64>> {
    if !listing.processes.contains_key(&pid) {
        return None;
    }
    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (&own, listed) in &listing.processes {
        children.entry(listed.parent).or_default().push(own);
    }
    let mut members = BTreeMap::new();
    let mut queue = VecDeque::from([pid]);
    while let Some(next) = queue.pop_front() {
        if members.contains_key(&next) {
            continue;
        }
        members.insert(
            next,
            listing.processes.get(&next).map_or(0, |listed| listed.cpu),
        );
        queue.extend(children.get(&next).into_iter().flatten());
    }
    Some(members)
}

/// The CPU time of `pid` and its descendants; none where `pid` isn't listed.
pub fn tree_cpu_of(listing: &Listing, pid: u32) -> Option<u64> {
    tree_members_of(listing, pid).map(|members| members.values().sum())
}

/// Whether a process tree did work between two readings `ms` apart, as far as a listing shows it. The total of a tree
/// falls when a process in it ends, taking its time with it, so it can't be told by subtracting totals: work is a
/// process that started or ended since, or CPU time rising, process by process, by at least `share` of a core over the
/// time. What a listing can't show is a worker that started, worked and ended between the two readings, where its
/// parent's time doesn't count its children's: that work is caught only by a reading that finds the worker alive, so
/// the readings are often (workflow/busy/busy.ts) and a tree counts until none has shown work for a while.
pub fn worked_between(
    before: &BTreeMap<u32, u64>,
    after: &BTreeMap<u32, u64>,
    ms: u64,
    share: f64,
) -> bool {
    if before.len() != after.len() {
        return true;
    }
    let mut spent = 0_u64;
    for (pid, &cpu) in after {
        let Some(&was) = before.get(pid) else {
            return true;
        };
        spent += cpu.saturating_sub(was);
    }
    spent as f64 >= share * ms as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn members(pairs: &[(u32, u64)]) -> BTreeMap<u32, u64> {
        pairs.iter().copied().collect()
    }

    fn listed(parent: u32, started: Option<u64>) -> Listed {
        Listed {
            parent,
            cpu: 0,
            memory: 0,
            started,
        }
    }

    #[test]
    fn reads_ps_cpu_time() {
        assert_eq!(cpu_time_of("0:01.50"), Some(1_500));
        assert_eq!(cpu_time_of("1:02:03.45"), Some(3_723_450));
        assert_eq!(cpu_time_of("2-01:00:00"), Some(176_400_000));
        assert_eq!(cpu_time_of("00:00:07"), Some(7_000));
        assert_eq!(cpu_time_of("  0:07 "), Some(7_000));
        for text in [
            "soon", "", "1:", ":1", "1-", "a-1:00", "1:2:3:4", "1:02.x", "1.5:00", "-1:00",
        ] {
            assert_eq!(cpu_time_of(text), None, "{text}");
        }
    }

    #[test]
    fn adds_up_a_process_and_everything_it_started() {
        let listing = ps_listing(
            &[
                "  1     0  9:00.00",
                " 10     1  0:01.00",
                " 11    10  0:02.00",
                " 12    11  0:00.50",
                " 13     1  0:09.00",
                "junk",
            ]
            .join("\n"),
        );
        assert_eq!(tree_cpu_of(&listing, 10), Some(3_500));
        assert_eq!(tree_cpu_of(&listing, 12), Some(500));
        assert_eq!(tree_cpu_of(&listing, 99), None);
    }

    #[test]
    fn keeps_each_process_of_a_tree_apart_and_tells_work_from_a_tree_that_only_lost_a_process() {
        let listing = ps_listing(
            &[
                " 10     1  0:01.00",
                " 11    10  0:02.00",
                " 12    11  0:00.50",
                " 13     1  0:09.00",
            ]
            .join("\n"),
        );
        assert_eq!(
            tree_members_of(&listing, 10),
            Some(members(&[(10, 1_000), (11, 2_000), (12, 500)]))
        );
        let before = members(&[(10, 1_000), (11, 2_000)]);
        // The same processes standing still: no work. A little time, short of 5% of a core over 5 seconds: none either.
        assert!(!worked_between(&before, &before.clone(), 5_000, 0.05));
        assert!(!worked_between(
            &before,
            &members(&[(10, 1_200), (11, 2_000)]),
            5_000,
            0.05
        ));
        assert!(worked_between(
            &before,
            &members(&[(10, 1_300), (11, 2_000)]),
            5_000,
            0.05
        ));
        // A worker that began or ended is work, though the tree's total fell: a runner's workers are gone by the next
        // reading.
        assert!(worked_between(
            &before,
            &members(&[(10, 1_000)]),
            5_000,
            0.05
        ));
        assert!(worked_between(
            &before,
            &members(&[(10, 1_000), (12, 0)]),
            5_000,
            0.05
        ));
        // An exited child's time leaving doesn't hide a survivor's: each is taken by itself.
        assert!(worked_between(
            &members(&[(10, 1_000), (11, 9_000)]),
            &members(&[(10, 2_000), (11, 9_000)]),
            2_000,
            0.05
        ));
    }

    #[test]
    fn walks_a_tree_once_though_a_listing_loops_back_on_itself() {
        let looped = ps_listing(&[" 10    11  0:01.00", " 11    10  0:02.00"].join("\n"));
        assert_eq!(
            tree_members_of(&looped, 10),
            Some(members(&[(10, 1_000), (11, 2_000)]))
        );
    }

    #[test]
    fn reads_a_listing_with_its_memory_and_leaves_out_what_is_not_a_process() {
        let listing = ps_listing("  42  1  0:01.00  2048\n  43  1  0:01.00  lots\n 44 1\n");
        assert_eq!(listing.processes.len(), 1);
        assert_eq!(
            listing.processes[&42],
            Listed {
                parent: 1,
                cpu: 1_000,
                memory: 2048 * 1024,
                started: None
            }
        );
        assert!(!listing.reaped);
    }

    #[test]
    fn reads_each_processs_parent_and_walks_a_tree_down_from_its_root() {
        let listing = ps_listing(
            "    1     0 0:00\n  100     1 0:00\n  200   100 0:00\n  201   100 0:00\n  300   200 0:00\n  400     1 0:00\nnot a line\n",
        );
        let parents = parents_of(&listing);
        assert_eq!(
            tree_of(&parents, &[100]),
            BTreeSet::from([100, 200, 201, 300])
        );
        assert_eq!(
            tree_of(&parents, &[200, 400]),
            BTreeSet::from([200, 300, 400])
        );
        assert_eq!(tree_of(&parents, &[]), BTreeSet::new());
    }

    #[test]
    fn tells_a_parent_from_a_later_process_that_took_its_pid_as_windows_gives_one_out_again() {
        // Windows' services name the process that started them, long gone, whose pid the agent's server took since.
        let listing = Listing {
            processes: BTreeMap::from([
                (4, listed(0, None)),
                (516, listed(712, Some(1000))),
                (664, listed(712, Some(1010))),
                (760, listed(664, Some(1020))),
                (6116, listed(900, Some(5000))),
                (3064, listed(6116, Some(5100))),
                (712, listed(3064, Some(5200))),
            ]),
            reaped: false,
        };
        let parents = parents_of(&listing);
        assert_eq!(
            tree_of(&parents, &[6116]),
            BTreeSet::from([6116, 3064, 712])
        );
        assert_eq!(tree_of(&parents, &[664]), BTreeSet::from([664, 760]));
        assert!(!parents.contains_key(&516));
        // One whose start isn't said keeps its parent.
        assert_eq!(parents.get(&4), Some(&0));
    }
}

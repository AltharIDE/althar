//! How many tasks may be at work at once on a machine, by default, from its cores and its memory
//! (packages/runtime/src/kit/machine/atOnce.ts; ADR-032). Each figure is conservative: a task counts 2.5 cores and 3 GB,
//! its lead with its test runs, and 4 GB are left for the system, the person's own apps and Althar itself. The default is
//! the lower of the two, worked out again at each launch; only a number the person sets is kept.

use super::size::Size;

/// The memory a task at work takes, in GB.
const MEMORY_EACH: i64 = 3;
/// The memory left for everything that isn't Althar's work, in GB.
const MEMORY_KEPT: i64 = 4;
/// The most at once, by default or by the person: the active runs Althar is built for (docs/architecture/07).
pub const MOST: i64 = 16;

/// The default and what it came from: the machine's cores, and its memory in whole GB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtOnce {
    pub count: i64,
    pub cores: i64,
    pub memory: i64,
}

/// How many tasks may be at work at once on a machine, unless the person says otherwise.
pub fn at_once_for(size: Size) -> AtOnce {
    let cores = i64::try_from(size.cores).unwrap_or(i64::MAX / 2);
    // In whole GB, the half rounded up, as the machine is sold and as Settings says it, so the reason reads as the sum.
    let memory = i64::try_from((size.memory >> 30) + ((size.memory >> 29) & 1)).unwrap_or(i64::MAX);
    // Two and a half cores each.
    let by_cores = cores * 2 / 5;
    let by_memory = (memory - MEMORY_KEPT).div_euclid(MEMORY_EACH);
    AtOnce {
        count: clamp(by_cores.min(by_memory)),
        cores,
        memory,
    }
}

/// A number of agents, as many as the person may set.
pub fn clamp(count: i64) -> i64 {
    count.clamp(1, MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_lower_of_what_its_cores_and_its_memory_hold() {
        let count = |cores, gb: u64| {
            let size = Size {
                cores,
                memory: gb << 30,
            };
            at_once_for(size).count
        };
        // As packages/runtime/tests/kit/machine/atOnce.test.ts has them.
        assert_eq!(count(8, 8), 1);
        assert_eq!(count(10, 16), 4);
        assert_eq!(count(16, 64), 6);
        assert_eq!(count(2, 4), 1);
        assert_eq!(count(0, 0), 1);
        assert_eq!(count(128, 1024), MOST);
    }

    #[test]
    fn says_its_memory_in_whole_gigabytes() {
        let memory = |bytes| {
            at_once_for(Size {
                cores: 4,
                memory: bytes,
            })
            .memory
        };
        assert_eq!(memory(16_318_252 << 10), 16);
        assert_eq!(memory((15 << 30) + (1 << 29)), 16);
        assert_eq!(memory((15 << 30) + (1 << 29) - 1), 15);
    }
}

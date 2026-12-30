//! How many agents this computer lets start at once while its memory or its CPU is short (`PressureAdmission`,
//! packages/runtime/src/kit/machine/resourcePressure.ts). It paces new work alone: what runs already goes on. A spike changes
//! nothing; contention that lasts takes one place at a time, and critical memory all but one at once. They come back more
//! slowly. The person's own number is never written, and readings that are missing or stale give every place back rather than
//! hold the work up for good.

/// How the system says its memory stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryLevel {
    Normal,
    Warning,
    Critical,
}

/// The time its cores have spent since it started, and how many there are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cores {
    pub busy: f64,
    pub total: f64,
    pub count: u32,
}

/// Memory in use, and all there is, in bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Memory {
    pub used: f64,
    pub total: f64,
}

/// This computer as it stands: no process is read for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressureReading {
    /// When, in milliseconds.
    pub at: i64,
    pub cores: Cores,
    /// None where it can't be read as the system counts it: the level the system says judges it alone.
    pub memory: Option<Memory>,
    pub level: Option<MemoryLevel>,
    /// What waits to run for each core; none on Windows, which doesn't say.
    pub contention: Option<f64>,
}

impl PressureReading {
    /// Whether its numbers can be so.
    fn reads(&self) -> bool {
        let memory = self.memory.is_none_or(|Memory { used, total }| {
            used.is_finite() && total.is_finite() && total > 0.0 && (0.0..=total).contains(&used)
        });
        let contention = self
            .contention
            .is_none_or(|per| per.is_finite() && per >= 0.0);
        let cores = self.cores.busy.is_finite() && self.cores.total.is_finite();
        cores && self.cores.count > 0 && memory && contention
    }
}

/// What lowered how many may work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Short {
    Memory,
    Cpu,
}

/// How long it must be short before a place is taken, in milliseconds.
pub const BACKOFF: i64 = 15_000;
/// How long it must be well before one comes back.
pub const RECOVERY: i64 = 30_000;
/// How long a reading says anything of the next.
pub const STALE: i64 = 30_000;

/// How many may work for now, of the person's number.
#[derive(Debug, Default)]
pub struct Admission {
    limit: Option<i64>,
    /// What last lowered it, until it is back to the person's number.
    short: Option<Short>,
    previous: Option<PressureReading>,
    high_since: Option<i64>,
    low_since: Option<i64>,
}

impl Admission {
    pub fn capacity(&self, configured: i64) -> i64 {
        configured.min(self.limit.unwrap_or(configured)).max(1)
    }

    /// Why fewer than `configured` may work for now; none while all may.
    pub fn why(&self, configured: i64) -> Option<Short> {
        self.short
            .filter(|_| self.capacity(configured) < configured)
    }

    /// Gives every place back, and forgets what was read: whether any had been taken.
    pub fn reset(&mut self) -> bool {
        let lowered = self.limit.is_some();
        *self = Self::default();
        lowered
    }

    /// Takes in a reading while `active` agents work: whether how many may changed.
    pub fn observe(&mut self, reading: PressureReading, configured: i64, active: usize) -> bool {
        let before = self.capacity(configured);
        if !reading.reads() {
            return self.reset();
        }
        let at = reading.at;
        let mut previous = self.previous;
        if let Some(previous) = previous.filter(|previous| at <= previous.at) {
            self.reset();
            // One read again and again must not impose its old limit each time.
            self.previous = Some(previous);
            return before != self.capacity(configured);
        }
        if previous.is_some_and(|previous| {
            at - previous.at > STALE
                || reading.cores.total < previous.cores.total
                || reading.cores.busy < previous.cores.busy
        }) {
            self.reset();
            previous = None;
        }
        self.previous = Some(reading);
        let level = reading.level;
        // Unread, memory in use says nothing: with no level said either, it counts as normal.
        let used = (reading.memory).map_or(0.0, |memory| memory.used / memory.total);
        let critical = level == Some(MemoryLevel::Critical) || (level.is_none() && used >= 0.95);
        let short_of_memory =
            critical || level == Some(MemoryLevel::Warning) || (level.is_none() && used >= 0.9);
        let cpu = previous.map_or(0.0, |previous| {
            let spent = reading.cores.total - previous.cores.total;
            if spent > 0.0 {
                (reading.cores.busy - previous.cores.busy) / spent
            } else {
                0.0
            }
        });
        let contended = (reading.contention).map_or(active > 1, |waiting| waiting >= 1.25);
        let short_of_cpu = cpu >= 0.9 && contended;
        let calm = (reading.contention).map_or(cpu <= 0.7 || active <= 1, |waiting| waiting <= 1.0);
        let well = !short_of_memory && calm && (level == Some(MemoryLevel::Normal) || used <= 0.8);
        if critical {
            self.limit = Some(1);
            self.short = Some(Short::Memory);
            self.high_since = Some(at);
            self.low_since = None;
        } else if short_of_memory || short_of_cpu {
            self.low_since = None;
            let since = *self.high_since.get_or_insert(at);
            if at - since >= BACKOFF {
                self.limit = Some((self.capacity(configured) - 1).max(1));
                self.short = Some(match short_of_memory {
                    true => Short::Memory,
                    false => Short::Cpu,
                });
                self.high_since = Some(at);
            }
        } else {
            self.high_since = None;
            if well && self.limit.is_some() {
                let since = *self.low_since.get_or_insert(at);
                if at - since >= RECOVERY {
                    let next = self.capacity(configured) + 1;
                    self.limit = Some(next).filter(|next| *next < configured);
                    if self.limit.is_none() {
                        self.short = None;
                    }
                    self.low_since = Some(at);
                }
            } else {
                self.low_since = None;
            }
        }
        before != self.capacity(configured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Readings one after another, each a second of the cores' time on.
    #[derive(Default)]
    struct Samples {
        busy: f64,
        total: f64,
    }

    impl Samples {
        fn read(&mut self, at: i64) -> PressureReading {
            self.at(at, 0.2, Some(0.5))
        }

        fn at(&mut self, at: i64, cpu: f64, contention: Option<f64>) -> PressureReading {
            self.total += 1000.0;
            self.busy += 1000.0 * cpu;
            PressureReading {
                at,
                cores: Cores {
                    busy: self.busy,
                    total: self.total,
                    count: 4,
                },
                memory: Some(Memory {
                    used: 50.0,
                    total: 100.0,
                }),
                level: None,
                contention,
            }
        }

        fn level(&mut self, at: i64, level: MemoryLevel) -> PressureReading {
            PressureReading {
                level: Some(level),
                ..self.read(at)
            }
        }

        fn used(&mut self, at: i64, used: f64) -> PressureReading {
            PressureReading {
                memory: Some(Memory { used, total: 100.0 }),
                ..self.read(at)
            }
        }
    }

    #[test]
    fn a_busy_build_nothing_waits_behind_and_a_short_spike_change_nothing() {
        let (mut admission, mut samples) = (Admission::default(), Samples::default());
        for at in [0, BACKOFF, 2 * BACKOFF] {
            admission.observe(samples.at(at, 1.0, Some(1.0)), 4, 1);
        }
        assert_eq!(admission.capacity(4), 4);
        admission.observe(samples.at(3 * BACKOFF, 1.0, Some(3.0)), 4, 3);
        admission.observe(samples.read(3 * BACKOFF + 1), 4, 3);
        assert_eq!(admission.capacity(4), 4);
    }

    #[test]
    fn contention_that_lasts_takes_a_place_at_a_time() {
        let (mut admission, mut samples) = (Admission::default(), Samples::default());
        admission.observe(samples.read(0), 4, 3);
        assert_eq!(admission.why(4), None);
        for at in [1, BACKOFF + 1, 2 * BACKOFF + 1] {
            admission.observe(samples.at(at, 1.0, Some(2.0)), 4, 3);
        }
        assert_eq!(admission.capacity(4), 2);
        assert_eq!(admission.why(4), Some(Short::Cpu));
        assert_eq!(admission.capacity(1), 1);
        assert_eq!(admission.why(2), None);
    }

    #[test]
    fn critical_memory_leaves_one_place_at_once_and_they_come_back_one_by_one() {
        let (mut admission, mut samples) = (Admission::default(), Samples::default());
        assert!(admission.observe(samples.level(0, MemoryLevel::Critical), 4, 3));
        assert_eq!(admission.capacity(4), 1);
        assert_eq!(admission.why(4), Some(Short::Memory));
        admission.observe(samples.read(1), 4, 1);
        for n in 1..=3 {
            admission.observe(samples.read(n * RECOVERY + 1), 4, 1);
            assert_eq!(admission.capacity(4), n + 1);
            assert_eq!(admission.why(4), (n < 3).then_some(Short::Memory));
        }
        assert_eq!(admission.capacity(8), 8);
        assert_eq!(admission.why(8), None);
    }

    #[test]
    fn the_systems_own_level_goes_before_how_much_is_used() {
        let (mut admission, mut samples) = (Admission::default(), Samples::default());
        for at in [0, BACKOFF] {
            let full = PressureReading {
                level: Some(MemoryLevel::Normal),
                ..samples.used(at, 99.0)
            };
            admission.observe(full, 4, 2);
        }
        assert_eq!(admission.capacity(4), 4);
        for at in [BACKOFF + 1, 2 * BACKOFF + 1] {
            admission.observe(samples.level(at, MemoryLevel::Warning), 4, 2);
        }
        assert_eq!(admission.capacity(4), 3);
        assert_eq!(admission.why(4), Some(Short::Memory));
    }

    #[test]
    fn how_much_is_used_judges_where_the_system_says_no_level() {
        let (mut admission, mut samples) = (Admission::default(), Samples::default());
        admission.observe(samples.used(0, 92.0), 4, 2);
        admission.observe(samples.used(BACKOFF, 92.0), 4, 2);
        assert_eq!(admission.capacity(4), 3);
        admission.observe(samples.used(BACKOFF + 1, 97.0), 4, 2);
        assert_eq!(admission.capacity(4), 1);
    }

    #[test]
    fn memory_that_cant_be_read_counts_as_normal() {
        let unread = |reading| PressureReading {
            memory: None,
            ..reading
        };
        let (mut admission, mut samples) = (Admission::default(), Samples::default());
        for at in [0, 1, BACKOFF + 1, 2 * BACKOFF + 1] {
            admission.observe(unread(samples.read(at)), 4, 0);
        }
        assert_eq!((admission.capacity(4), admission.why(4)), (4, None));
        let (mut admission, mut samples) = (Admission::default(), Samples::default());
        assert!(admission.observe(unread(samples.level(0, MemoryLevel::Critical)), 4, 0));
        assert_eq!(admission.capacity(4), 1);
        for at in [1, RECOVERY / 2, RECOVERY + 1] {
            admission.observe(unread(samples.read(at)), 4, 0);
        }
        assert_eq!(admission.capacity(4), 2);
    }

    #[test]
    fn a_full_cpu_counts_beside_another_agent_where_what_waits_isnt_said() {
        for (active, left) in [(1, 4), (3, 3)] {
            let (mut admission, mut samples) = (Admission::default(), Samples::default());
            for at in [0, 1, BACKOFF + 1] {
                admission.observe(samples.at(at, 1.0, None), 4, active);
            }
            assert_eq!(admission.capacity(4), left);
        }
    }

    #[test]
    fn what_no_longer_says_anything_gives_every_place_back() {
        type Then = fn(&mut Admission, &mut Samples, PressureReading);
        let stale: [(&str, Then); 5] = [
            ("repeat", |admission, _, critical| {
                admission.observe(critical, 4, 2);
                admission.observe(critical, 4, 2);
            }),
            ("gap", |admission, samples, _| {
                admission.observe(samples.read(10 + STALE + 1), 4, 2);
            }),
            ("invalid", |admission, samples, _| {
                let odd = PressureReading {
                    memory: Some(Memory {
                        used: f64::NAN,
                        total: 0.0,
                    }),
                    ..samples.read(11)
                };
                admission.observe(odd, 4, 2);
            }),
            ("idle", |admission, _, _| {
                admission.reset();
            }),
            ("counter", |admission, samples, _| {
                let began_again = PressureReading {
                    cores: Cores {
                        busy: 0.0,
                        total: 0.0,
                        count: 4,
                    },
                    ..samples.read(11)
                };
                admission.observe(began_again, 4, 2);
            }),
        ];
        for (why, then) in stale {
            let (mut admission, mut samples) = (Admission::default(), Samples::default());
            let critical = samples.level(10, MemoryLevel::Critical);
            admission.observe(critical, 4, 2);
            assert_eq!(admission.capacity(4), 1);
            then(&mut admission, &mut samples, critical);
            assert_eq!(admission.capacity(4), 4, "{why}");
        }
    }
}

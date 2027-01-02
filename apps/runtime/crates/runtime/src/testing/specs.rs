//! What an end-to-end spec sets of the runtime beside its agents and its services (apps/desktop/src/runtime/runtime.ts,
//! `fake` and `failingUpdate`): an update that can't move the store, how soon a full context is compacted, and a computer
//! as busy at every reading, or short of memory.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::clock::SharedClock;
use althar_kit::machine::pressure::{Cores, Memory, MemoryLevel, PressureReading};
use althar_kit::machine::reading::Reading;
use althar_record::Options;
use althar_record::migrations::{Migration, migrations};
use althar_rt_read::load::{Computer, ThisComputer};
use althar_rt_workflow::busy::ReadsPressure;
use futures_util::future::BoxFuture;

use super::is_faked;

/// What a spec's environment says of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Specs {
    /// The file that names the calls refused (`ALTHAR_REFUSES`).
    pub refuses: Option<PathBuf>,
    /// The update fails (`ALTHAR_FAIL_MIGRATION`).
    fails_migration: bool,
    /// How long a session rests before its agent is asked to compact a full context, in place of the runtime's own time
    /// (`ALTHAR_FAKE_COMPACTION_IDLE_MS`).
    pub compaction_idle: Option<Duration>,
    /// The share of the computer in use at every reading, 0 to 1 (`ALTHAR_FAKE_LOAD`).
    load: Option<f64>,
}

impl Specs {
    /// Them, as the environment says.
    pub fn read(text: &impl Fn(&str) -> Option<String>) -> Self {
        let faked = is_faked(text);
        let number = |name| text(name)?.parse::<f64>().ok();
        let idle = number("ALTHAR_FAKE_COMPACTION_IDLE_MS").filter(|ms| *ms > 0.0 && faked);
        Self {
            refuses: text("ALTHAR_REFUSES").map(PathBuf::from),
            fails_migration: text("ALTHAR_FAIL_MIGRATION").as_deref() == Some("1"),
            compaction_idle: idle.map(|ms| Duration::from_secs_f64(ms / 1000.0)),
            load: number("ALTHAR_FAKE_LOAD").filter(|_| faked),
        }
    }

    /// The store's options; for an update that can't move it, with a migration after every real one that always fails, so it
    /// is never recorded.
    pub fn store(&self, options: Options) -> Options {
        if !self.fails_migration {
            return options;
        }
        let fails = Migration::new(
            9999,
            "fails_on_purpose",
            ["INSERT INTO no_such_table VALUES (1)"],
        );
        let own = migrations().iter().cloned();
        options.migrations(own.chain([fails]).collect())
    }

    /// The computer the load meter reads.
    pub fn computer(&self) -> Arc<dyn Computer> {
        match self.load {
            Some(share) => Arc::new(Steady(share)),
            None => Arc::new(ThisComputer),
        }
    }
}

/// A computer whose processor and memory are always as busy, this share of them (`steady`).
struct Steady(f64);

const GB: f64 = (1_u64 << 30) as f64;

impl Computer for Steady {
    fn read(&self, at: i64, _: bool) -> BoxFuture<'static, Option<Reading>> {
        let share = self.0;
        let reading = Reading {
            at,
            // Readings that move on, as a computer's do.
            cores: Cores {
                busy: at as f64 * share,
                total: at as f64,
                count: 1,
            },
            memory: Memory {
                used: share * 16.0 * GB,
                total: 16.0 * GB,
            },
            swap: None,
            level: None,
            listing: None,
        };
        Box::pin(async move { Some(reading) })
    }

    fn marks(&self, _: Vec<u32>) -> BoxFuture<'static, BTreeMap<u32, String>> {
        Box::pin(async { BTreeMap::new() })
    }
}

/// What names the pressure a test's computer is under.
pub const PRESSURE: &str = "ALTHAR_FAKE_PRESSURE";

/// The pressure a test names, by its `clock`, read as this computer's own would be: `memory`, critical, so one agent
/// works at a time at once; `cpu`, every core busy with work waiting for them, so the number comes down a place every little
/// while. Without one, none is read: the machine running the tests is never theirs.
pub fn pressure_in(named: Option<&str>, clock: SharedClock) -> Option<ReadsPressure> {
    let (busy, level, contention) = match named? {
        "memory" => (1.0, MemoryLevel::Critical, 0.5),
        "cpu" => (4.0, MemoryLevel::Normal, 2.0),
        _ => return None,
    };
    Some(Arc::new(move || {
        let at = clock.now_millis();
        let reading = PressureReading {
            at,
            // CPU time spent, and of it, busy.
            cores: Cores {
                busy: at as f64 * busy,
                total: at as f64 * 4.0,
                count: 4,
            },
            memory: Some(Memory {
                used: 50.0,
                total: 100.0,
            }),
            level: Some(level),
            contention: Some(contention),
        };
        Box::pin(async move { Some(reading) })
    }))
}

#[cfg(test)]
mod tests {
    use althar_kit::clock::SystemClock;

    use super::*;

    fn read(set: &[(&str, &str)]) -> Specs {
        Specs::read(&|name| {
            let found = set.iter().find(|(one, _)| *one == name);
            found.map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn reads_what_a_spec_sets_and_the_fakes_alone_with_fakes() {
        let set = [
            ("ALTHAR_FAKE_AGENTS", "1"),
            ("ALTHAR_FAIL_MIGRATION", "1"),
            ("ALTHAR_FAKE_COMPACTION_IDLE_MS", "250"),
            ("ALTHAR_FAKE_LOAD", "0.5"),
        ];
        let all = read(&set);
        assert!(all.fails_migration);
        assert_eq!(all.compaction_idle, Some(Duration::from_millis(250)));
        assert_eq!(all.load, Some(0.5));
        let real = read(&set[1..]);
        assert!(real.fails_migration);
        assert_eq!((real.compaction_idle, real.load), (None, None));
        assert_eq!(read(&[]), Specs::default());
    }

    #[tokio::test]
    async fn reads_a_computer_as_the_spec_says_it_is() {
        let of = |named| pressure_in(named, SystemClock::shared());
        let pressed = |named| of(Some(named)).map(|read| read());
        let memory = pressed("memory").unwrap().await.unwrap();
        assert_eq!(memory.level, Some(MemoryLevel::Critical));
        assert_eq!(memory.cores.busy / memory.cores.total, 0.25);
        let cpu = pressed("cpu").unwrap().await.unwrap();
        assert_eq!(cpu.cores.busy, cpu.cores.total);
        assert!(of(Some("disk")).is_none() && of(None).is_none());
        let steady = Steady(0.25).read(1_000, false).await.unwrap();
        assert_eq!(steady.memory.used / steady.memory.total, 0.25);
    }
}

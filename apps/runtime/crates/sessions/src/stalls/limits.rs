//! How long the stall watch waits, and how it reads the CPU an agent uses.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::machine::reader::list_processes;
use althar_kit::machine::tree::tree_cpu_of;
use futures_util::future::BoxFuture;

use super::watch::StallLimits;

/// The CPU time each of these processes and everything it started have used, in milliseconds; none of one that is gone, or
/// can't be told.
pub type CpuOf = Arc<dyn Fn(Vec<u32>) -> BoxFuture<'static, HashMap<u32, u64>> + Send + Sync>;

/// How the watch looks, and what it holds a turn to.
#[derive(Clone)]
pub struct StallOptions {
    /// How often it looks.
    pub every: Duration,
    pub quiet: Duration,
    pub quiet_in_tool: Duration,
    pub cancel_grace: Duration,
    /// A minute past `every`, where it says none.
    pub asleep_after: Option<Duration>,
    pub work: Duration,
    pub turns: u32,
    pub cpu_of: CpuOf,
}

impl Default for StallOptions {
    fn default() -> Self {
        let minutes = |count: u64| Duration::from_secs(count * 60);
        Self {
            every: Duration::from_secs(30),
            quiet: minutes(10),
            quiet_in_tool: minutes(20),
            cancel_grace: minutes(1),
            asleep_after: None,
            work: minutes(6 * 60),
            turns: 40,
            cpu_of: Arc::new(|pids| Box::pin(tree_cpus(pids))),
        }
    }
}

impl StallOptions {
    pub(super) fn limits(&self) -> StallLimits {
        let millis = |span: Duration| i64::try_from(span.as_millis()).unwrap_or(i64::MAX);
        let asleep_after = (self.asleep_after)
            .unwrap_or_else(|| self.every.saturating_add(Duration::from_secs(60)));
        StallLimits {
            quiet: millis(self.quiet),
            quiet_in_tool: millis(self.quiet_in_tool),
            cancel_grace: millis(self.cancel_grace),
            asleep_after: millis(asleep_after),
            work: millis(self.work),
            turns: self.turns,
            busy_share: 0.05,
        }
    }
}

/// The CPU time of each of `pids` and everything it started, from one listing, however many there are, read off the threads
/// that answer (`treeCpus`).
pub async fn tree_cpus(pids: Vec<u32>) -> HashMap<u32, u64> {
    if pids.is_empty() {
        return HashMap::new();
    }
    let read = tokio::task::spawn_blocking(move || {
        let listing = list_processes()?;
        let used = pids.into_iter();
        Some(
            used.filter_map(|pid| Some((pid, tree_cpu_of(&listing, pid)?)))
                .collect(),
        )
    });
    read.await.ok().flatten().unwrap_or_default()
}

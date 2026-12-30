//! What agents left running, read for the CPU it uses, and how hard this computer works (`sample` and the pressure loop,
//! packages/runtime/src/workflow/busy/busy.ts). A server that sits idle takes no place, however long it runs; one just started,
//! or whose CPU can't be read, counts until it has been quiet for a while.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, First, Scope};
use althar_kit::machine::pressure::PressureReading;
use althar_kit::machine::reader::list_processes;
use althar_kit::machine::tree::{tree_members_of, worked_between};
use althar_rt_read::standing::line::configured;
use althar_rt_read::standing::line::queue;
use althar_rt_store::{Lane, ReadError};
use futures_util::future::BoxFuture;

use super::Inner;
use super::agents::OnTask;
use super::mind::Sampled;

/// How often it is read.
const SAMPLED: Duration = Duration::from_secs(2);
/// How long what was left running must be quiet to take no place, in milliseconds.
const QUIET: i64 = 30_000;
/// How much of a core, of the time between two readings, it must use to count as at work.
const WORKING_SHARE: f64 = 0.05;
/// How often this computer is asked how hard it works, while anything works or waits.
const PRESSED: Duration = Duration::from_secs(5);

/// How this computer says how hard it works; none where it can't be read, and every place is given back.
pub type ReadsPressure = Arc<dyn Fn() -> BoxFuture<'static, Option<PressureReading>> + Send + Sync>;

impl Inner {
    pub(super) fn samples(self: &Arc<Self>, background: &Background, scope: &Scope) {
        let (inner, clock) = (self.clone(), background.clock().clone());
        background.every("Busy.sample", scope, SAMPLED, First::Now, move || {
            let (inner, clock) = (inner.clone(), clock.clone());
            async move { inner.sample(clock.now_millis()).await }
        });
        let Some(pressure) = self.pressure.clone() else {
            return;
        };
        let inner = self.clone();
        background.run("Busy.pressure", scope, move |looping| async move {
            let pressed = inner.mind.pressed.clone();
            loop {
                let rests = looping
                    .round(async {
                        Ok::<_, std::convert::Infallible>(inner.measures(&pressure).await)
                    })
                    .await;
                let Ok(rests) = rests;
                if rests && looping.take(&pressed).await.is_err() {
                    return;
                }
                if !rests {
                    // A wake is only for one that rests: this one asks again anyway.
                    looping.rest(PRESSED).await;
                }
            }
        });
    }

    /// Reads the CPU of what sessions left running, and keeps whether each is at work. A flip looks at the queue again.
    async fn sample(&self, now: i64) {
        let on_tasks = self.mind.agents().on_tasks().into_iter();
        let left: Vec<(String, Option<u32>)> = on_tasks
            .filter(OnTask::has_left)
            .map(|on| (on.session.thread_id, on.pid))
            .collect();
        {
            let threads = &mut self.mind.kept().sampled;
            threads.retain(|thread, _| left.iter().any(|(on, _)| on == thread));
        }
        if left.is_empty() {
            return;
        }
        // Every process of the computer, listed off the threads that answer.
        let listed = tokio::task::spawn_blocking(list_processes).await;
        let listed = listed.ok().flatten();
        let mut flipped = false;
        let mut kept = self.mind.kept();
        for (thread_id, pid) in left {
            let tree = listed.as_ref().zip(pid);
            let tree = tree.and_then(|(listed, pid)| tree_members_of(listed, pid));
            let read = sampled(kept.sampled.get(&thread_id), pid, tree, now);
            let before = kept.sampled.insert(thread_id, read.clone());
            flipped |= before.is_some_and(|before| before.works != read.works);
        }
        drop(kept);
        if flipped {
            self.mind.wake();
        }
    }

    /// Asks this computer how hard it works, and lets fewer agents start while it is short: whether there is nothing to ask
    /// for, with no agent at work and nothing waiting.
    async fn measures(&self, pressure: &ReadsPressure) -> bool {
        let on_tasks = self.mind.agents().on_tasks();
        let active = (on_tasks.iter())
            .filter(|on| on.session.in_turn || on.has_left())
            .count();
        let (minding, machine) = (self.minding.clone(), self.machine);
        let read = self.reads.run(Lane::Background, move |connection| {
            let waits = !queue::waiters(connection, minding.now(), None)?.is_empty();
            Ok::<_, ReadError>((configured(connection, machine)?, waits))
        });
        let (rests, reading) = match read.await {
            Ok((_, false)) if active == 0 => (true, None),
            Ok((configured, _)) => (false, pressure().await.map(|reading| (reading, configured))),
            Err(error) => {
                tracing::debug!(error = %error, "Could not read how many agents may work");
                (false, None)
            }
        };
        let changed = {
            let admission = &mut self.mind.kept().admission;
            match reading {
                Some((reading, configured)) => admission.observe(reading, configured, active),
                None => admission.reset(),
            }
        };
        if changed {
            self.mind.wake();
        }
        rests
    }
}

/// A reading of what a thread left running, after the one before.
fn sampled(
    before: Option<&Sampled>,
    pid: Option<u32>,
    tree: Option<std::collections::BTreeMap<u32, u64>>,
    now: i64,
) -> Sampled {
    // A first reading, or one that can't be compared, says nothing: it counts.
    let comparable = before.filter(|before| before.pid == pid);
    let busy_at = match (comparable.map(|before| (before, &before.tree)), &tree) {
        (Some((before, Some(was))), Some(tree))
            if !worked_between(was, tree, (now - before.at).max(0) as u64, WORKING_SHARE) =>
        {
            before.busy_at
        }
        _ => now,
    };
    Sampled {
        pid,
        at: now,
        tree,
        busy_at,
        works: busy_at == now || now - busy_at < QUIET,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn tree(cpu: u64) -> Option<BTreeMap<u32, u64>> {
        Some(BTreeMap::from([(7, cpu)]))
    }

    #[test]
    fn it_counts_until_it_has_been_quiet_and_again_as_it_works() {
        let first = sampled(None, Some(7), tree(100), 0);
        assert!(first.works);
        let quiet = sampled(Some(&first), Some(7), tree(110), 2_000);
        assert!(quiet.works, "quiet for a moment only");
        let rests = sampled(Some(&quiet), Some(7), tree(120), QUIET);
        assert!(!rests.works);
        let again = sampled(Some(&rests), Some(7), tree(420), QUIET + 2_000);
        assert!(again.works);
    }

    #[test]
    fn one_that_cant_be_compared_counts() {
        let first = sampled(None, Some(7), tree(100), 0);
        for (pid, now) in [(Some(8), tree(100)), (Some(7), None), (None, None)] {
            assert!(sampled(Some(&first), pid, now, QUIET * 2).works);
        }
    }
}

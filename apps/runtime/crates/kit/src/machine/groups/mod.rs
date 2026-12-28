//! How Althar reaches every process something it started started in turn, to see whether any still runs and to stop
//! them all (provider-adapters/src/processes/processTrees.ts; docs/architecture/02, Process tree).
//!
//! On macOS and Linux the command runs in a session of its own, so it leads a process group, which a signal reaches as
//! a whole, even after the command itself has exited. On Windows it runs in a Job Object that holds everything it
//! starts from its first instruction, however its processes come and go, and kills it all once nothing holds the job:
//! the `Tree` holds it, so the tree goes when Althar stops it or when Althar itself goes. The C# keeper the TypeScript
//! builds at first use did this; here it is done directly. The command gets a console of its own whose window is never
//! shown, which the console programs it starts share whether or not they ask to be hidden: with no console, as under
//! `CREATE_NO_WINDOW`, each would open a window of its own (keeper.ts).
//!
//! A tree outlives the process it was started as on every platform: a Unix group lives until it is stopped, and a
//! Windows job until Althar stops it or lets it go. (The TypeScript's keeper let its job go as the command exited.)
//!
//! Stopping is staged (`stop_tree`): TERM to the group where the platform can ask, a grace period, then KILL, and
//! whether anything outlived that. Windows can't ask from outside: there the grace period is the time the process has
//! to stop after being asked in its own protocol.

use std::io;
use std::process::{Child, Command};
use std::time::Duration;

use tokio::time::Instant;

use super::reader;

#[cfg(target_os = "linux")]
pub mod cgroups;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as platform;
#[cfg(unix)]
pub use unix::hand_over;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

/// Whether this platform can ask a tree to stop before killing it; Windows can't.
pub const ASKS: bool = cfg!(unix);

/// What a tree is sent. On Windows only a kill can be sent from outside, so either kills it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeSignal {
    /// Asked to stop (SIGTERM).
    Term,
    /// Killed (SIGKILL).
    Kill,
}

/// The last signal a stop sent a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopSignal {
    /// Nothing: it was gone already, or went in its grace period where it couldn't be asked.
    None,
    Term,
    Kill,
}

impl StopSignal {
    /// As the TypeScript says it: `none`, `SIGTERM` or `SIGKILL`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Term => "SIGTERM",
            Self::Kill => "SIGKILL",
        }
    }
}

/// How stopping went: the last signal sent to the tree, and whether anything outlived it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopReport {
    pub signal: StopSignal,
    pub survivors: bool,
}

/// What a staged stop needs of a tree: whether it can be asked to stop, whether anything of it runs, and a signal sent
/// to all of it. A `Tree`, or a test's own.
pub trait Reach {
    /// Whether it can be asked to stop before it is killed.
    fn asks(&self) -> bool;
    /// Whether anything of it still runs.
    fn alive(&self) -> bool;
    /// Sends all of it a signal; one already gone is fine.
    fn signal(&self, signal: TreeSignal);
}

/// How often a stop looks whether the tree has gone.
const LOOK_EVERY: Duration = Duration::from_millis(25);

/// How long a killed tree is given to go before what is left is said to have outlived it.
const KILLED: Duration = Duration::from_secs(2);

/// Stops a tree: asks it to stop where the platform can (TERM), waits up to `grace`, then kills it, and says whether
/// anything outlived that. Where it can't ask, as on Windows, the grace period is the time the process has to stop
/// after being asked in its own protocol, and a tree that went in it was sent nothing. A tree already gone is left
/// alone. The waits are in real time: they are about the computer's processes.
pub async fn stop_tree<R: Reach + ?Sized>(tree: &R, grace: Duration) -> StopReport {
    if !tree.alive() {
        return StopReport {
            signal: StopSignal::None,
            survivors: false,
        };
    }
    let asks = tree.asks();
    if asks {
        tree.signal(TreeSignal::Term);
    }
    if gone_within(tree, grace).await {
        let signal = if asks {
            StopSignal::Term
        } else {
            StopSignal::None
        };
        return StopReport {
            signal,
            survivors: false,
        };
    }
    tree.signal(TreeSignal::Kill);
    StopReport {
        signal: StopSignal::Kill,
        survivors: !gone_within(tree, KILLED).await,
    }
}

/// Waits for the tree to empty, up to `limit`; whether it has.
async fn gone_within<R: Reach + ?Sized>(tree: &R, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    while tree.alive() && Instant::now() < until {
        tokio::time::sleep(LOOK_EVERY).await;
    }
    !tree.alive()
}

/// How a tree's command runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeOptions {
    /// Agents' work, below what the person waits on, so the window and every other app answer while agents build and
    /// test: niceness 10 on Unix (and the background policy on a Mac), below normal priority on Windows, and there in
    /// the job its worker's commands share, weighed below the person's work.
    pub background: bool,
    /// The worker whose commands share one scheduling job on Windows: letters, digits, `-` and `_`, up to 128 of them;
    /// any other, or none, is `anonymous`'s.
    pub owner: Option<String>,
    /// The Linux group its processes join before the command runs (`cgroups`); where it won't take them, they run as
    /// they would have.
    pub cgroup: Option<std::path::PathBuf>,
}

/// A tree of processes Althar owns: the process it started and everything that started in turn. Let go without being
/// stopped, a Unix group runs on, while a Windows job kills what is left in it: stop it first (`stop`) where it should
/// end the same way everywhere.
pub struct Tree {
    pid: u32,
    reach: platform::Reach,
}

impl Tree {
    /// Starts `command` so its whole tree is reached, and gives it with its tree. On Unix it runs in a session of its
    /// own; on Windows in a job of its own, which it is put in before it runs, with a hidden console of its own (its
    /// creation flags are this function's to set). The child is the caller's to wait for; a leader that has exited but
    /// isn't reaped yet no longer counts as running, where the system says (Linux, macOS). The start blocks this thread until the child has started:
    /// call it on a spawner's thread, never one that answers the person.
    pub fn spawn(command: &mut Command, options: &TreeOptions) -> io::Result<(Child, Self)> {
        let (child, reach) = platform::spawn(command, options)?;
        let tree = Self {
            pid: child.id(),
            reach,
        };
        Ok((child, tree))
    }

    /// The tree a process an earlier launch recorded leads, once its record has been checked against what the system
    /// says of it (`reader::started_at`): on Unix its group; on Windows the process alone, since the job that held its
    /// tree went with the launch that held it.
    pub fn recorded(pid: u32) -> Self {
        Self {
            pid,
            reach: platform::Reach::recorded(pid),
        }
    }

    /// The pid of the process it was started as.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// When the system says the process it was started as started, as the TypeScript writes it; none where it can't
    /// say, as for one that has gone.
    pub fn started_at(&self) -> Option<String> {
        reader::started_at(self.pid)
    }

    /// Stops the tree in stages (`stop_tree`).
    pub async fn stop(&self, grace: Duration) -> StopReport {
        stop_tree(self, grace).await
    }
}

impl Reach for Tree {
    fn asks(&self) -> bool {
        ASKS
    }

    fn alive(&self) -> bool {
        self.reach.alive(self.pid)
    }

    fn signal(&self, signal: TreeSignal) {
        self.reach.signal(self.pid, signal);
    }
}

/// An owner as the Windows job takes it in its name, or `anonymous`.
#[cfg_attr(not(windows), allow(dead_code))]
fn owner_of(options: &TreeOptions) -> &str {
    options
        .owner
        .as_deref()
        .filter(|owner| {
            (1..=128).contains(&owner.len())
                && owner
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
        .unwrap_or("anonymous")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A tree of a test's own: its processes, the signals it was sent, and whether a kill takes it.
    struct Fake {
        asks: bool,
        running: Mutex<bool>,
        sent: Mutex<Vec<TreeSignal>>,
        stubborn: bool,
        /// It goes once asked, as a provider asked in its own protocol does.
        goes_when_asked: bool,
    }

    impl Fake {
        fn new(asks: bool, running: bool) -> Self {
            Self {
                asks,
                running: Mutex::new(running),
                sent: Mutex::new(Vec::new()),
                stubborn: false,
                goes_when_asked: false,
            }
        }

        fn sent(&self) -> Vec<TreeSignal> {
            self.sent.lock().unwrap().clone()
        }
    }

    impl Reach for Fake {
        fn asks(&self) -> bool {
            self.asks
        }

        fn alive(&self) -> bool {
            *self.running.lock().unwrap()
        }

        fn signal(&self, signal: TreeSignal) {
            self.sent.lock().unwrap().push(signal);
            let goes = match signal {
                TreeSignal::Term => self.goes_when_asked,
                TreeSignal::Kill => !self.stubborn,
            };
            if goes {
                *self.running.lock().unwrap() = false;
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn kills_a_tree_that_cannot_be_asked_once_its_grace_is_up() {
        let tree = Fake::new(false, true);
        let report = stop_tree(&tree, Duration::from_millis(50)).await;
        assert_eq!(
            report,
            StopReport {
                signal: StopSignal::Kill,
                survivors: false
            }
        );
        assert_eq!(tree.sent(), [TreeSignal::Kill]);
    }

    #[tokio::test(start_paused = true)]
    async fn sends_nothing_to_a_tree_that_stops_in_its_grace_after_the_provider_was_asked() {
        let tree = std::sync::Arc::new(Fake::new(false, true));
        let stopping = tree.clone();
        let stopped = async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            *stopping.running.lock().unwrap() = false;
        };
        let (report, ()) = tokio::join!(stop_tree(&*tree, Duration::from_secs(2)), stopped);
        assert_eq!(
            report,
            StopReport {
                signal: StopSignal::None,
                survivors: false
            }
        );
        assert!(tree.sent().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn leaves_a_tree_already_gone_alone() {
        let tree = Fake::new(true, false);
        assert_eq!(
            stop_tree(&tree, Duration::from_millis(50)).await,
            StopReport {
                signal: StopSignal::None,
                survivors: false
            }
        );
        assert!(tree.sent().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn says_what_outlived_the_kill() {
        let tree = Fake {
            stubborn: true,
            ..Fake::new(false, true)
        };
        assert_eq!(
            stop_tree(&tree, Duration::from_millis(50)).await,
            StopReport {
                signal: StopSignal::Kill,
                survivors: true
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn asks_where_it_can_and_kills_only_what_did_not_go() {
        let asked = Fake {
            goes_when_asked: true,
            ..Fake::new(true, true)
        };
        assert_eq!(
            stop_tree(&asked, Duration::from_millis(50)).await,
            StopReport {
                signal: StopSignal::Term,
                survivors: false
            }
        );
        assert_eq!(asked.sent(), [TreeSignal::Term]);
        let deaf = Fake::new(true, true);
        assert_eq!(
            stop_tree(&deaf, Duration::from_millis(50)).await,
            StopReport {
                signal: StopSignal::Kill,
                survivors: false
            }
        );
        assert_eq!(deaf.sent(), [TreeSignal::Term, TreeSignal::Kill]);
    }

    #[test]
    fn says_its_last_signal_as_the_typescript_does() {
        assert_eq!(StopSignal::None.as_str(), "none");
        assert_eq!(StopSignal::Term.as_str(), "SIGTERM");
        assert_eq!(StopSignal::Kill.as_str(), "SIGKILL");
        assert_eq!(ASKS, !cfg!(windows));
    }

    #[test]
    fn names_a_workers_job_only_by_a_safe_owner() {
        let of = |owner: Option<&str>| {
            owner_of(&TreeOptions {
                background: true,
                owner: owner.map(str::to_owned),
                ..TreeOptions::default()
            })
            .to_owned()
        };
        assert_eq!(of(Some("worker-1")), "worker-1");
        assert_eq!(of(Some("../escape")), "anonymous");
        assert_eq!(of(Some("")), "anonymous");
        assert_eq!(of(Some(&"a".repeat(129))), "anonymous");
        assert_eq!(of(None), "anonymous");
    }
}

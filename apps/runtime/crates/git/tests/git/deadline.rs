//! A git read ends at its deadline without waiting for the runner to say the command closed
//! (packages/runtime/tests/kit/git/gitDeadline.test.ts), and leaving one stops it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_git::{Git, GitFailed, Parts};
use althar_kit::clock::SteppedClock;
use althar_kit::machine::spawner::{Command, Ended, Spawner, Started};
use tokio::sync::oneshot;

use crate::support::{folder, parts};

/// A root exited, but an inherited output pipe still has no end: nothing is ever said of the command.
#[derive(Default)]
struct NeverEnds {
    stopped: Arc<AtomicUsize>,
    held: Mutex<Vec<oneshot::Sender<Ended>>>,
}

impl Spawner for NeverEnds {
    fn start(&self, _: Command) -> Started {
        let (tell, ended) = oneshot::channel();
        self.held.lock().expect("held").push(tell);
        let stopped = self.stopped.clone();
        Started::new(ended, move || {
            stopped.fetch_add(1, Ordering::SeqCst);
        })
    }
}

#[tokio::test]
async fn ends_a_git_read_at_its_deadline_without_waiting_for_the_runner() {
    let at = folder();
    let runner = Arc::new(NeverEnds::default());
    let clock = SteppedClock::new();
    let althar = Git::new(Parts {
        spawner: runner.clone(),
        clock: clock.shared(),
        ..parts()
    });
    let read = althar.git_within(Duration::from_secs(1), &at, ["status"]);
    let advance = async {
        while clock.sleeping() == 0 {
            tokio::task::yield_now().await;
        }
        clock.advance(Duration::from_millis(1_001)).await;
    };
    let (read, ()) = tokio::join!(read, advance);
    let failed: GitFailed = read.expect_err("no answer");
    assert_eq!(failed.timed_out, Some(Duration::from_secs(1)));
    assert_eq!(failed.args, ["status"]);
    assert_eq!((&failed.signal, failed.code), (&None, None));
    assert_eq!(failed.to_string(), "git status: no answer in 1 s");
    assert!(runner.stopped.load(Ordering::SeqCst) >= 1);
}

#[tokio::test]
async fn stops_a_git_read_whoever_waited_on_it_left() {
    let at = folder();
    let runner = Arc::new(NeverEnds::default());
    let althar = Git::new(Parts {
        spawner: runner.clone(),
        ..parts()
    });
    let left = tokio::time::timeout(Duration::from_millis(10), althar.git(&at, ["status"])).await;
    assert!(left.is_err());
    assert_eq!(runner.stopped.load(Ordering::SeqCst), 1);
}

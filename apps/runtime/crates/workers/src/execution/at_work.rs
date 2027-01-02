//! What works in a task's folder on its worker, as whoever started it holds it: it keeps the folder open there, a move stops it, and
//! let go of, it is stopped before the folder may close.

use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

use bytes::{Buf, Bytes};
use tokio::io::{AsyncRead, ReadBuf};
use tokio_util::sync::CancellationToken;

use super::Execution;
use super::holds::{Hold, Running, Using};
use crate::runs::commands::Managed;
use crate::runs::process::Process;

/// What stops as it is let go of.
enum Stopping {
    Managed(Managed),
    /// The run's own agent, on an older worker: its folder closes with it.
    Run(Process, Arc<Hold>),
}

struct AtWork {
    stops: Stopping,
    says: Option<Says>,
    running: Option<Running>,
    using: Option<Using>,
}

/// Something at work in a task's folder on its worker. Let go of, it is stopped, and the folder may close once it has.
pub struct Held {
    own: Execution,
    at_work: Option<AtWork>,
}

impl Held {
    pub(super) fn command(
        own: &Execution,
        managed: Managed,
        running: Running,
        using: Option<Using>,
        says: Option<Says>,
    ) -> Self {
        let stops = Stopping::Managed(managed);
        Self::of(
            own,
            AtWork {
                stops,
                says,
                running: Some(running),
                using,
            },
        )
    }

    pub(super) fn run(own: &Execution, hold: Arc<Hold>) -> Self {
        let stops = Stopping::Run(hold.process.clone(), hold);
        Self::of(
            own,
            AtWork {
                stops,
                says: None,
                running: None,
                using: None,
            },
        )
    }

    fn of(own: &Execution, at_work: AtWork) -> Self {
        Self {
            own: own.clone(),
            at_work: Some(at_work),
        }
    }

    /// Stops it, and lets the folder go where nothing else uses it: over once its worker says it stopped, whether or not this is waited
    /// for.
    pub async fn close(mut self) {
        self.stops().cancelled().await;
    }

    fn stops(&mut self) -> CancellationToken {
        let over = CancellationToken::new();
        let Some(at_work) = self.at_work.take() else {
            over.cancel();
            return over;
        };
        let (own, done) = (self.own.clone(), over.clone().drop_guard());
        self.own
            .background()
            .fork("Workers.stop", &self.own.0.scope, async move {
                let _done = done;
                let AtWork {
                    stops,
                    says,
                    running,
                    using,
                } = at_work;
                drop(running);
                // How it ended is its worker's to say: one it can't confirm stopped is let go of all the same.
                match &stops {
                    Stopping::Managed(managed) => drop(managed.stop().await),
                    Stopping::Run(process, hold) => {
                        drop(process.stop().await);
                        own.ends(hold).cancelled().await;
                    }
                }
                if let Some(says) = says {
                    says.ends(Err("It was let go of.".to_owned()));
                }
                drop(using);
            });
        over
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.stops();
    }
}

/// What an agent on a worker says, kept until the workspace reads it, up to a limit: over it, what it says is cut and it is stopped.
#[derive(Clone)]
pub(super) struct Says(Arc<Kept>);

struct Kept {
    most: usize,
    unread: Mutex<Unread>,
    /// It said more than may wait.
    over: CancellationToken,
}

#[derive(Default)]
struct Unread {
    bytes: VecDeque<Bytes>,
    size: usize,
    ended: Option<Result<(), String>>,
    wakes: Option<Waker>,
}

impl Says {
    pub fn new(most: usize) -> Self {
        Self(Arc::new(Kept {
            most,
            unread: Mutex::default(),
            over: CancellationToken::new(),
        }))
    }

    fn unread(&self) -> MutexGuard<'_, Unread> {
        self.0.unread.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn hears(&self, bytes: &[u8]) {
        let is_over = {
            let mut unread = self.unread();
            if unread.ended.is_some() {
                return;
            }
            let is_over = unread.size + bytes.len() > self.0.most;
            if !is_over {
                unread.size += bytes.len();
                unread.bytes.push_back(Bytes::copy_from_slice(bytes));
                if let Some(wakes) = unread.wakes.take() {
                    wakes.wake();
                }
            }
            is_over
        };
        if is_over {
            self.cuts("The worker helper exceeded its output buffer.");
            self.0.over.cancel();
        }
    }

    /// Said more than may wait: over once it has.
    pub fn over(&self) -> &CancellationToken {
        &self.0.over
    }

    /// It says nothing more: what waits is still read where it ended well, and else let go.
    pub fn ends(&self, how: Result<(), String>) {
        let mut unread = self.unread();
        if unread.ended.is_some() {
            return;
        }
        if how.is_err() {
            unread.bytes.clear();
        }
        unread.ended = Some(how);
        if let Some(wakes) = unread.wakes.take() {
            wakes.wake();
        }
    }

    fn cuts(&self, why: &str) {
        self.ends(Err(why.to_owned()));
    }
}

/// The workspace's end of it.
impl AsyncRead for Says {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let mut unread = self.unread();
        if let Some(mut first) = unread.bytes.pop_front() {
            let count = first.len().min(into.remaining());
            into.put_slice(&first[..count]);
            first.advance(count);
            unread.size -= count;
            if !first.is_empty() {
                unread.bytes.push_front(first);
            }
            return Poll::Ready(Ok(()));
        }
        match &unread.ended {
            Some(Ok(())) => Poll::Ready(Ok(())),
            Some(Err(why)) => Poll::Ready(Err(io::Error::other(why.clone()))),
            None => {
                unread.wakes = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncReadExt;

    use super::Says;

    #[tokio::test]
    async fn what_waits_is_read_as_it_was_said_and_ends_with_it() {
        let says = Says::new(8);
        let mut reads = says.clone();
        says.hears(b"one");
        says.hears(b"two");
        says.ends(Ok(()));
        let mut read = String::new();
        reads.read_to_string(&mut read).await.unwrap();
        assert_eq!(read, "onetwo");
    }

    #[tokio::test]
    async fn one_that_says_more_than_may_wait_is_cut() {
        let says = Says::new(8);
        let mut reads = says.clone();
        says.hears(b"12345678");
        let mut read = [0; 4];
        reads.read_exact(&mut read).await.unwrap();
        // Read, it has room again.
        says.hears(b"9012");
        assert!(!says.over().is_cancelled());
        says.hears(b"3");
        assert!(says.over().is_cancelled());
        let why = reads.read_exact(&mut read).await.unwrap_err();
        assert_eq!(
            why.to_string(),
            "The worker helper exceeded its output buffer."
        );
    }
}

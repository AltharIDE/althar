//! A scope work runs in (Effect's `Scope`, as the runtime forks into it): a launch's, a connection's, a session's, a
//! turn's. Closing it interrupts what was started in it, and its children's, and waits until all of it has ended.

use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

/// Where work runs, until the scope closes.
pub struct Scope {
    pub(crate) token: CancellationToken,
    pub(crate) tracker: TaskTracker,
    /// Its children's work, waited for as its own is, for as long as any of it may still run.
    children: Mutex<Vec<(CancellationToken, TaskTracker)>>,
}

impl Default for Scope {
    fn default() -> Self {
        Self::new()
    }
}

impl Scope {
    /// A scope of its own.
    pub fn new() -> Self {
        Self::under(CancellationToken::new())
    }

    fn under(token: CancellationToken) -> Self {
        Self {
            token,
            tracker: TaskTracker::new(),
            children: Mutex::new(Vec::new()),
        }
    }

    /// A scope inside this one: closed with it, or on its own before.
    pub fn child(&self) -> Scope {
        let child = Self::under(self.token.child_token());
        let mut children = self.children();
        // One closed, or let go of, with nothing left running in it, is over: a launch makes a child for every session.
        children.retain(|(token, work)| !token.is_cancelled() || !work.is_empty());
        children.push((child.token.clone(), child.tracker.clone()));
        child
    }

    fn children(&self) -> MutexGuard<'_, Vec<(CancellationToken, TaskTracker)>> {
        self.children.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether it is closing or closed: what is started in it now is interrupted at once.
    pub fn is_closed(&self) -> bool {
        self.token.is_cancelled()
    }

    /// Over once it is closing: for work that holds what it must put down itself first (`Background::hold`).
    pub async fn closing(&self) {
        self.token.cancelled().await;
    }

    /// Closes it ([`Scope::close`]), and says so to what may only end after it.
    pub async fn over(&self) -> Over {
        self.close().await;
        Over(())
    }

    /// Closes it: interrupts all that runs in it and in its children, and waits until each has ended, its finalizers
    /// run.
    pub async fn close(&self) {
        self.token.cancel();
        self.tracker.close();
        self.tracker.wait().await;
        let children = std::mem::take(&mut *self.children());
        for (_, child) in children {
            child.close();
            child.wait().await;
        }
    }
}

/// That a scope has closed, and nothing that ran in it does any more: had only by closing one ([`Scope::over`]), so what must
/// come after can't be written before.
#[derive(Debug)]
pub struct Over(());

impl Drop for Scope {
    /// A scope let go of without being closed still interrupts what runs in it, though nothing waits for it to end.
    fn drop(&mut self) {
        self.token.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::Scope;

    #[tokio::test]
    async fn a_child_that_is_over_is_forgotten() {
        let scope = Scope::new();
        let open = scope.child();
        for _ in 0..50 {
            scope.child().close().await;
            drop(scope.child());
        }
        drop(scope.child());
        let last = scope.child();
        assert_eq!(scope.children().len(), 2);
        drop((open, last));
    }
}

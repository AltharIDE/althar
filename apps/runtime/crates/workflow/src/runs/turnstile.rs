//! One after another, in the order each asked, though each goes on as a task of its own meanwhile.

use std::sync::{Mutex, PoisonError};

use tokio::sync::oneshot;

/// Gives turns in the order they are asked for.
#[derive(Default)]
pub(super) struct Turnstile {
    last: Mutex<Option<oneshot::Receiver<()>>>,
}

/// A turn asked for, which comes once the one before it is let go of.
pub(super) struct Turn {
    before: Option<oneshot::Receiver<()>>,
    its: Held,
}

/// A turn that has come: the next one's comes as it is dropped.
pub(super) struct Held(
    #[expect(dead_code, reason = "dropping it is what says so")] oneshot::Sender<()>,
);

impl Turnstile {
    /// The next turn, asked for at once.
    pub fn turn(&self) -> Turn {
        let (its, next) = oneshot::channel();
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        Turn {
            before: last.replace(next),
            its: Held(its),
        }
    }
}

impl Turn {
    /// Waits until it comes: the one before let go of it, or is gone.
    pub async fn comes(self) -> Held {
        if let Some(before) = self.before {
            let _ = before.await;
        }
        self.its
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn turns_come_in_the_order_asked_and_one_gone_holds_nobody_back() {
        let turnstile = Turnstile::default();
        let (first, gone, last) = (turnstile.turn(), turnstile.turn(), turnstile.turn());
        let mut last = Box::pin(last.comes());
        let first = first.comes().await;
        assert!(futures_util::poll!(&mut last).is_pending());
        drop(gone);
        // What was gone before its turn came lets the next one by.
        last.await;
        drop(first);
    }
}

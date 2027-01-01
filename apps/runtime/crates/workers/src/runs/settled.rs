//! What is known once and by whoever asks, then or later: how a run ended, or a command of it.

use std::sync::Arc;

use tokio::sync::watch;

/// Why something asked of a worker wasn't done, in words to show.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Refused {
    pub message: String,
    /// Only because another run holds the worker: one to wait for, not a failure.
    pub worker_busy: bool,
    /// Only because its connection went, or there is none: one to ask again once there is.
    pub worker_gone: bool,
}

impl Refused {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            worker_busy: false,
            worker_gone: false,
        }
    }

    pub(crate) fn gone(message: impl Into<String>) -> Self {
        Self {
            worker_gone: true,
            ..Self::new(message)
        }
    }

    pub(crate) fn busy(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            worker_busy: true,
            worker_gone: false,
        }
    }
}

/// Something settled once: the first to say it is heard.
#[derive(Debug)]
pub struct Settled<T>(Arc<watch::Sender<Option<Result<T, Refused>>>>);

impl<T> Clone for Settled<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Clone> Settled<T> {
    pub(crate) fn new() -> Self {
        Self(Arc::new(watch::Sender::new(None)))
    }

    pub(crate) fn settle(&self, how: Result<T, Refused>) {
        self.0.send_if_modified(|known| {
            let is_first = known.is_none();
            if is_first {
                *known = Some(how);
            }
            is_first
        });
    }

    /// What it is, if it is known by now.
    pub fn known(&self) -> Option<Result<T, Refused>> {
        self.0.borrow().clone()
    }

    /// What it is, once it is known.
    pub async fn known_then(&self) -> Result<T, Refused> {
        let mut heard = self.0.subscribe();
        let known = heard.wait_for(Option::is_some).await;
        // Its sender is this very one, so it can't be gone first.
        known
            .ok()
            .and_then(|known| known.clone())
            .unwrap_or_else(|| Err(Refused::new("The worker connection was lost.")))
    }
}

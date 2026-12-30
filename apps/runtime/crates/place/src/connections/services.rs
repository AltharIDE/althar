//! Whether an agent's service answers (ADR-060; `answers`, packages/runtime/src/connections/connectivity.ts): a light request
//! to its address, where any answer at all, an error included, means it can be reached. It is asked at most every few seconds
//! per address, however many steps wait on it, and never while the computer is offline.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::Queue;
use althar_kit::clock::SharedClock;
use althar_web::Web;
use futures_util::future::BoxFuture;

use super::connectivity::Connectivity;

/// How long a service's answer stands before it is asked again, in milliseconds.
const KEPT: i64 = 5_000;

/// How long a service has to answer.
const WITHIN: Duration = Duration::from_secs(5);

/// How long a step waits before each try again at a service that keeps failing while the computer is online.
pub const PAUSES: [Duration; 3] = [
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(4 * 60),
];

/// How often a step waiting for the connection asks again whether its service answers, while the computer is online.
pub const EVERY: Duration = Duration::from_secs(30);

/// How an address is asked whether it answers.
pub trait AsksAddress: Send + Sync {
    /// Whether it gives any answer at all.
    fn answers<'a>(&'a self, url: &'a str) -> BoxFuture<'a, bool>;
}

impl AsksAddress for Web {
    fn answers<'a>(&'a self, url: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let Ok(url) = reqwest::Url::parse(url) else {
                return false;
            };
            let asked = self.send(reqwest::Request::new(reqwest::Method::HEAD, url));
            matches!(tokio::time::timeout(WITHIN, asked).await, Ok(Ok(_)))
        })
    }
}

/// What was heard of a service, and when.
#[derive(Clone, Copy, Debug)]
struct Heard {
    at: i64,
    answers: bool,
    /// How often the connection had changed by then: what was heard before it does doesn't stand after.
    changes: u64,
}

/// Whether the agents' services answer. Cloning it shares it.
#[derive(Clone)]
pub struct Services {
    connectivity: Connectivity,
    clock: SharedClock,
    asks: Arc<dyn AsksAddress>,
    heard: Arc<Mutex<HashMap<String, Heard>>>,
}

impl Services {
    pub fn new(connectivity: Connectivity, clock: SharedClock, asks: Arc<dyn AsksAddress>) -> Self {
        Self {
            connectivity,
            clock,
            asks,
            heard: Arc::default(),
        }
    }

    pub fn is_online(&self) -> bool {
        self.connectivity.is_online()
    }

    /// Has each change of whether the computer is online wake what takes from `queue`.
    pub fn wakes(&self, queue: Queue<()>) {
        self.connectivity.wakes(queue);
    }

    /// Whether a service answers at its address: never while the computer is offline; without an address, whenever it is
    /// online.
    pub async fn answers(&self, url: Option<&str>) -> bool {
        if !self.connectivity.is_online() {
            return false;
        }
        let Some(url) = url else {
            return true;
        };
        let (at, changes) = (self.clock.now_millis(), self.connectivity.changes());
        let kept = self.heard().get(url).copied();
        if let Some(kept) = kept.filter(|kept| kept.changes == changes && at - kept.at < KEPT) {
            return kept.answers;
        }
        let answers = self.asks.answers(url).await;
        let heard = Heard {
            at,
            answers,
            changes,
        };
        self.heard().insert(url.to_owned(), heard);
        answers
    }

    fn heard(&self) -> MutexGuard<'_, HashMap<String, Heard>> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use althar_kit::clock::SteppedClock;

    use super::*;

    /// Answers, counting how often it is asked.
    #[derive(Default)]
    struct Counted(AtomicU32);

    impl AsksAddress for Counted {
        fn answers<'a>(&'a self, _: &'a str) -> BoxFuture<'a, bool> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { true })
        }
    }

    #[tokio::test]
    async fn asks_a_service_every_few_seconds_at_most_and_none_offline() {
        let (clock, asked) = (SteppedClock::new(), Arc::new(Counted::default()));
        let online = Connectivity::default();
        let services = Services::new(online.clone(), Arc::new(clock.clone()), asked.clone());
        let url = Some("https://service.invalid");
        let count = || asked.0.load(Ordering::Relaxed);
        assert!(services.answers(None).await);
        assert_eq!(count(), 0);
        assert!(services.answers(url).await && services.answers(url).await);
        assert_eq!(count(), 1);
        clock.advance(Duration::from_secs(5)).await;
        assert!(services.answers(url).await);
        assert_eq!(count(), 2);
        online.set(false);
        assert!(!services.answers(url).await && !services.answers(None).await);
        assert_eq!(count(), 2);
        // What was heard before the connection changed doesn't stand after.
        online.set(true);
        assert!(services.answers(url).await);
        assert_eq!(count(), 3);
    }
}

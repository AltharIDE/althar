//! Issues filed on a tracker, paced by the account whose limits they count against (packages/runtime/src/connections/issues/
//! pace.ts). Trackers count calls per account, and some ask outright for writes to be spaced: GitHub a second between them,
//! Trello a hundred calls in ten seconds a token, Linear's and GitLab's by the hour or the minute. So on one account one issue
//! is filed at a time, the next at least `gap` after the last was asked, and a tracker's "too many calls" is kept: every filing
//! on that account waits for its reset, rather than each being refused in turn. Accounts apart are paced apart.
//!
//! A filing refused for too many calls reached the tracker as a refusal, nothing filed (each tracker's adapter files with its
//! last call, and what it reads after can't fail it), so it is asked again once the tracker says, or after a wait that doubles
//! where it doesn't, up to `tries` times and never for longer than `longest` at once. A wait longer than that is said and not
//! waited: the tracker's refusal, with when to try again, and nothing asked of it. Any other end of the filing, an answer lost
//! among them, is its own to say, never asked again here.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_kit::background::KeyedLock;
use althar_kit::clock::{SharedClock, iso_of_millis};
use althar_kit::js::date_parse;

use crate::failed::Failed;

/// How issues are paced, each wait in milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// The least time between two filings on one account.
    pub gap: i64,
    /// The longest one wait may be; a tracker that asks for longer is said to, and not waited for.
    pub longest: i64,
    /// How many times one filing is asked of its tracker while it is refused for too many calls.
    pub tries: u32,
    /// The first wait after a refusal that says no time: each next one doubles it.
    pub backoff: i64,
}

/// How issues are paced.
pub const PACE: Pace = Pace {
    gap: 1_000,
    longest: 60_000,
    tries: 3,
    backoff: 5_000,
};

/// What a filing does on its account's turn.
pub trait Filing: Sync {
    /// What it filed.
    type Filed: Send;
    /// Said each time it is to wait for the tracker's limit: until when, in milliseconds since the epoch.
    fn waiting(&self, until: i64) -> impl Future<Output = Result<(), Failed>> + Send;
    /// Said just before each time the tracker is asked: false, and it stops without asking, as for a draft discarded
    /// meanwhile.
    fn start(&self) -> impl Future<Output = Result<bool, Failed>> + Send;
    /// Asks the tracker.
    fn attempt(&self) -> impl Future<Output = Result<Self::Filed, Failed>> + Send;
}

/// An account's times, kept while a filing is on it, or it has a wait ahead.
#[derive(Default)]
struct Held {
    /// How many filings on the account are under way or waiting their turn.
    filings: usize,
    /// When the next filing may be asked, after the last: its gap.
    next: i64,
    /// Until when the tracker said no more, and its refusal.
    closed: Option<(i64, ConnectorFailed)>,
}

/// One filing at a time on each account.
pub struct IssuePace {
    clock: SharedClock,
    pace: Pace,
    locks: KeyedLock,
    held: Mutex<HashMap<String, Held>>,
}

/// A filing on its account, until it ends, however it does.
struct On<'a> {
    pace: &'a IssuePace,
    account: &'a str,
}

impl Drop for On<'_> {
    fn drop(&mut self) {
        self.with(|held| held.filings -= 1);
    }
}

impl On<'_> {
    fn with<T>(&self, of: impl FnOnce(&mut Held) -> T) -> T {
        of(self.pace.held().entry(self.account.to_owned()).or_default())
    }
}

/// A refusal for too many calls that says when, in the tracker's words.
fn refusal_until(refusal: &ConnectorFailed, until: i64) -> Failed {
    let mut again = ConnectorFailed::new(refusal.product, Reason::RateLimited, &refusal.message);
    again.status = refusal.status;
    again.retry_at = Some(iso_of_millis(until));
    again.into()
}

impl IssuePace {
    pub fn new(clock: SharedClock, pace: Pace) -> Self {
        Self {
            clock,
            pace,
            locks: KeyedLock::default(),
            held: Mutex::default(),
        }
    }

    fn held(&self) -> MutexGuard<'_, HashMap<String, Held>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `filing` on `account`'s turn: what it filed, or none where its `start` said not to go on; fails as it did, or with
    /// the tracker's refusal for too many calls once it won't wait more.
    pub async fn run<F: Filing>(
        &self,
        account: &str,
        filing: &F,
    ) -> Result<Option<F::Filed>, Failed> {
        let now = self.clock.now_millis();
        let ahead = |held: &Held| {
            held.next > now || held.closed.as_ref().is_some_and(|(until, _)| *until > now)
        };
        self.held()
            .retain(|_, held| held.filings > 0 || ahead(held));
        let on = On {
            pace: self,
            account,
        };
        on.with(|held| held.filings += 1);
        self.locks.with_lock(account, self.turn(&on, filing)).await
    }

    /// One filing on its account's turn: waited for, asked, and asked again while the tracker says to wait a while.
    async fn turn<F: Filing>(&self, on: &On<'_>, filing: &F) -> Result<Option<F::Filed>, Failed> {
        let Pace {
            gap,
            longest,
            tries,
            backoff,
        } = self.pace;
        let mut tried = 0;
        loop {
            let at = self.clock.now_millis();
            let (next, closed) = on.with(|held| (held.next, held.closed.clone()));
            let closed = closed.filter(|(until, _)| *until > at);
            if let Some((until, refusal)) = &closed {
                if until - at > longest {
                    return Err(refusal_until(refusal, *until));
                }
                filing.waiting(*until).await?;
            }
            let wait = next.max(closed.map_or(0, |(until, _)| until)) - at;
            if let Ok(wait @ 1..) = u64::try_from(wait) {
                self.clock.sleep(Duration::from_millis(wait)).await;
            }
            if !filing.start().await? {
                return Ok(None);
            }
            let attempted = filing.attempt().await;
            let asked = self.clock.now_millis();
            on.with(|held| held.next = asked + gap);
            let refusal = match attempted {
                Ok(filed) => return Ok(Some(filed)),
                Err(Failed::Host(refusal)) if refusal.reason == Reason::RateLimited => refusal,
                Err(error) => return Err(error),
            };
            let said = refusal.retry_at.as_deref().and_then(date_parse);
            let reopens = said.map_or(asked + (backoff << tried), |said| said.max(asked));
            let until = on.with(|held| {
                let before = held.closed.as_ref().map_or(0, |(until, _)| *until);
                let until = reopens.max(before);
                held.closed = Some((until, refusal.clone()));
                until
            });
            if tried + 1 >= tries || until - asked > longest {
                return Err(refusal_until(&refusal, until));
            }
            tried += 1;
        }
    }
}

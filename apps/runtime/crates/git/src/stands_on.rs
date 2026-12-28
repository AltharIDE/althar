//! What an answer kept between reads stands on, besides the store (packages/runtime/src/kit/git/standsOn.ts): what git
//! and the disk said as it was worked out, and until when the time it read says the same. A board's cards are worked
//! out once and kept, so a read after one task changed works out that card alone; a kept card is given out again only
//! while each of these still says what it said. What can't be looked at again so (git started for an answer nothing
//! keeps, or the time read with nothing to say when what it decided changes) leaves the answer unsure, and an unsure
//! answer isn't kept.
//!
//! The TypeScript carries what is being worked out in Effect's context. Here it is a value, `Noting`, handed to what
//! reads: `Git` takes one (`Git::noting`), and reads time through its clock.

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::clock::{Clock, SharedClock, Sleep};
use futures_util::FutureExt as _;
use futures_util::future::{BoxFuture, Shared, join_all};

/// A look that couldn't be made: nothing is known of what it looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("it couldn't be looked at")]
pub struct LookFailed;

/// What a look says now, once it has looked.
type Saying = BoxFuture<'static, Result<String, LookFailed>>;

/// One thing an answer read outside the store, and what it said: while it says the same again, the answer holds. Looks
/// of one key look at one thing, and are looked at once a read, however many answers stood on it.
#[derive(Clone)]
pub struct Look {
    /// The thing it looks at.
    pub key: String,
    /// What it said.
    pub said: String,
    again: Arc<dyn Fn() -> Saying + Send + Sync>,
}

impl Look {
    /// A look at `key`, which said `said`, and how to look again.
    pub fn new<F, Fut>(key: impl Into<String>, said: impl Into<String>, again: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String, LookFailed>> + Send + 'static,
    {
        Self {
            key: key.into(),
            said: said.into(),
            again: Arc::new(move || again().boxed()),
        }
    }
}

impl fmt::Debug for Look {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Look")
            .field("key", &self.key)
            .field("said", &self.said)
            .finish_non_exhaustive()
    }
}

/// What an answer being worked out has read so far, outside the store.
#[derive(Clone, Debug, Default)]
pub struct StandsOn {
    /// What it looked at.
    pub looks: Vec<Look>,
    /// What it read that can't be looked at again so, first: it isn't to be kept. None while it read nothing so.
    pub unsure: Option<String>,
    /// When the time it read stops saying the same, in milliseconds; none where it read none, or nothing that will.
    pub until: Option<i64>,
}

impl StandsOn {
    /// It holds no longer than `end`.
    fn holds_until(&mut self, end: i64) {
        self.until = Some(self.until.map_or(end, |until| until.min(end)));
    }

    fn unsure_of(&mut self, what: &str) {
        self.unsure.get_or_insert_with(|| what.to_owned());
    }
}

/// What an answer stands on, while it is worked out.
type Open = Arc<Mutex<StandsOn>>;

fn lock(on: &Open) -> MutexGuard<'_, StandsOn> {
    on.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where what is read is noted: the answer being worked out, or nowhere, outside one. With it goes the clock what is
/// worked out reads, which notes the time read from it.
#[derive(Clone)]
pub struct Noting {
    on: Option<Open>,
    /// The clock as what is worked out reads it: one that tells, inside an answer.
    clock: SharedClock,
    /// The clock around the answer being worked out, under the one that tells; none outside one.
    untold: Option<SharedClock>,
    /// The runtime's own clock, which tells nobody.
    bare: SharedClock,
}

impl Noting {
    /// Noting nothing, outside any answer, on the runtime's clock.
    pub fn nowhere(clock: SharedClock) -> Self {
        Self {
            on: None,
            clock: clock.clone(),
            untold: None,
            bare: clock,
        }
    }

    /// Notes a look in what the answer being worked out stands on, where one is.
    pub fn look(&self, look: Look) {
        if let Some(on) = &self.on {
            lock(on).looks.push(look);
        }
    }

    /// Notes that the answer being worked out read something that can't be looked at again, and what: it isn't kept.
    pub fn unsure(&self, what: &str) {
        if let Some(on) = &self.on {
            lock(on).unsure_of(what);
        }
    }

    /// Notes what another kept answer stood on, given out as part of this one.
    pub fn all(&self, from: &StandsOn) {
        let Some(on) = &self.on else { return };
        let mut on = lock(on);
        on.looks.extend(from.looks.iter().cloned());
        if let Some(unsure) = &from.unsure {
            on.unsure_of(unsure);
        }
        if let Some(until) = from.until {
            on.holds_until(until);
        }
    }

    /// The same, but noting nothing of what is read: its answer is kept by its own key, which is noted instead. The time
    /// read still tells the answer around it.
    pub fn unnoted(&self) -> Self {
        Self {
            on: None,
            ..self.clone()
        }
    }

    /// The clock what is worked out reads the time from: reading it leaves the answer unsure, a sleep on it doesn't.
    pub fn clock(&self) -> &SharedClock {
        &self.clock
    }

    /// The time now, for a rule that holds from `since`, in milliseconds, for `within` (still asked, between agents,
    /// still drafting): what is worked out from it is noted to hold only until then.
    pub fn now_for(&self, since: Option<i64>, within: Duration) -> i64 {
        let within = i64::try_from(within.as_millis()).unwrap_or(i64::MAX);
        self.now_until(since.map(|since| since.saturating_add(within)))
    }

    /// The time now, for rules that each change at one of `ends`, in milliseconds: what is worked out from it holds
    /// until the first to come.
    pub fn now_until(&self, ends: impl IntoIterator<Item = i64>) -> i64 {
        let now = self.bare.now_millis();
        if let Some(on) = &self.on {
            let mut on = lock(on);
            for end in ends.into_iter().filter(|end| *end > now) {
                on.holds_until(end);
            }
        }
        now
    }

    /// The time, read for what isn't part of the answer, such as when a command began, to know whether something was
    /// mended since: an answer around it isn't made unsure by it, as one that reads the time to decide what it says is.
    pub fn time_aside(&self) -> i64 {
        self.untold.as_ref().unwrap_or(&self.clock).now_millis()
    }

    /// Works `work` out, with what it stands on: each look it made, until when the time it read says the same, and
    /// whether it read anything unsure, the time read other than through `now_for` among them. What it stands on is
    /// noted, too, in any answer being worked out around it, but where it fails.
    pub async fn worked_out<T, E, Fut>(
        &self,
        work: impl FnOnce(Self) -> Fut,
    ) -> Result<(T, StandsOn), E>
    where
        Fut: Future<Output = Result<T, E>>,
    {
        let on = Open::default();
        let value = work(Self {
            on: Some(on.clone()),
            clock: Arc::new(Telling {
                clock: self.clock.clone(),
                on: on.clone(),
            }),
            untold: Some(self.clock.clone()),
            bare: self.bare.clone(),
        })
        .await?;
        let on = lock(&on).clone();
        self.all(&on);
        Ok((value, on))
    }

    /// Whether a path is there, as the disk says now: noted, so what is worked out from it holds while it stays so.
    pub async fn there(&self, path: &Path) -> bool {
        let said = there_now(path.to_owned()).await;
        let is = said == Ok(THERE.to_owned());
        let looked = path.to_owned();
        if let Ok(said) = said {
            self.look(Look::new(
                format!("there {}", path.display()),
                said,
                move || there_now(looked.clone()),
            ));
        } else {
            self.unsure("whether a path is there");
        }
        is
    }
}

/// What a look at a path that is there says.
const THERE: &str = "there";

/// Whether a path is there, as the disk says now, off the thread that asks.
async fn there_now(path: PathBuf) -> Result<String, LookFailed> {
    tokio::task::spawn_blocking(move || if path.exists() { THERE } else { "gone" }.to_owned())
        .await
        .map_err(|_| LookFailed)
}

/// A clock that tells the answer being worked out that the time was read from it. A sleep on it isn't a read.
struct Telling {
    clock: SharedClock,
    on: Open,
}

impl Clock for Telling {
    fn now_millis(&self) -> i64 {
        lock(&self.on).unsure_of("the time");
        self.clock.now_millis()
    }

    fn sleep(&self, duration: Duration) -> Sleep {
        self.clock.sleep(duration)
    }

    fn sleep_ending(&self, duration: Duration) -> (i64, Sleep) {
        self.clock.sleep_ending(duration)
    }
}

/// What a read has seen so far, by what it looked at: each thing is looked at once, however many answers stand on it,
/// those asking at the same moment too.
#[derive(Default)]
pub struct Seen {
    looked: Mutex<HashMap<String, Shared<Saying>>>,
}

impl Seen {
    fn look(&self, look: &Look) -> Shared<Saying> {
        self.looked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(look.key.clone())
            .or_insert_with(|| (look.again)().shared())
            .clone()
    }
}

/// Whether every look still says what it said: each key looked at once a read (`seen`); where one can't be looked at,
/// none holds.
pub async fn holds(looks: &[Look], seen: &Seen) -> bool {
    let now = join_all(looks.iter().map(|look| seen.look(look))).await;
    now.iter()
        .zip(looks)
        .all(|(now, look)| now.as_deref() == Ok(look.said.as_str()))
}

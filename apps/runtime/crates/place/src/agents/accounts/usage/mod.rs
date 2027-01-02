//! What each account's plan has left (docs/plans/plan-usage.md; packages/runtime/src/agents/accounts/planUsage.ts), for the
//! window's plan gauge, the pickers and steering (`Limits`). Where the numbers come from differs by agent:
//!
//! - Claude Code: live, each window its command tracks as its use moves, heard from sessions ([`PlanUsage::heard`]); and
//!   where no session has said for a while, as on an idle account, Anthropic's usage endpoint with the account's own
//!   sign-in (ADR-062), at most every five minutes, waiting as long as it asks. What the endpoint answers never replaces
//!   what a session said since.
//! - Codex: its app-server, asked in the account's home; ChatGPT's usage endpoint where that can't answer.
//! - Copilot CLI: the server its SDK drives, asked in the account's home for its premium requests, on a timer only while
//!   the account works. Where it can't answer, the account says calmly why it has no reading; and Copilot works on past its
//!   month, so the month is shown and never steers work.
//! - Kimi Code and Grok Build: their providers' usage endpoints, with the account's own sign-in.
//! - OpenCode: its own listing of the account's sign-ins tells plan from key per provider. OpenCode Go, a plan with limits,
//!   is read from OpenCode's own server in the account's home; no other plan's provider is read, and each says why.
//! - The others report no usage anyone can read, and say so calmly. Their limits are still recognised when they hit.
//! - A key has no plan window, and says so.
//!
//! A window whose reset has passed is unknown until it is read again: it has started again, but how much of it is used
//! since no one has said. It is left out of the view, as steering leaves it out of an account's room.

mod held;
mod reading;
mod sources;
mod view;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_agents::registry::{Agent, PaidBy, UsageRead as Way};
use althar_agents::usage::{OpenCodeCredential, UsageSource, UsageWindow, WindowKind};
use althar_kit::background::{Listeners, Listening, Loop, after_open, startup};
use althar_record::json::Json;
use althar_record::{fields, sql};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_wire::generated::{PlanUsage as View, UsageFaultKind};
use futures_util::future::join_all;
use rusqlite::Connection;

pub use self::held::Paid;
pub(crate) use self::held::kept_windows;
use self::held::{Held, dated, key_of};
use self::reading::Why;
pub use self::sources::{Sources, UsageSources};
pub(crate) use self::view::{paid_view, window_kind};
use super::ending::Stage;
use super::sign_ins::SignIns;
use super::{Account, Accounts, warned_key};
use crate::agents::Base;
use crate::agents::models::preferences::agents_off;

/// The longest a reading is kept before another is taken: a window asking within a minute hears the one before.
const KEPT: Duration = Duration::from_secs(60);
/// The shortest time between two readings of an account, even when asked to read again.
const LEAST: Duration = Duration::from_secs(5);
/// How long a heard window waits before the view is told, so a turn's windows go out as one and the turn never waits on it.
const SETTLE: Duration = Duration::from_millis(250);
/// How often accounts are read on their own.
const EVERY: Duration = Duration::from_secs(5 * 60);
/// While a session has said its windows this lately, Claude Code's endpoint isn't asked: what was heard is fresher. Its
/// command says them again each time one's rounded percentage moves, so a session at work says them every few minutes; one
/// quiet this long means the windows have barely moved, or no one is working. As long as the window shows numbers without
/// their age.
const HEARD_LATELY: Duration = Duration::from_secs(15 * 60);

/// How an account is paid for, as last read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaidFor {
    /// By a plan or a key.
    pub by: PaidBy,
    /// The plan's name.
    pub plan: Option<String>,
    /// For an agent whose providers each have a sign-in (OpenCode), how each listed is paid, as its listing was last read
    /// this run: none before it is.
    pub providers: Option<Paid>,
    /// Why a plan has no reading, where it reports none.
    pub no_reading: Option<String>,
    /// Its plan was read by the month, and has no week among its windows (Copilot's premium requests): no share of a week is
    /// said of it. A plan read with a shorter window alone (five hours, before its week is said) has only not been read yet.
    pub no_week: bool,
}

/// OpenCode's listing of an account's sign-ins, of the check it was asked beside.
#[derive(Clone)]
struct Listing {
    mark: u64,
    credentials: Vec<OpenCodeCredential>,
}

type Said = HashMap<(&'static str, Option<String>), u64>;

#[derive(Default)]
struct State {
    held: HashMap<String, Held>,
    /// The store's last readings are among them.
    hydrated: bool,
    /// The last failure logged of each account, in its own words: logged again only once it changes, or after a reading.
    failures: HashMap<String, String>,
    /// When each account was last asked.
    asked: HashMap<String, i64>,
    /// The agents' versions as their commands say them, asked once a launch; unknown stays unknown.
    versions: HashMap<String, Option<String>>,
    /// A listing classifies connections; it doesn't measure usage. It is kept until the sign-in is checked again or it is
    /// asked for afresh, while Go's actual limits go on being read on the usual schedule.
    listings: HashMap<String, Listing>,
    listing_reads: HashMap<String, u64>,
    /// How many times sessions have said each account's windows: an endpoint's answer to a question asked before the last of
    /// them doesn't replace it.
    sayings: HashMap<String, u64>,
    /// Each account's windows, by the saying that last said each: those said since the endpoint was asked stay over its answer.
    said_in: HashMap<String, Said>,
    /// The view is about to be told.
    telling: bool,
}

struct Shared {
    base: Base,
    accounts: Accounts,
    sign_ins: SignIns,
    sources: Arc<dyn UsageSources>,
    state: Mutex<State>,
    /// Windows heard from sessions are kept one at a time, so two heard together don't write over each other.
    hearing: tokio::sync::Mutex<()>,
    listing_writes: tokio::sync::Mutex<()>,
    told: Listeners<Arc<View>>,
}

/// What each account's plan has left. Cloning it shares it.
#[derive(Clone)]
pub struct PlanUsage(Arc<Shared>);

impl PlanUsage {
    /// Nothing read yet.
    pub fn new(
        base: Base,
        accounts: Accounts,
        sign_ins: SignIns,
        sources: Arc<dyn UsageSources>,
    ) -> Self {
        Self(Arc::new(Shared {
            base,
            accounts,
            sign_ins,
            sources,
            state: Mutex::default(),
            hearing: tokio::sync::Mutex::default(),
            listing_writes: tokio::sync::Mutex::default(),
            told: Listeners::new(),
        }))
    }

    /// Reads the accounts on its own from now on, while the runtime runs. Not at once: the window reads as it opens, and
    /// accounts are read on their own after each wait.
    pub fn begin(&self) {
        let base = &self.0.base;
        let own = self.clone();
        let reading = move |looping: Loop| async move {
            loop {
                looping.sleep(EVERY).await;
                let round = async {
                    if let Err(error) = own.read_all(Ask::Timer).await {
                        tracing::warn!(%error, "Could not read plan usage");
                        return;
                    }
                    own.retell().await;
                };
                looping.round(round).await;
            }
        };
        (base.background).run::<_, _, ()>("PlanUsage.read", &base.scope, reading);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn look<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.0.base.reads.run(Lane::Interactive, read).await
    }

    /// What the store kept of the accounts' last readings, once. A read that failed is tried again by the next to ask.
    async fn hydrate(&self) -> Result<(), ActError> {
        if self.state().hydrated {
            return Ok(());
        }
        let kept = self.look(held::kept).await?;
        let mut state = self.state();
        for (id, held) in kept {
            state.held.entry(id).or_insert(held);
        }
        state.hydrated = true;
        Ok(())
    }

    /// Holds what is known of an account now, and keeps it.
    async fn keep(&self, account_id: &str, next: Held) -> Result<(), ActError> {
        {
            let mut state = self.state();
            // A reading, or a key, says the read works again. A plan that says calmly why it has no reading may say it over a
            // failure (Copilot's, where its SDK's server can't answer): the failure is logged once, not each round.
            if next.fault.is_none() && next.no_reading.is_none() {
                state.failures.remove(account_id);
            }
            state.held.insert(account_id.to_owned(), next.clone());
        }
        let id = account_id.to_owned();
        let keep = self
            .0
            .base
            .ledger
            .write(None, move |writing| held::keep(writing, &id, &next));
        keep.await
    }

    /// Whether an account was last said to be out of usage. If the store cannot say, it is polled on rather than strand
    /// work waiting for a reset.
    async fn limited(&self, account_id: &str) -> bool {
        let id = account_id.to_owned();
        let limited = self.look(move |connection| held::limited(connection, &id));
        limited.await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read an account limit");
            true
        })
    }

    /// The agents turned off as a whole; none where the store can't say.
    async fn turned_off(&self) -> Vec<String> {
        self.look(agents_off).await.unwrap_or_default()
    }

    async fn version_of(&self, agent: &Arc<Agent>) -> Option<String> {
        if let Some(known) = self.state().versions.get(&agent.id) {
            return known.clone();
        }
        let version = self.0.sources.version(agent.clone()).await;
        let mut state = self.state();
        state.versions.insert(agent.id.clone(), version.clone());
        version
    }

    /// Reads the accounts due to be; how many were.
    async fn read_all(&self, ask: Ask<'_>) -> Result<usize, ActError> {
        self.hydrate().await?;
        let now = self.0.base.clock().now_millis();
        let mut read = 0;
        let off = self.turned_off().await;
        for agent in self.0.base.agents.all() {
            // Turned off, it is neither shown nor asked: no server of its own started, no sign-in of its read.
            if off.contains(&agent.id) {
                continue;
            }
            let mut due = self.0.accounts.of(&agent.id).await?;
            due.retain(|account| ask.wants(&account.id) && self.due(&ask, &account.id, now));
            // Each account at once: one agent slow to answer (up to its timeout) holds up none of the others.
            let each = due
                .iter()
                .map(|account| self.read_due(&ask, &agent, account, now));
            join_all(each).await;
            read += due.len();
        }
        Ok(read)
    }

    /// Whether an account wasn't read a moment ago.
    fn due(&self, ask: &Ask<'_>, account_id: &str, now: i64) -> bool {
        if ask.after_limit() {
            return true;
        }
        let between = if ask.forced() { LEAST } else { KEPT };
        let asked = self.state().asked.get(account_id).copied();
        asked.is_none_or(|last| now - last >= between.as_millis() as i64)
    }

    async fn read_due(&self, ask: &Ask<'_>, agent: &Agent, account: &Account, now: i64) {
        // A listing of its sign-ins is costly (OpenCode's starts its own server), as is a channel that starts a server of its
        // own (Copilot's): not read on a timer while nothing works on it.
        let strategy = &agent.strategy;
        let costly = strategy.usage == Way::Listing || strategy.usage_while_working();
        if matches!(ask, Ask::Timer) && costly && self.idle(account).await {
            return;
        }
        // A skipped timer must not throttle an explicit read or a turn that starts just after it. Looked at again here
        // because another read may have started while the idle and limit checks were in flight.
        if !self.due(ask, &account.id, now) {
            return;
        }
        // Asked again here: an agent may have been turned off while those before it were still being read.
        if self.turned_off().await.contains(&account.agent_id) {
            return;
        }
        self.state().asked.insert(account.id.clone(), now);
        let why = Why {
            on_demand: matches!(ask, Ask::Only { .. }),
            after_limit: ask.after_limit(),
            refresh_listing: ask.forced() && !ask.after_limit(),
        };
        if let Err(error) = self.read_account(account, why).await {
            tracing::warn!(%error, "Could not read plan usage");
        }
    }

    /// Whether nothing works on an account: idle, it cannot consume usage in Althar, including before its first
    /// classification. A full window or a reported limit still needs polling so work waiting for a reset can resume on its
    /// own.
    async fn idle(&self, account: &Account) -> bool {
        let id = account.id.clone();
        match self
            .look(move |connection| held::working(connection, &id))
            .await
        {
            Ok(false) => {}
            Ok(true) => return false,
            Err(error) => {
                tracing::warn!(%error, "Could not read plan usage");
                return true;
            }
        }
        let full = self.state().held.get(&account.id).is_some_and(Held::full);
        !full && !self.limited(&account.id).await
    }

    /// Tells the view again at once, as an account signed in again: a warning its old sign-in raised goes from the window's
    /// bar with it.
    pub async fn retell(&self) {
        match self.view().await {
            Ok(view) => self.0.told.tell(Arc::new(view)),
            Err(error) => tracing::warn!(%error, "Could not tell plan usage"),
        }
    }

    /// The view each time it is told, from now on, in a queue of the listener's own.
    pub fn told(&self) -> Listening<Arc<View>> {
        self.0.told.listen()
    }

    /// Tells the view a moment from now, on its own: windows heard meanwhile go out with it, and what heard them goes on.
    fn tell_soon(&self) {
        if std::mem::replace(&mut self.state().telling, true) {
            return;
        }
        let (own, base) = (self.clone(), &self.0.base);
        let telling = move |looping: Loop| async move {
            looping.sleep(SETTLE).await;
            own.state().telling = false;
            looping.round(own.retell()).await;
        };
        (base.background).run::<_, _, ()>("PlanUsage.tell", &base.scope, telling);
    }

    /// `work`, a stage of the launch, once the first screen is up.
    async fn opened<T, F>(&self, work: F) -> Result<T, ActError>
    where
        F: Future<Output = Result<T, ActError>>,
    {
        let base = &self.0.base;
        let stage = startup(base.clock(), "plan-usage-read", work);
        after_open(&base.after_open, stage).await
    }

    /// Every account's plan usage. Asked to `refresh`, it reads the sources again, waits for them and tells the view, as
    /// what waits for an account's reset reads it; opened, it answers with what it has, and tells the view again once the
    /// accounts are read.
    pub async fn now(&self, refresh: bool) -> Result<View, ActError> {
        if refresh {
            let work = async {
                self.read_all(Ask::All { again: true }).await?;
                let view = self.view().await?;
                self.0.told.tell(Arc::new(view.clone()));
                Ok(view)
            };
            return self.opened(work).await;
        }
        let (own, base) = (self.clone(), &self.0.base);
        let reading = async move {
            let work = async {
                if own.read_all(Ask::All { again: false }).await? > 0 {
                    own.retell().await;
                }
                Ok::<_, ActError>(())
            };
            let clock = own.0.base.clock();
            if let Err(error) = startup(clock, "plan-usage-read", work).await {
                tracing::warn!(%error, "Could not read plan usage");
            }
        };
        // Said before the reading starts, which would else change a view half put together.
        let view = self.view().await;
        let gate = base.after_open.clone();
        (base.background).after_open("PlanUsage.open", &base.scope, gate, reading);
        view
    }

    /// Asks the sources again for these accounts only and waits for the readings (at most once every few seconds each), for
    /// steering that finds an account marked out of usage: the person may have reset it since. After a limit error without a
    /// reset, `after_limit` goes past the reading just taken, so a window used up just now is read; a provider's own waits
    /// still hold. Tells the view once they are read.
    pub async fn refresh(&self, account_ids: &[String], after_limit: bool) -> Result<(), ActError> {
        if account_ids.is_empty() {
            return Ok(());
        }
        let ids = account_ids;
        let work = async {
            self.read_all(Ask::Only { ids, after_limit }).await?;
            self.retell().await;
            Ok(())
        };
        // Kept apart, so what waits on it stays small: a reading holds all it may ask of every source.
        self.opened(Box::pin(work)).await
    }

    /// The windows an agent's sessions said of an account, from one event. A session never waits on it.
    pub async fn heard(&self, account_id: &str, agent_id: &str, said: &[UsageWindow]) {
        let _one = self.0.hearing.lock().await;
        let hearing = async {
            self.hydrate().await?;
            let at = self.0.base.ledger.making().timestamp()?;
            let next = {
                let mut state = self.state();
                let saying = state.sayings.entry(account_id.to_owned()).or_default();
                *saying += 1;
                let saying = *saying;
                let by_window = state.said_in.entry(account_id.to_owned()).or_default();
                by_window.extend(said.iter().map(|window| (key_of(window), saying)));
                let before = state.held.get(account_id).cloned().unwrap_or_default();
                // Each window said replaces its own, and the others stay as last said, each with when it was.
                let mut windows = before.windows;
                windows.retain(|one| !said.iter().any(|each| key_of(each) == key_of(&one.window)));
                windows.extend(dated(said, &at));
                Held {
                    agent_id: agent_id.to_owned(),
                    source: Some(UsageSource::AcpExtension),
                    plan: before.plan,
                    windows,
                    observed_at: Some(at),
                    ..Held::default()
                }
            };
            self.keep(account_id, next).await
        };
        match hearing.await {
            Ok(()) => self.tell_soon(),
            Err(error) => tracing::warn!(%error, "Could not keep a plan window"),
        }
    }

    /// Puts aside the warning that the account's sign-in ends at `ends_at`, for good: only another sign-in raises one again.
    /// Only for an account there is: what is kept goes with the account when it is removed.
    pub async fn dismiss(
        &self,
        account_id: &str,
        ends_at: &str,
        stage: Stage,
    ) -> Result<(), ActError> {
        self.0.accounts.get(account_id).await?;
        let key = warned_key(account_id);
        let value: Json = fields!("endsAt" => ends_at, "dismissed" => stage.as_str());
        let keep = self.0.base.ledger.write(None, move |writing| {
            let at = writing.timestamp()?;
            writing.run(
                sql!(
                    "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"
                ),
                [&key, &value.text(), &at],
            )?;
            Ok::<_, ActError>(())
        });
        keep.await?;
        self.retell().await;
        Ok(())
    }

    /// Whether the account's usage was last read as needing its sign-in again (refused, or its sign-in expired), without
    /// asking again: an agent's own status may still say it is signed in where its token has expired (Codex's
    /// `login status`).
    pub async fn sign_in_fault(&self, account_id: &str) -> bool {
        // What can't be read of the store leaves what was read this launch.
        let _ = self.hydrate().await;
        let state = self.state();
        let fault = state
            .held
            .get(account_id)
            .and_then(|held| held.fault.as_ref());
        fault.is_some_and(|fault| {
            matches!(
                fault.kind,
                UsageFaultKind::SignInAgain | UsageFaultKind::Expired
            )
        })
    }

    /// How the account is paid for and its plan's name, as last read, without asking again: none where nothing was read of it
    /// yet.
    pub async fn paid_by(&self, account_id: &str) -> Result<Option<PaidFor>, ActError> {
        self.hydrate().await?;
        let state = self.state();
        let Some(one) = state.held.get(account_id) else {
            return Ok(None);
        };
        let Some(by) = one.paid_by.or(one.source.map(|_| PaidBy::Plan)) else {
            return Ok(None);
        };
        let plan = by == PaidBy::Plan;
        let has = |kind: WindowKind, spent: bool| {
            one.windows
                .iter()
                .any(|one| one.window.kind == kind && (spent || one.window.spend != Some(true)))
        };
        Ok(Some(PaidFor {
            by,
            plan: one.plan.clone().filter(|_| plan),
            providers: one.providers.clone(),
            no_reading: one.no_reading.clone(),
            no_week: plan && has(WindowKind::Monthly, false) && !has(WindowKind::Weekly, true),
        }))
    }
}

/// What accounts are asked for.
enum Ask<'a> {
    /// The timer: every one, but those costly to read while nothing works on them.
    Timer,
    /// Every one, as the person looks: read again though it was a moment ago, or as it was.
    All { again: bool },
    /// These alone.
    Only {
        ids: &'a [String],
        after_limit: bool,
    },
}

impl Ask<'_> {
    fn forced(&self) -> bool {
        !matches!(self, Self::Timer | Self::All { again: false })
    }

    fn after_limit(&self) -> bool {
        matches!(
            self,
            Self::Only {
                after_limit: true,
                ..
            }
        )
    }

    fn wants(&self, account_id: &str) -> bool {
        match self {
            Self::Only { ids, .. } => ids.iter().any(|id| id == account_id),
            _ => true,
        }
    }
}

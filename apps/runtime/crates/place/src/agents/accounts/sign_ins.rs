//! Whether each account is signed in, and how that is paid for, from its agent's own status command run in the account's
//! home, which the runtime never reads around (docs/architecture/03, ADR-012; packages/runtime/src/agents/accounts/
//! signIns.ts). An agent whose status can't say how it is paid, and whose plan is told by its sign-in for it being there
//! (Kimi Code's), is on a plan once its usage read found that sign-in and read the plan's windows. A check starts that
//! command, so an answer is taken as it was for a minute unless someone asks again. An agent is signed in when any of its
//! accounts is. As checks come in, it says when an agent is signed in: found so the first time this launch, or an account
//! signed in that was signed out.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_agents::registry::{Agent, PaidBy, Provider};
use althar_agents::sign_in::{SignInCheck, SignInStatus, sign_in_check};
use althar_agents::usage::{Classification, plan_pair_of};
use althar_kit::background::{KeyedLock, Listeners, Listening, after_open};
use althar_kit::clock::iso_of_millis;
use althar_rt_store::Lane;
use althar_rt_store::reads::{first, rows};
use futures_util::future::join_all;
use tokio::sync::Semaphore;

use super::copilot::CopilotAccounts;
use super::{Account, Accounts};
use crate::agents::Base;

/// How long an account's sign-in is taken as it was last checked.
const TTL: Duration = Duration::from_secs(60);

/// Nothing known of a sign-in.
pub fn unknown() -> SignInCheck {
    SignInCheck {
        status: SignInStatus::Unknown,
        paid_by: None,
        ends_at: None,
        providers: Vec::new(),
    }
}

/// An agent signed in: found so the first time this launch, or an account of its that was signed out signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedIn {
    /// The agent.
    pub agent_id: String,
    /// The account found or signed in.
    pub account_id: String,
    /// Which of the two.
    pub how: How,
}

/// How an agent came to be signed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// It was, the first time it was looked at.
    Found,
    /// The person signed it in.
    SignedIn,
}

/// A provider an account signs in to, as it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderStands {
    /// Its id.
    pub id: String,
    /// Its name, as the person knows it.
    pub name: String,
    /// When its sign-in was refused, where it doesn't work now.
    pub refused_at: Option<String>,
    /// How it is paid for, where that is known.
    pub pays: Option<PaidBy>,
}

/// One status for several: signed in where any is, else unknown where any can't tell, else signed out.
pub fn any_of(statuses: &[SignInStatus]) -> SignInStatus {
    if statuses.contains(&SignInStatus::SignedIn) {
        SignInStatus::SignedIn
    } else if statuses.is_empty() || statuses.contains(&SignInStatus::Unknown) {
        SignInStatus::Unknown
    } else {
        SignInStatus::SignedOut
    }
}

/// A turn that said whether its provider's sign-in works.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    /// Its model.
    pub model: String,
    /// When it ended.
    pub ended_at: String,
    /// It was refused for its sign-in.
    pub refused: bool,
}

/// For each provider a model goes through, in the order they are met, when its latest turn that said whether its sign-in
/// works was refused, or none where it went through. `turns` are newest first; one cancelled or failed another way says
/// nothing, and isn't among them.
pub fn latest_refusals<'a>(
    turns: &'a [Turn],
    provider_of: impl Fn(&'a str) -> Option<&'a str>,
) -> Vec<(&'a str, Option<&'a str>)> {
    let mut latest: Vec<(&str, Option<&str>)> = Vec::new();
    for turn in turns {
        if let Some(id) = provider_of(&turn.model)
            && !latest.iter().any(|(known, _)| *known == id)
        {
            latest.push((id, turn.refused.then_some(turn.ended_at.as_str())));
        }
    }
    latest
}

/// What is known of one agent's accounts, for as long as it is the same agent.
struct Checks {
    agent: Arc<Agent>,
    lock: KeyedLock,
    known: Mutex<HashMap<String, Known>>,
}

/// A check as it was last made.
#[derive(Clone)]
struct Known {
    check: SignInCheck,
    at: i64,
    /// Which check it was, of all this launch made.
    mark: u64,
}

/// What an account's sign-in looked like when a refusal was first seen: another since means it was put right.
struct Refusal {
    at: String,
    connections: String,
}

struct Shared {
    base: Base,
    accounts: Accounts,
    copilot: CopilotAccounts,
    checking: Mutex<HashMap<String, Arc<Checks>>>,
    /// Checks of a command not run yet can each start a full agent's tree of processes: all callers share a budget.
    probes: Semaphore,
    /// The agents found signed in this launch.
    found: Mutex<HashSet<String>>,
    arrived: Listeners<SignedIn>,
    refusals: Mutex<HashMap<(String, String), Refusal>>,
    /// Since when the agent itself has said a provider's sign-in must be done again (OpenCode's `needs_auth`).
    needing: Mutex<HashMap<(String, String), String>>,
    /// How many checks were made.
    made: AtomicU64,
}

/// The sign-ins of every account. Cloning it shares it.
#[derive(Clone)]
pub struct SignIns(Arc<Shared>);

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SignIns {
    /// None checked yet.
    pub fn new(base: Base, accounts: Accounts, copilot: CopilotAccounts) -> Self {
        Self(Arc::new(Shared {
            base,
            accounts,
            copilot,
            checking: Mutex::default(),
            probes: Semaphore::new(2),
            found: Mutex::default(),
            arrived: Listeners::new(),
            refusals: Mutex::default(),
            needing: Mutex::default(),
            made: AtomicU64::default(),
        }))
    }

    /// The agent's sign-in, over its accounts; checked again if older than a minute, or when `recheck`. An agent left with no
    /// account, as when the person removed its last, is signed out: nothing of it can run. One whose accounts can't be read
    /// says nothing more than that it isn't known.
    pub async fn of(&self, agent_id: &str, recheck: bool) -> SignInStatus {
        let Ok(accounts) = self.0.accounts.of(agent_id).await else {
            return SignInStatus::Unknown;
        };
        if accounts.is_empty() {
            return SignInStatus::SignedOut;
        }
        let checks = join_all(accounts.iter().map(|one| self.account(one, recheck))).await;
        let statuses: Vec<SignInStatus> = checks.into_iter().map(|check| check.status).collect();
        any_of(&statuses)
    }

    /// The same as it was last known, starting nothing and waiting for none, however old; and whether a check would say no
    /// other yet. One never checked isn't known.
    pub async fn last(&self, agent_id: &str) -> (SignInStatus, bool) {
        let Ok(accounts) = self.0.accounts.of(agent_id).await else {
            return (SignInStatus::Unknown, false);
        };
        if accounts.is_empty() {
            return (SignInStatus::SignedOut, true);
        }
        let now = self.0.base.clock().now_millis();
        let checks = held(&self.0.checking).get(agent_id).cloned();
        let checks = checks.filter(|checks| self.0.base.agents.has(&checks.agent));
        let mut fresh = true;
        let mut status = |account: &Account| {
            let last = checks.as_ref().and_then(|checks| {
                let known = held(&checks.known);
                known.get(&account.id).map(|one| (one.check.status, one.at))
            });
            fresh &= last.is_some_and(|(_, at)| now - at < TTL.as_millis() as i64);
            last.map_or(SignInStatus::Unknown, |(status, _)| status)
        };
        let statuses: Vec<SignInStatus> = accounts.iter().map(&mut status).collect();
        (any_of(&statuses), fresh)
    }

    /// An account's sign-in, and how it is paid for.
    pub async fn account(&self, of: &Account, recheck: bool) -> SignInCheck {
        self.marked(of, recheck).await.0
    }

    /// The same, with which check it was: none where nothing was checked.
    pub(super) async fn marked(&self, of: &Account, recheck: bool) -> (SignInCheck, Option<u64>) {
        let Some(agent) = self.0.base.agents.find(&of.agent_id) else {
            return (unknown(), None);
        };
        let checks = {
            let mut checking = held(&self.0.checking);
            match checking.get(&of.agent_id) {
                Some(checks) if Arc::ptr_eq(&checks.agent, &agent) => checks.clone(),
                _ => {
                    let checks = Arc::new(Checks {
                        agent,
                        lock: KeyedLock::new(),
                        known: Mutex::default(),
                    });
                    checking.insert(of.agent_id.clone(), checks.clone());
                    checks
                }
            }
        };
        let check = self.check(of, recheck, &checks);
        checks.lock.with_lock(&of.id, check).await
    }

    /// Whether these are still the checks of the agent: one connected again has others.
    fn current(&self, agent_id: &str, checks: &Arc<Checks>) -> bool {
        let checking = held(&self.0.checking);
        checking
            .get(agent_id)
            .is_some_and(|now| Arc::ptr_eq(now, checks))
    }

    async fn check(
        &self,
        of: &Account,
        recheck: bool,
        checks: &Arc<Checks>,
    ) -> (SignInCheck, Option<u64>) {
        if !self.current(&of.agent_id, checks) {
            return (unknown(), None);
        }
        let base = &self.0.base;
        let last = held(&checks.known).get(&of.id).cloned();
        if let Some(known) = &last
            && !recheck
            && base.clock().now_millis() - known.at < TTL.as_millis() as i64
        {
            return (self.paid(of, known.check.clone()).await, Some(known.mark));
        }
        self.0.accounts.prepare(of).await;
        let checked = if checks.agent.native.is_some() {
            self.0.copilot.status(&of.id).await
        } else {
            let env = self.0.accounts.env(of);
            let probe = async {
                let _one = self.0.probes.acquire().await;
                sign_in_check(&checks.agent, &env, base.spawner.as_ref()).await
            };
            after_open(&base.after_open, probe).await
        };
        let at = base.clock().now_millis();
        // A replaced connection can't change the current reading or say a sign-in.
        if !self.current(&of.agent_id, checks) || !base.agents.has(&checks.agent) {
            return (unknown(), None);
        }
        let before = last.map(|known| known.check.status);
        let mark = self.0.made.fetch_add(1, Ordering::Relaxed);
        let known = Known {
            check: checked.clone(),
            at,
            mark,
        };
        held(&checks.known).insert(of.id.clone(), known);
        if checked.status == SignInStatus::SignedIn {
            let first = held(&self.0.found).insert(of.agent_id.clone());
            let how = match before {
                Some(SignInStatus::SignedOut) => Some(How::SignedIn),
                _ => first.then_some(How::Found),
            };
            if let Some(how) = how {
                let (agent_id, account_id) = (of.agent_id.clone(), of.id.clone());
                self.0.arrived.tell(SignedIn {
                    agent_id,
                    account_id,
                    how,
                });
            }
        }
        (self.paid(of, checked).await, Some(mark))
    }

    /// Paid by a plan where its status can't say, its plan is told by its sign-in, and a usage read found it and read the
    /// plan.
    async fn paid(&self, of: &Account, check: SignInCheck) -> SignInCheck {
        let told = check.paid_by.is_none()
            && check.status != SignInStatus::SignedOut
            && plan_pair_of(&of.agent_id)
                .is_some_and(|pair| pair.classification == Classification::Token);
        if !told {
            return check;
        }
        let id = of.id.clone();
        let read = self.0.base.reads.run(Lane::Interactive, move |connection| {
            first(
                connection,
                "SELECT 1 FROM plan_usage_readings WHERE account_id = ?1",
                [id],
                |_| Ok(()),
            )
        });
        match read.await {
            Ok(Some(())) => SignInCheck {
                paid_by: Some(PaidBy::Plan),
                ..check
            },
            _ => check,
        }
    }

    /// The last check without starting a command, even if it is old; none after the connection is forgotten.
    pub fn cached(&self, of: &Account) -> Option<SignInCheck> {
        self.cached_marked(of).map(|(check, _)| check)
    }

    /// The same, with which check it was.
    pub(super) fn cached_marked(&self, of: &Account) -> Option<(SignInCheck, u64)> {
        let checks = held(&self.0.checking).get(&of.agent_id).cloned()?;
        if !self.0.base.agents.has(&checks.agent) {
            return None;
        }
        let known = held(&checks.known);
        let known = known.get(&of.id)?;
        Some((known.check.clone(), known.mark))
    }

    /// Drops what is known of an agent's, and lets new checks go on without the old connection's.
    pub fn forget(&self, agent_id: &str) {
        held(&self.0.checking).remove(agent_id);
    }

    /// Each agent as it is found signed in, or signed in, from now on, in a queue of the listener's own.
    pub fn signed_in(&self) -> Listening<SignedIn> {
        self.0.arrived.listen()
    }

    /// For an agent whose providers each have a sign-in (OpenCode): the ones its listing has as signed in, and any whose last
    /// turn was refused, when. A refusal is let go when a later turn on the provider went through, or its sign-in changed
    /// since. None for any other agent.
    pub async fn providers(
        &self,
        of: &Account,
        check: &SignInCheck,
    ) -> Option<Vec<ProviderStands>> {
        let agent = self.0.base.agents.find(&of.agent_id)?;
        let spec = agent.sign_in.providers.as_ref()?;
        let turns = self.turns(of).await;
        let latest = latest_refusals(&turns, |model| spec.of(model));
        let listed = &check.providers;
        let refused = |id: &str| {
            let at = latest
                .iter()
                .find(|(known, _)| *known == id)
                .and_then(|(_, at)| *at);
            self.refused_at(&of.id, id, at, listed)
        };
        let now = iso_of_millis(self.0.base.clock().now_millis());
        let mut all: Vec<ProviderStands> = listed
            .iter()
            .map(|each| {
                // One the agent itself says needs signing in again counts as refused, from when it first said so.
                let needed = self.needed(&of.id, each, &now);
                ProviderStands {
                    id: each.id.clone(),
                    name: each.name.clone(),
                    refused_at: refused(&each.id).or(needed),
                    pays: each.pays,
                }
            })
            .collect();
        // One refused whose sign-in is gone from the listing is still one to sign in to, by the name the person knows.
        for (id, at) in &latest {
            let gone = !listed.iter().any(|each| each.id == *id);
            if gone && refused(id).is_some() {
                all.push(ProviderStands {
                    id: (*id).to_owned(),
                    name: spec.name(id).unwrap_or(id).to_owned(),
                    refused_at: at.map(str::to_owned),
                    pays: None,
                });
            }
        }
        Some(all)
    }

    /// The latest turns of an account's that said whether a provider's sign-in works; none where they can't be read. From the
    /// account's sessions to their turns (`CROSS JOIN` keeps that order), never every turn there is.
    async fn turns(&self, of: &Account) -> Vec<Turn> {
        let of = [of.agent_id.clone(), of.id.clone()];
        let read = self.0.base.reads.run(Lane::Interactive, move |connection| {
            rows(
                connection,
                "SELECT t.model, t.ended_at, t.error_class FROM provider_sessions s
            CROSS JOIN turn_deliveries t ON t.provider_session_id = s.id
            WHERE s.agent_id = ?1 AND s.account_id = ?2 AND t.model IS NOT NULL AND t.ended_at IS NOT NULL
              AND (t.error_class = 'auth_required' OR (t.error_class IS NULL AND t.state = 'completed'))
            ORDER BY t.ended_at DESC LIMIT 300",
                of,
                |row| {
                    Ok(Turn {
                        model: row.get(0)?,
                        ended_at: row.get(1)?,
                        refused: row.get::<_, Option<String>>(2)?.is_some(),
                    })
                },
            )
        });
        read.await.unwrap_or_default()
    }

    /// When a provider's sign-in was refused, unless it was put right since.
    fn refused_at(
        &self,
        account_id: &str,
        id: &str,
        at: Option<&str>,
        listed: &[Provider],
    ) -> Option<String> {
        let key = (account_id.to_owned(), id.to_owned());
        let mut refusals = held(&self.0.refusals);
        let Some(at) = at else {
            refusals.remove(&key);
            return None;
        };
        let connections = listed.iter().find(|each| each.id == id);
        let connections = connections.map_or("", |each| each.connections.as_str());
        match refusals.get(&key) {
            Some(seen) if seen.at == at => (seen.connections == connections).then(|| at.to_owned()),
            _ => {
                let refusal = Refusal {
                    at: at.to_owned(),
                    connections: connections.to_owned(),
                };
                refusals.insert(key, refusal);
                Some(at.to_owned())
            }
        }
    }

    /// Since when the agent says a provider needs signing in again, until it doesn't.
    fn needed(&self, account_id: &str, each: &Provider, now: &str) -> Option<String> {
        let key = (account_id.to_owned(), each.id.clone());
        let mut needing = held(&self.0.needing);
        if !each.needs_sign_in {
            needing.remove(&key);
            return None;
        }
        let since = needing.entry(key).or_insert_with(|| now.to_owned());
        Some(since.clone())
    }
}

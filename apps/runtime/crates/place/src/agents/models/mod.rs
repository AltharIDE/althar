//! The models each agent offers, and how hard each can be asked to think, in the agent's own names, as the person's accounts
//! have them, and what the person chose among them (docs/architecture/03; packages/runtime/src/agents/models).
//!
//! An agent says so in its session's settings, and what it offers changes with its version and with what its maker offers
//! that day, so Althar asks each agent once a launch (`probe`). Until it has said, the latest session it had says, for the
//! model it was on, and what it is on is always what that session was last set to. Once it has said, a model a session
//! offered in the day before or offers since is offered too. What can't be read is left empty; a picker offers the agent's
//! own default. An agent that couldn't say, as one asked before its sign-in is done, is asked again once it is found signed
//! in, and otherwise at a read a minute on.
//!
//! Each of an agent's accounts is asked on its own, in its own home, as its maker offers each plan its own models: the
//! agent's models are what any of its accounts offers, and `lacking` says which don't offer one, so a step on it runs on one
//! that does. An account added is asked at the next read, one signed in again is asked afresh, and one removed counts no
//! more. A session says what its account offers, but for the model it was put on: an agent lists that one whether its
//! account is offered it or not.

pub mod coordinator;
pub mod facts;
mod kept;
pub mod maker;
pub mod missed;
pub mod moves;
pub mod names;
pub mod offered;
pub mod preferences;
pub mod presets;
pub mod probe;
pub mod rooms;
pub mod usable;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_agents::connection::Connector;
use althar_agents::dates::iso;
use althar_agents::registry::Agent;
use althar_agents::sign_in::SignInStatus;
use althar_kit::background::Loop;
use althar_record::Lane;
use althar_rt_store::ActError;

use super::accounts::sign_ins::{How, SignIns, SignedIn};
use super::accounts::{Account, Accounts};
use super::installs::Installs;
use super::reaching::Reaches;
use super::{Base, off_thread};
use kept::{Later, latest, session_offer, with_later};
use offered::{AgentModels, Offered, images_in, is_model, merge_offers, models_of, settings_in};
use preferences::{agents_off, blocked_models, default_efforts};

/// How long after an agent couldn't say its models it is asked again, at the next read.
const ASK_AGAIN: Duration = Duration::from_secs(60);
/// How long after its sign-in was opened in Terminal an account is asked afresh at each check of its sign-in, in ms.
const SIGNING_IN: i64 = 15 * 60 * 1000;
/// How far before an agent's asking its sessions still say what it offers, where the asking got an older list, in ms.
const RECENT: i64 = 24 * 60 * 60 * 1000;
/// How long a model a start found gone from an account's list, after asking it again a while, stays out of what the account
/// offers, its sessions of the day before included, unless the account lists it again meanwhile, in ms.
const GONE_FOR: i64 = 60 * 60 * 1000;

/// What is known of an account's models this launch.
#[derive(Default)]
struct Known {
    /// Whose account it is; none once it was forgotten, until it is read again.
    agent: Option<String>,
    /// What asking it found: none where it hasn't been asked, or is being.
    asked: Option<Asked>,
    /// What one asked again after a start that failed said last, until it answers anew.
    stale: Option<Offered>,
    /// The models a start found gone from its list, with when.
    gone: HashMap<String, i64>,
    /// Which asking of it is under way, so forgetting it can't let stale work affect a newer one.
    asking: Option<u64>,
}

/// What asking an account found.
enum Asked {
    /// Nothing: it couldn't say, when.
    Failed(i64),
    /// What it offers.
    Said(Box<Said>),
}

/// What an account asked said.
#[derive(Clone)]
struct Said {
    /// What it offers.
    offered: Offered,
    /// What its sessions offered since.
    later: Later,
    /// Which asking it is.
    mark: u64,
}

#[derive(Default)]
struct State {
    accounts: HashMap<String, Known>,
    /// Each agent as it was last read: one connected again under its id is another.
    agents: HashMap<String, Arc<Agent>>,
    /// When each account's sign-in was opened in Terminal.
    terminal: HashMap<String, i64>,
    /// How many were asked.
    made: u64,
}

impl State {
    fn of_agent<'a>(&'a self, agent_id: &'a str) -> impl Iterator<Item = (&'a String, &'a Known)> {
        let accounts = self.accounts.iter();
        accounts.filter(move |(_, known)| known.agent.as_deref() == Some(agent_id))
    }

    fn ids_of(&self, agent_id: &str) -> Vec<String> {
        self.of_agent(agent_id).map(|(id, _)| id.clone()).collect()
    }

    /// Forgets what asking each of an agent's accounts found, and what its sessions offered since.
    fn forget_agent(&mut self, agent_id: &str) {
        for id in self.ids_of(agent_id) {
            self.accounts.remove(&id);
        }
    }

    /// Lets an agent's accounts that couldn't say be asked again; what one did say, or an asking under way, stays.
    fn forget_failures(&mut self, agent_id: &str) {
        for id in self.ids_of(agent_id) {
            if let Some(known) = self.accounts.get_mut(&id)
                && matches!(known.asked, Some(Asked::Failed(_)))
            {
                known.asked = None;
            }
        }
    }
}

/// Whether a start found the model gone from the account's list lately.
fn is_gone(gone: &HashMap<String, i64>, id: &str, now: i64) -> bool {
    gone.get(id).is_some_and(|at| now - at < GONE_FOR)
}

/// What the models stand on.
pub struct ModelsParts {
    /// The accounts.
    pub accounts: Accounts,
    /// Their sign-ins.
    pub sign_ins: SignIns,
    /// The programs here.
    pub installs: Installs,
    /// How an agent is reached.
    pub reaches: Arc<dyn Reaches>,
    /// Where it is connected to.
    pub connector: Connector,
}

struct Shared {
    base: Base,
    parts: ModelsParts,
    state: Mutex<State>,
}

/// The models of every agent. Cloning it shares it.
#[derive(Clone)]
pub struct Models(Arc<Shared>);

/// An account's asking under way: over, whatever became of it, once this is let go of.
struct Asking {
    models: Models,
    account_id: String,
    mark: u64,
}

impl Asking {
    /// What is known of the account, where this is still its asking.
    fn known<'a>(&self, state: &'a mut State) -> Option<&'a mut Known> {
        let known = state.accounts.get_mut(&self.account_id)?;
        (known.asking == Some(self.mark)).then_some(known)
    }

    fn is_wanted(&self) -> bool {
        self.known(&mut self.models.state()).is_some()
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        if let Some(known) = self.known(&mut self.models.state()) {
            known.asking = None;
        }
    }
}

/// How an account stands as it is read.
enum Stands {
    /// It said what it offers.
    Said(Box<Said>, HashMap<String, i64>),
    /// It has nothing newer to say than this.
    Last(Option<Offered>),
    /// It couldn't say.
    Failed,
    /// It hasn't been asked.
    Unasked(Option<Offered>),
}

impl Models {
    /// None asked yet.
    pub fn new(base: Base, parts: ModelsParts) -> Self {
        Self(Arc::new(Shared {
            base,
            parts,
            state: Mutex::default(),
        }))
    }

    /// From now on, while the runtime runs, an account found signed in is asked again: one asked before its sign-in was done
    /// said nothing, and is asked at the next read; one signed in again may be someone else's sign-in now, offered other
    /// models, and is asked afresh.
    pub fn begin(&self) {
        let arrivals = self.sign_ins().signed_in();
        let own = self.clone();
        let hearing = move |looping: Loop| async move {
            let hear = |SignedIn {
                            agent_id,
                            account_id,
                            how,
                        }| {
                let mut state = own.state();
                match how {
                    How::SignedIn => drop(state.accounts.remove(&account_id)),
                    How::Found => state.forget_failures(&agent_id),
                }
                std::future::ready(())
            };
            looping.stream(&arrivals, hear).await;
        };
        let base = self.base();
        (base.background).run::<_, _, ()>("Models.signedIn", &base.scope, hearing);
    }

    fn base(&self) -> &Base {
        &self.0.base
    }

    fn accounts(&self) -> &Accounts {
        &self.0.parts.accounts
    }

    fn sign_ins(&self) -> &SignIns {
        &self.0.parts.sign_ins
    }

    fn reaches(&self) -> &dyn Reaches {
        self.0.parts.reaches.as_ref()
    }

    fn connector(&self) -> &Connector {
        &self.0.parts.connector
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> i64 {
        self.base().clock().now_millis()
    }

    /// Every agent's models and efforts, as far as they are known, with the person's default efforts.
    pub async fn catalog(&self) -> Result<Vec<AgentModels>, ActError> {
        let off = self.base().reads.run(Lane::Interactive, agents_off).await?;
        let mut catalog = Vec::new();
        for agent in self.base().agents.all() {
            let is_off = off.contains(&agent.id);
            catalog.push(self.of(agent, is_off).await?);
        }
        Ok(catalog)
    }

    async fn of(&self, agent: Arc<Agent>, off: bool) -> Result<AgentModels, ActError> {
        let was = self.state().agents.insert(agent.id.clone(), agent.clone());
        if was.is_some_and(|was| !Arc::ptr_eq(&was, &agent)) {
            self.state().forget_agent(&agent.id);
        }
        let id = agent.id.clone();
        let read = self.base().reads.run(Lane::Interactive, move |connection| {
            Ok((
                default_efforts(connection, &id)?,
                blocked_models(connection, &id)?,
                latest(connection, &id)?,
            ))
        });
        let (defaults, blocked, latest) = read.await?;
        let made = |offered: Offered, probing: bool| AgentModels {
            agent_id: agent.id.clone(),
            models: offered.models,
            model: offered.model,
            effort: offered.effort,
            defaults,
            blocked,
            off,
            probing,
            images: offered.images,
        };
        // Its settings as the session started; what it is on now, as the person last set it.
        let seen = |latest: Option<kept::Latest>| match latest {
            None => Offered::default(),
            Some(latest) => {
                let settings = settings_in(&latest.config);
                Offered {
                    model: latest.model,
                    effort: latest.effort,
                    ..models_of(&agent, &settings, images_in(&latest.config))
                }
            }
        };
        // Turned off, it isn't started to ask what it offers: its latest session says, for its models' switches.
        if off {
            return Ok(made(seen(latest), false));
        }
        // Each of its accounts, in the person's order; one removed counts no more.
        let list = self.accounts().of(&agent.id).await?;
        {
            let mut state = self.state();
            for id in state.ids_of(&agent.id) {
                if !list.iter().any(|account| account.id == id) {
                    state.accounts.remove(&id);
                }
            }
        }
        let mut offers = Vec::new();
        for account in &list {
            offers.extend(self.offer_of(&agent, account).await?);
        }
        let asking = {
            let state = self.state();
            let asked = |account: &Account| {
                let known = state.accounts.get(&account.id);
                known.is_some_and(|known| known.asking.is_some())
            };
            list.iter().any(asked)
        };
        // What its accounts said when asked this launch is newer than any session before it.
        let Some(mut merged) = merge_offers(offers) else {
            // None has said yet: its latest session says until one does.
            return Ok(made(seen(latest), asking));
        };
        // What it is on, where an account still offers it; otherwise what the first account starts on.
        if let Some(latest) = latest
            && let Some(model) = latest.model
            && merged.models.iter().any(|one| one.id == model)
        {
            merged.model = Some(model);
            merged.effort = latest.effort;
        }
        Ok(made(merged, asking))
    }

    /// What one account offers, as far as it has said, less what a start found gone from its list lately: what it said when
    /// asked this launch, with what its sessions offered since; where it couldn't say, what its latest session offered; none
    /// where it hasn't yet, or has nothing to say. Not asked yet this launch, it is asked now, in the background, if the
    /// agent is installed and the account signed in. Whether it is signed in is its own command's to say, which takes seconds
    /// with the computer busy, so that is asked behind too: the read never waits on it.
    async fn offer_of(
        &self,
        agent: &Arc<Agent>,
        account: &Account,
    ) -> Result<Option<Offered>, ActError> {
        let offered = match self.stands(agent, account) {
            Stands::Last(last) => last,
            Stands::Unasked(last) => {
                let (installs, asked) = (self.0.parts.installs.clone(), agent.clone());
                if off_thread(move || installs.is_installed(&asked)).await {
                    self.asks(agent, account);
                }
                last
            }
            Stands::Failed => {
                let (agent, account) = (agent.clone(), account.clone());
                let offer = move |connection: &rusqlite::Connection| {
                    session_offer(connection, &agent, &account)
                };
                self.base().reads.run(Lane::Interactive, offer).await?
            }
            Stands::Said(said, gone) => {
                let Said {
                    offered: asked,
                    later,
                    mark,
                } = *said;
                let later = self.later(agent, account, later, mark, gone).await?;
                let news = later.models().iter();
                let extra = news.filter(|model| !asked.models.iter().any(|one| one.id == model.id));
                let mut models: Vec<_> = extra.cloned().collect();
                models.extend(asked.models);
                Some(Offered { models, ..asked })
            }
        };
        let now = self.now();
        let state = self.state();
        let gone = state.accounts.get(&account.id).map(|known| &known.gone);
        Ok(offered.map(|mut offer| {
            if let Some(gone) = gone {
                offer.models.retain(|model| !is_gone(gone, &model.id, now));
            }
            offer
        }))
    }

    fn stands(&self, agent: &Agent, account: &Account) -> Stands {
        let now = self.now();
        let mut state = self.state();
        let known = state.accounts.entry(account.id.clone()).or_default();
        known.agent = Some(agent.id.clone());
        let again = i64::try_from(ASK_AGAIN.as_millis()).unwrap_or(i64::MAX);
        // One that couldn't say is asked again once a while has passed.
        if matches!(known.asked, Some(Asked::Failed(at)) if now - at >= again) {
            known.asked = None;
        }
        // Asked again after a start that failed: what it said last, until it answers anew.
        let last = known.stale.clone();
        match &known.asked {
            // One that couldn't say: what its latest session offered, rather than nothing, as one account's failing mustn't
            // hide a model only it offers while another's list shows as complete.
            Some(Asked::Failed(_)) if last.is_none() => Stands::Failed,
            Some(Asked::Failed(_)) => Stands::Last(last),
            Some(Asked::Said(said)) => Stands::Said(said.clone(), known.gone.clone()),
            None if known.asking.is_some() => Stands::Last(last),
            None => Stands::Unasked(last),
        }
    }

    /// What an account's sessions offered since it was asked, read on from where it was and kept.
    async fn later(
        &self,
        agent: &Arc<Agent>,
        account: &Account,
        later: Later,
        mark: u64,
        gone: HashMap<String, i64>,
    ) -> Result<Later, ActError> {
        let (agent, of, was) = (agent.clone(), account.clone(), gone.clone());
        let read = self.base().reads.run(Lane::Interactive, move |connection| {
            with_later(connection, &agent, &of, later, &gone)
        });
        let (later, again) = read.await?;
        let mut state = self.state();
        if let Some(known) = state.accounts.get_mut(&account.id) {
            for id in again {
                if known.gone.get(&id) == was.get(&id) {
                    known.gone.remove(&id);
                }
            }
            // Unless it was asked again meanwhile, or forgotten.
            if let Some(Asked::Said(said)) = &mut known.asked
                && said.mark == mark
            {
                said.later = later.clone();
            }
        }
        Ok(later)
    }

    /// Asks an account behind, where it isn't being asked already.
    fn asks(&self, agent: &Arc<Agent>, account: &Account) {
        let asking = {
            let mut state = self.state();
            state.made += 1;
            let mark = state.made;
            let Some(known) = state.accounts.get_mut(&account.id) else {
                return;
            };
            if known.asking.is_some() || known.asked.is_some() {
                return;
            }
            known.asking = Some(mark);
            Asking {
                models: self.clone(),
                account_id: account.id.clone(),
                mark,
            }
        };
        let (own, agent, account) = (self.clone(), agent.clone(), account.clone());
        let base = self.base();
        let probing = async move { own.asked(&agent, &account, asking).await };
        // Its sign-in is checked first, which waits for the first screen.
        let gate = base.after_open.clone();
        (base.background).after_open("Models.probe", &base.scope, gate, probing);
    }

    async fn asked(&self, agent: &Arc<Agent>, account: &Account, asking: Asking) {
        let signed = self.sign_ins().account(account, false).await;
        if !asking.is_wanted() {
            return;
        }
        let at = self.now();
        // One signed out counts as one that couldn't say, asked again a while on or once it is found signed in.
        let found = match signed.status {
            SignInStatus::SignedOut => None,
            _ => self.probe(agent, account).await,
        };
        let now = self.now();
        let mut state = self.state();
        let Some(known) = asking.known(&mut state) else {
            return;
        };
        known.asked = Some(match found {
            None => Asked::Failed(now),
            Some(offered) => {
                known.stale = None;
                // A model it lists again is no longer gone.
                known
                    .gone
                    .retain(|id, _| !offered.models.iter().any(|model| model.id == *id));
                // Sessions of the day before it was asked count too, and those since: one may have reached the maker the
                // asking couldn't.
                let from = iso(at - RECENT).unwrap_or_default();
                Asked::Said(Box::new(Said {
                    offered,
                    later: Later::since(from),
                    mark: asking.mark,
                }))
            }
        });
        known.asking = None;
        drop(state);
    }

    /// Forgets what asking an agent found, as when it is newly installed: it is asked again, and an asking still under way
    /// counts for nothing.
    pub fn forget(&self, agent_id: &str) {
        self.sign_ins().forget(agent_id);
        self.state().forget_agent(agent_id);
    }

    /// Forgets what asking one account found, as when it is signed in again or removed: it is asked again at the next read.
    pub fn forget_account(&self, account_id: &str) {
        self.state().accounts.remove(account_id);
    }

    /// An account being signed in in Terminal, where Althar can't see the sign-in end: for a while, each time its sign-in is
    /// checked again, as the window does coming back to the front, it is asked afresh, so the new sign-in's models take the
    /// place of the old one's, even where it was signed in all along.
    pub fn signing_in(&self, account_id: &str) {
        let now = self.now();
        let mut state = self.state();
        state.terminal.insert(account_id.to_owned(), now);
        state.accounts.remove(account_id);
    }

    /// The account's sign-in was checked again: asked afresh, where it is being signed in in Terminal.
    pub fn sign_in_checked(&self, account_id: &str) {
        let now = self.now();
        let mut state = self.state();
        let Some(opened) = state.terminal.get(account_id) else {
            return;
        };
        if now - opened > SIGNING_IN {
            state.terminal.remove(account_id);
        } else if (state.accounts.get(account_id)).is_none_or(|known| known.asking.is_none()) {
            // Not while it is being asked: that asking reads the sign-in as it is now.
            state.accounts.remove(account_id);
        }
    }

    /// The accounts of the agent known not to offer a model, by its id, or its id and name (`gpt-6.2-sol GPT-6.2 Sol`): those
    /// that said what they offer this launch, without it. One not asked yet, or that couldn't say, isn't known not to.
    pub fn lacking(&self, agent_id: &str, model: &str) -> HashSet<String> {
        let now = self.now();
        let state = self.state();
        let lacks = |known: &Known| {
            let mut gone = known.gone.keys();
            if gone.any(|id| is_model(model, id) && is_gone(&known.gone, id, now)) {
                return true;
            }
            let Some(Asked::Said(said)) = &known.asked else {
                return false;
            };
            let mut offers = said.offered.models.iter().chain(said.later.models());
            !offers.any(|one| is_model(model, &one.id))
        };
        let accounts = state.of_agent(agent_id).filter(|(_, known)| lacks(known));
        accounts.map(|(id, _)| id.clone()).collect()
    }

    /// Asks an agent again, as after a start that failed: its sign-in is checked afresh and its models asked again, in the
    /// background. What it said last stays until it answers, so its models keep their names meanwhile.
    pub fn refresh(&self, agent_id: &str) {
        self.sign_ins().forget(agent_id);
        let mut state = self.state();
        for id in state.ids_of(agent_id) {
            let Some(known) = state.accounts.remove(&id) else {
                continue;
            };
            let stale = match known.asked {
                Some(Asked::Said(said)) => Some(said.offered),
                _ => known.stale,
            };
            let kept = Known {
                stale,
                gone: known.gone,
                ..Known::default()
            };
            state.accounts.insert(id, kept);
        }
    }

    /// A start found the account no longer lists the model, after asking it again a while: it is left out of what the
    /// account offers, its sessions' lists included, until the account lists it again or a while passes.
    pub fn gone(&self, account_id: &str, model: &str) {
        let now = self.now();
        let mut state = self.state();
        let known = state.accounts.entry(account_id.to_owned()).or_default();
        known.gone.insert(model.to_owned(), now);
    }
}

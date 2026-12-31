//! Signing an agent's account in inside Althar (ADR-012; packages/runtime/src/agents/accounts/accountSignIns.ts), rather than
//! in a terminal: the agent's own login, run in the account's home, with what it says kept for the window to read. The
//! window asks how one stands while it shows it; a code pasted in the window goes to the agent; leaving it stops the agent's
//! login. Once done, the account's sign-in is checked again, so every screen shows it.
//!
//! Codex's login waits on one port for the browser, so an agent signs in one account at a time: starting another stops the
//! one before.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::processes::Processes;
use althar_agents::registry::{Agent, SignInWay};
use althar_agents::sign_in::{
    OpenPage, SignInEvent, SignInEvents, SignInFlow, SignInOptions, SignIns as Logins,
    open_sign_in_proxy,
};
use althar_kit::background::Work;
use althar_kit::clock::iso_of_millis;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;

use super::copilot::{CopilotAccounts, NotSignedInHere};
use super::{Account, Accounts, sign_in_host};
use crate::agents::Base;

/// How a sign-in stands, as the window shows it.
#[derive(Clone, PartialEq, Eq)]
pub enum Stands {
    /// Its program is starting.
    Starting,
    /// Waiting on the browser.
    Browser {
        /// Opens it elsewhere.
        link: Option<String>,
        /// Whether a code the page shows can be pasted.
        paste: bool,
        /// Why the last one wasn't taken, in the agent's words.
        refused: Option<String>,
    },
    /// Waiting on a code typed on a page, on any device.
    Device {
        /// The code.
        code: String,
        /// The page.
        page: String,
        /// Until when the code is good.
        expires_at: String,
    },
    /// Signed in.
    Done {
        /// Who as, where the agent says.
        who: Option<String>,
        /// On what plan, where it says.
        plan: Option<String>,
    },
    /// Stopped, for this.
    Failed(String),
}

/// What there is to do once an account's sign-in changed: signed in again, it may be someone else's, offered other models,
/// so its models are asked afresh, its sign-in is checked again, and plan usage told again with it, so a warning that the
/// old sign-in was ending goes at once (DEV-196).
pub type Changed = Arc<dyn Fn(Account) -> BoxFuture<'static, ()> + Send + Sync>;

/// What stops a sign-in.
enum Running {
    /// The agent's own login.
    Login(SignInFlow),
    /// Copilot's, which Althar runs itself: none before it has started.
    Own(Option<Work<()>>),
}

struct Flow {
    agent_id: String,
    stands: Stands,
    running: Running,
}

impl Drop for Flow {
    fn drop(&mut self) {
        match &self.running {
            Running::Login(login) => login.cancel(),
            Running::Own(Some(work)) => work.interrupt(),
            Running::Own(None) => {}
        }
    }
}

#[derive(Default)]
struct Flows {
    under_way: HashMap<String, Flow>,
    made: u64,
}

struct Shared {
    base: Base,
    accounts: Accounts,
    copilot: CopilotAccounts,
    logins: Logins,
    open: Option<OpenPage>,
    changed: Changed,
    flows: Mutex<Flows>,
}

/// The sign-ins under way. Cloning it shares it.
#[derive(Clone)]
pub struct AccountSignIns(Arc<Shared>);

/// The agent signs in no way Althar can run itself, or not this one (`NoSignInHere`): the window offers none such, so it has
/// no words of its own.
fn no_sign_in_here(account: &Account, way: &str) -> ActError {
    tracing::warn!(
        agent = account.agent_id,
        way,
        "No such sign-in inside Althar"
    );
    ActError::Read(ReadError::Refused {
        by: "NoSignInHere",
        words: "Althar's runtime couldn't do that. Its log has the details.".to_owned(),
    })
}

fn way_word(way: SignInWay) -> &'static str {
    match way {
        SignInWay::Browser => "browser",
        SignInWay::Device => "device",
    }
}

/// `number.toString(36)`.
pub(crate) fn base_36(mut number: u64) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((number % 36) as u32, 36).unwrap_or('0'));
        number /= 36;
        if number == 0 {
            return digits.into_iter().rev().collect();
        }
    }
}

impl AccountSignIns {
    /// None under way. `open` opens a page in the person's browser, where Althar can.
    pub fn new(
        base: Base,
        accounts: Accounts,
        copilot: CopilotAccounts,
        processes: &Processes,
        open: Option<OpenPage>,
        changed: Changed,
    ) -> Self {
        let logins = Logins::new(processes, base.spawner.clone());
        Self(Arc::new(Shared {
            base,
            accounts,
            copilot,
            logins,
            open,
            changed,
            flows: Mutex::default(),
        }))
    }

    fn flows(&self) -> MutexGuard<'_, Flows> {
        self.0.flows.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Moves a flow still under way on: nothing where it was left.
    fn stand(&self, flow_id: &str, stands: Stands) {
        if let Some(flow) = self.flows().under_way.get_mut(flow_id) {
            flow.stands = stands;
        }
    }

    /// Starts the account's sign-in, this way, at the host the person names where it is Copilot's: its id, to ask how it
    /// stands.
    pub async fn start(
        &self,
        account_id: &str,
        way: SignInWay,
        host: Option<&str>,
    ) -> Result<(String, Stands), ActError> {
        let account = self.0.accounts.get(account_id).await?;
        let agent = self.0.base.agents.get(&account.agent_id)?;
        let native = agent.native.is_some();
        let host = match host {
            None => None,
            Some(input) => match sign_in_host(input) {
                Some(host) if native => Some(host),
                _ => {
                    let way = "Use a GitHub Enterprise hostname or HTTPS address.";
                    return Err(no_sign_in_here(&account, way));
                }
            },
        };
        self.0.accounts.prepare(&account).await;
        let flow_id = {
            let mut flows = self.flows();
            // One at a time per agent: a new one stops the one before.
            flows
                .under_way
                .retain(|_, flow| flow.agent_id != account.agent_id);
            flows.made += 1;
            let now = u64::try_from(self.0.base.clock().now_millis()).unwrap_or(0);
            format!("signin_{}_{}", base_36(now), flows.made)
        };
        if native {
            if way != SignInWay::Browser {
                return Err(no_sign_in_here(&account, way_word(way)));
            }
            self.start_own(&flow_id, account, host);
        } else {
            self.start_login(&flow_id, &agent, account, way).await?;
        }
        Ok((flow_id, Stands::Starting))
    }

    fn keep(&self, flow_id: &str, account: &Account, running: Running) {
        let flow = Flow {
            agent_id: account.agent_id.clone(),
            stands: Stands::Starting,
            running,
        };
        self.flows().under_way.insert(flow_id.to_owned(), flow);
    }

    /// Copilot's, by a code, which Althar runs itself.
    fn start_own(&self, flow_id: &str, account: Account, host: Option<String>) {
        self.keep(flow_id, &account, Running::Own(None));
        let (own, id) = (self.clone(), flow_id.to_owned());
        let signing = async move {
            let show = |challenge: super::copilot::Challenge| {
                let there = own.flows().under_way.contains_key(&id);
                if there && let Some(open) = &own.0.open {
                    open(&challenge.page);
                }
                own.stand(
                    &id,
                    Stands::Device {
                        code: challenge.code,
                        page: challenge.page,
                        expires_at: challenge.expires_at,
                    },
                );
            };
            let signed_in = own.0.copilot.sign_in(&account.id, host.as_deref(), show);
            let stands = match signed_in.await {
                Ok(()) => {
                    (own.0.changed)(account).await;
                    Stands::Done {
                        who: None,
                        plan: Some("Copilot subscription".to_owned()),
                    }
                }
                Err(NotSignedInHere::Failed(words)) => Stands::Failed(words),
                Err(NotSignedInHere::Unkept(why)) if why.keyring => Stands::Failed(why.reason),
                Err(NotSignedInHere::Unkept(_)) => Stands::Failed(
                    "Althar could not keep this sign-in securely. Try again.".to_owned(),
                ),
            };
            own.stand(&id, stands);
        };
        let base = &self.0.base;
        let work = (base.background).fork("AccountSignIns.copilot", &base.scope, signing);
        // Left already, it is stopped as it is let go of here.
        match self.flows().under_way.get_mut(flow_id) {
            Some(flow) => flow.running = Running::Own(Some(work)),
            None => work.interrupt(),
        }
    }

    /// The agent's own login, run in the account's home.
    async fn start_login(
        &self,
        flow_id: &str,
        agent: &Arc<Agent>,
        account: Account,
        way: SignInWay,
    ) -> Result<(), ActError> {
        let base = &self.0.base;
        // Codex's login on macOS goes out through a proxy of its own that finds addresses itself: a system resolver that
        // stalls on a name can't fail the token exchange that ends it.
        let proxy = open_sign_in_proxy(agent, &base.background, base.spawner.as_ref()).await;
        let options = SignInOptions {
            home: self.0.accounts.env(&account),
            open: self.0.open.clone(),
            ..SignInOptions::new(way)
        };
        let started = self.0.logins.start(agent, options, proxy);
        let Ok(Some((login, events))) = started else {
            return Err(no_sign_in_here(&account, way_word(way)));
        };
        self.keep(flow_id, &account, Running::Login(login));
        let following = self.clone().follow(flow_id.to_owned(), account, events);
        (base.background).fork("AccountSignIns.follow", &base.scope, following);
        Ok(())
    }

    /// Keeps what an agent's login says, until it is over.
    async fn follow(self, flow_id: String, account: Account, mut events: SignInEvents) {
        while let Some(event) = events.recv().await {
            // One left says nothing more, and nothing follows from it.
            if !self.flows().under_way.contains_key(&flow_id) {
                return;
            }
            let stands = match event {
                SignInEvent::Browser { link, paste } => Stands::Browser {
                    link,
                    paste,
                    refused: None,
                },
                SignInEvent::Refused { message } => {
                    let mut flows = self.flows();
                    if let Some(flow) = flows.under_way.get_mut(&flow_id)
                        && let Stands::Browser { refused, .. } = &mut flow.stands
                    {
                        *refused = Some(message);
                    }
                    continue;
                }
                SignInEvent::Device {
                    code,
                    page,
                    minutes,
                } => {
                    let now = self.0.base.clock().now_millis();
                    Stands::Device {
                        code,
                        page,
                        expires_at: iso_of_millis(now + i64::from(minutes) * 60_000),
                    }
                }
                SignInEvent::Failed { message, detail } => {
                    // The person reads the short line; what the agent said goes to the log.
                    let error = detail.as_deref().unwrap_or(&message);
                    let agent = &account.agent_id;
                    tracing::warn!(agent, account = account.id, error, "A sign-in failed");
                    Stands::Failed(message)
                }
                SignInEvent::Done { who, plan } => {
                    // Checked again, so every screen shows it, before the window hears it.
                    (self.0.changed)(account.clone()).await;
                    Stands::Done { who, plan }
                }
            };
            self.stand(&flow_id, stands);
        }
    }

    /// How one stands; a sign-in not known is one that was left.
    pub fn get(&self, flow_id: &str) -> Stands {
        let flows = self.flows();
        let flow = flows.under_way.get(flow_id);
        flow.map_or_else(
            || Stands::Failed("This sign-in was left.".to_owned()),
            |flow| flow.stands.clone(),
        )
    }

    /// A code the browser's page showed, for the agent.
    pub fn paste(&self, flow_id: &str, code: &str) {
        let mut flows = self.flows();
        let Some(flow) = flows.under_way.get_mut(flow_id) else {
            return;
        };
        if let Stands::Browser { refused, .. } = &mut flow.stands {
            *refused = None;
        }
        if let Running::Login(login) = &flow.running {
            login.paste(code);
        }
    }

    /// Leaves one: its program stops.
    pub fn cancel(&self, flow_id: &str) {
        self.flows().under_way.remove(flow_id);
    }

    /// Stops every one under way, as the runtime stops, and waits until each has gone.
    pub async fn close(&self) {
        self.flows().under_way.clear();
        self.0.logins.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::base_36;

    #[test]
    fn writes_a_number_in_base_36_as_javascript_does() {
        assert_eq!(
            [0, 35, 36, 1_796_126_400_000].map(base_36),
            ["0", "z", "10", "mx4na800"]
        );
    }
}

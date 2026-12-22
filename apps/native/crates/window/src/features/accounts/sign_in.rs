//! Signing an agent's account in (the renderer's `features/accounts/useAccountSignIn.ts`, ADR-012): a new one, or one
//! again. Where the agent lets it, Althar runs its own login itself: the browser, which comes back by itself, with a code
//! to paste where it can't; or a one-time code to type on another device. The runtime says how it stands, asked every
//! second while it shows. Any agent can still sign in with its own command in Terminal, which Althar checks when the
//! person comes back to the window or asks.
//!
//! A new account is made as the sign-in starts, under a name for now, and named by the person once it is signed in;
//! leaving before then removes it. One a switcher already signed in is added as it is, and named the same way.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::{Failed, HERE, command_id};
use althar_contract::{
    AccountSignInState, AccountStatus, AccountStatusPaidBy, AccountStatusProviderPays,
    AddAccountPayload, AgentStatusWay, CancelAccountSignInPayload, FindAccountsPayload,
    FoundAccount, GetAccountSignInPayload, Lane, PasteAccountSignInCodePayload,
    RemoveAccountPayload, RenameAccountPayload, SignIn, SignInAccountPayload,
    StartAccountSignInPayload, calls,
};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use jiff::Timestamp;

use crate::features::start::model::StartModel;
use crate::host::{Hosted, PickFor};
use crate::model::{Scope, State, Task};
use crate::shared::models::agents::{sign_in_words_of, ways_from};

/// How often a sign-in Althar runs is asked how it stands, in milliseconds.
const POLL: u64 = 1_000;

/// A way to sign an account in, of those offered here (keys and the provider's console aren't yet).
// kit: foundations/vocabulary::SignInWay once the kit is a dependency without GPUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Browser,
    Code,
    Terminal,
    Folder,
}

/// Where a sign-in stands.
// kit: setup/AccountSignInStep once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Choose {
        enterprise: Option<String>,
        error: Option<String>,
    },
    Browser {
        host: String,
        link: Option<String>,
        paste: bool,
        paste_error: Option<String>,
    },
    Terminal {
        line: String,
        opened: bool,
        not_yet: bool,
        /// An agent that answered something Althar couldn't read isn't "not signed in yet": it says so.
        unclear: bool,
        checking: bool,
    },
    Code {
        code: String,
        page: String,
        lasts: String,
        opened: bool,
    },
    Folders,
    Checking,
    Named {
        name: String,
        who: Option<String>,
        paid: Option<String>,
        saving: bool,
    },
    Failed {
        said: String,
    },
}

const CHOOSE: Step = Step::Choose {
    enterprise: None,
    error: None,
};

/// Terminal opening for the agent's sign-in, until the runtime says it has.
fn opening() -> Step {
    terminal_at(String::new(), true)
}

fn terminal_at(line: String, opened: bool) -> Step {
    Step::Terminal {
        line,
        opened,
        not_yet: false,
        unclear: false,
        checking: false,
    }
}

/// A sign-in under way: whose, which account, and where it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flow {
    pub agent_id: String,
    /// The account signing in again; none for a new one.
    pub again: Option<String>,
    /// The new account, once it is made.
    pub made: Option<String>,
    pub step: Step,
    /// Keep the selected enterprise address while recovering from a failed sign-in.
    enterprise_host: Option<String>,
    /// When the agents were read as Terminal opened: a later read that still finds the account signed out says so.
    since: u64,
    /// The runtime's sign-in under way, while Althar runs the agent's login.
    flow_id: Option<String>,
    /// The new account's name, as it was made.
    name: Option<String>,
}

impl Flow {
    fn new(agent_id: &str, again: Option<&str>, step: Step) -> Flow {
        Flow {
            agent_id: agent_id.to_owned(),
            again: again.map(str::to_owned),
            made: None,
            step,
            enterprise_host: None,
            since: 0,
            flow_id: None,
            name: None,
        }
    }

    fn account(&self) -> Option<&String> {
        self.again.as_ref().or(self.made.as_ref())
    }
}

#[derive(Default)]
struct Inner {
    flow: Option<Flow>,
    found: Vec<FoundAccount>,
    /// Each sign-in started; an answer for one already left is dropped.
    token: u64,
    /// An account the person kept by naming it: never removed by leaving, however soon after.
    kept: Option<String>,
    /// The agents' reads, as this last looked at them.
    seen: u64,
}

impl Inner {
    /// Moves the sign-in on, where `mine` is still the one under way.
    fn change(&mut self, mine: u64, change: impl FnOnce(&mut Flow)) -> bool {
        match &mut self.flow {
            Some(flow) if self.token == mine => {
                change(flow);
                true
            }
            _ => false,
        }
    }
}

/// Signed in, as the agent says: one that can't tell (OpenCode with no sign-in yet, or a check that failed) isn't.
fn signed_in(account: &AccountStatus) -> bool {
    account.sign_in == SignIn::SignedIn
}

/// How a sign-in is paid for, as the account's line says it.
fn paid_words(plan: bool) -> &'static str {
    let accounts = &words().kit.setup.accounts;
    if plan { accounts.plan } else { accounts.key }
}

/// A signed-in account, to name: what pays for it, when the agent says; for an agent with a sign-in per provider
/// (OpenCode), each provider it can place, as Settings says them (OpenCode Go on a plan), not the account's one word.
fn naming(account: &AccountStatus) -> Step {
    let t = &words().app.settings.account_sign_in;
    let placed: Vec<String> = account
        .providers
        .iter()
        .flatten()
        .filter_map(|provider| {
            let plan = provider.pays.as_ref()? == &AccountStatusProviderPays::Plan;
            Some(t.provider_paid(&provider.name, paid_words(plan)))
        })
        .collect();
    let paid = if !placed.is_empty() {
        Some(placed.join(" · "))
    } else if account.providers.is_some() {
        None
    } else {
        match account.paid_by {
            AccountStatusPaidBy::Plan => Some(paid_words(true).to_owned()),
            AccountStatusPaidBy::Key => Some(paid_words(false).to_owned()),
            _ => None,
        }
    };
    Step::Named {
        name: account.name.clone(),
        who: None,
        paid,
        saving: false,
    }
}

/// A page as the person reads it: its host and path.
fn page_of(url: &str) -> String {
    let url = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    url.strip_suffix('/').unwrap_or(url).to_owned()
}

/// How long a code still works, as the person reads it.
fn lasts_of(expires_at: &str, now: Timestamp) -> String {
    let left = expires_at.parse::<Timestamp>().map_or(0., |at| {
        (at.as_millisecond() - now.as_millisecond()) as f64 / 60_000.
    });
    words()
        .app
        .settings
        .account_sign_in
        .minutes(left.round().max(1.))
}

/// A company's own GitHub, as it's typed: its host, or none where it isn't one (`signInHost`).
pub fn sign_in_host(input: &str) -> Option<String> {
    let typed = input.trim();
    let rest = match typed.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
        Some(_) => return None,
        None => typed,
    };
    let host = rest.strip_suffix('/').unwrap_or(rest).to_lowercase();
    let host = host.strip_suffix(":443").unwrap_or(&host).to_owned();
    let labelled = host.split('.').all(|label| {
        !label.is_empty()
            && label
                .chars()
                .all(|letter| letter.is_alphanumeric() || letter == '-' || letter == '_')
    });
    (host.contains('.') && labelled).then_some(host)
}

/// The runtime's login as it stands, in the sign-in's line; none where the sign-in is over.
fn moved(flow: &Flow, state: AccountSignInState, now: Timestamp) -> Option<Flow> {
    let next = match state {
        AccountSignInState::Starting(_) => return Some(flow.clone()),
        AccountSignInState::Browser(state) => Flow {
            step: Step::Browser {
                host: sign_in_words_of(&flow.agent_id).1.to_owned(),
                link: state.link,
                paste: state.paste,
                paste_error: state.refused,
            },
            ..flow.clone()
        },
        AccountSignInState::Device(state) => Flow {
            step: Step::Code {
                code: state.code,
                page: page_of(&state.page),
                lasts: lasts_of(&state.expires_at, now),
                opened: matches!(flow.step, Step::Code { opened: true, .. }),
            },
            ..flow.clone()
        },
        AccountSignInState::Failed(state) => Flow {
            flow_id: None,
            step: Step::Failed {
                said: state.message,
            },
            ..flow.clone()
        },
        // Signed in again: back to its line. A new one: named, as who it signed in as.
        AccountSignInState::Done(_) if flow.again.is_some() => return None,
        AccountSignInState::Done(state) => Flow {
            flow_id: None,
            step: Step::Named {
                name: match &flow.step {
                    Step::Named { name, .. } => name.clone(),
                    _ => flow.name.clone().unwrap_or_default(),
                },
                who: state.who,
                paid: state.plan,
                saving: false,
            },
            ..flow.clone()
        },
    };
    Some(next)
}

pub struct AccountSignIn {
    start: Rc<StartModel>,
    host: Hosted,
    scope: Scope,
    inner: State<Inner>,
    polling: Rc<RefCell<Option<Task>>>,
}

impl AccountSignIn {
    pub fn new(start: Rc<StartModel>, host: Hosted, scope: &Scope) -> Rc<AccountSignIn> {
        Rc::new(AccountSignIn {
            start,
            host,
            scope: scope.clone(),
            inner: State::new(Inner::default(), scope),
            polling: Rc::new(RefCell::new(None)),
        })
    }

    /// Whether the agents are on another computer's workspace, where no folder of this one's can be chosen.
    pub fn remote(&self) -> bool {
        self.start.workspace().id != HERE
    }

    /// The sign-in under way.
    pub fn signing_in(&self) -> Option<Flow> {
        self.inner.get().flow.clone()
    }

    /// Folders account switchers keep the agent's accounts in, as last looked for.
    pub fn found(&self) -> Vec<FoundAccount> {
        self.inner.get().found.clone()
    }

    /// The agents may have been read again: an account that signed in in Terminal moves on, and one still signed out says
    /// so. Called as the screen draws.
    pub fn look(&self) {
        let checked = self.start.checked();
        let (seen, flow) = self.inner.read(|inner| (inner.seen, inner.flow.clone()));
        if seen == checked {
            return;
        }
        let next = flow
            .as_ref()
            .and_then(|flow| self.after_terminal(flow, checked));
        self.inner.update_if(|inner| {
            inner.seen = checked;
            match next {
                Some(next) => {
                    inner.flow = next;
                    true
                }
                None => false,
            }
        });
    }

    /// Where a sign-in in Terminal goes on a read since it opened: none where it stays as it is.
    fn after_terminal(&self, flow: &Flow, checked: u64) -> Option<Option<Flow>> {
        let Step::Terminal {
            line,
            opened,
            not_yet,
            unclear,
            checking,
        } = &flow.step
        else {
            return None;
        };
        if flow.flow_id.is_some() || checked <= flow.since {
            return None;
        }
        let id = flow.account()?;
        let agent = self.start.agent(&flow.agent_id)?;
        let account = agent.accounts.iter().find(|one| one.id == *id)?;
        if signed_in(account) {
            return Some(flow.again.is_none().then(|| Flow {
                step: naming(account),
                ..flow.clone()
            }));
        }
        let cant_tell = account.sign_in == SignIn::Unknown;
        (!not_yet || *unclear != cant_tell).then(|| {
            Some(Flow {
                step: Step::Terminal {
                    line: line.clone(),
                    opened: *opened,
                    not_yet: true,
                    unclear: cant_tell,
                    checking: *checking,
                },
                ..flow.clone()
            })
        })
    }

    fn token(&self) -> u64 {
        self.inner.get().token
    }

    /// A new account's name until the person gives it one.
    fn fresh(&self, agent_id: &str) -> String {
        let accounts = self
            .start
            .agent(agent_id)
            .map_or(0, |agent| agent.accounts.len());
        words()
            .app
            .settings
            .account_sign_in
            .new_name((accounts + 1) as f64)
    }

    /// Stops the runtime's login, where one is under way.
    fn cancel_login(&self, flow_id: Option<String>) {
        self.polling.borrow_mut().take();
        if let Some(flow_id) = flow_id {
            stop_login(&self.start, &self.scope, flow_id);
        }
    }

    /// Stops what the sign-in under way began: the agent's login, and the account made for it.
    fn leave(&self) -> u64 {
        let (flow, kept) = self.inner.update(|inner| {
            inner.token += 1;
            (inner.flow.take(), inner.kept.take())
        });
        if let Some(flow) = flow {
            self.cancel_login(flow.flow_id);
            if let Some(made) = flow.made
                && Some(&made) != kept.as_ref()
            {
                forget(&self.start, &self.scope, made);
            }
        }
        self.token()
    }

    pub fn cancel(&self) {
        self.leave();
    }

    /// Starts adding an account to the agent.
    pub fn add(&self, agent_id: &str) {
        let mine = self.leave();
        let flow = Flow::new(agent_id, None, CHOOSE);
        self.inner.update(|inner| {
            inner.flow = Some(flow);
            inner.found.clear();
        });
        let looking =
            self.start
                .workspace()
                .calls()
                .call::<calls::FindAccounts>(FindAccountsPayload {
                    agent_id: agent_id.to_owned(),
                    ..Default::default()
                });
        let inner = self.inner.clone();
        self.scope.detach(async move {
            if let Ok(places) = looking.await {
                inner.update_if(|inner| {
                    let still = inner.token == mine;
                    if still {
                        inner.found = places.found;
                    }
                    still
                });
            }
        });
    }

    /// Signs one of its accounts in again: its ways in, or Terminal at once where Althar has none.
    pub fn again(self: &Rc<Self>, agent_id: &str, account_id: &str) {
        let mine = self.leave();
        let agent = self.start.agent(agent_id);
        // Where Althar runs the agent's login, its ways (from another computer's workspace, those that can finish from
        // here); elsewhere, Terminal at once.
        let ways = agent
            .as_ref()
            .is_some_and(|agent| !ways_from(agent, self.remote()).is_empty());
        if agent_id == "copilot" || ways {
            let host = agent
                .filter(|_| agent_id == "copilot")
                .and_then(|agent| agent.accounts.into_iter().find(|one| one.id == account_id))
                .and_then(|account| account.sign_in_host)
                .filter(|host| host != "github.com");
            let flow = Flow {
                enterprise_host: host.clone(),
                ..Flow::new(
                    agent_id,
                    Some(account_id),
                    Step::Choose {
                        enterprise: host,
                        error: None,
                    },
                )
            };
            self.inner.update(|inner| inner.flow = Some(flow));
            return;
        }
        let flow = Flow {
            since: self.start.checked(),
            ..Flow::new(agent_id, Some(account_id), opening())
        };
        self.inner.update(|inner| inner.flow = Some(flow));
        self.open_terminal(account_id.to_owned(), mine, None);
    }

    /// Opens the account's sign-in in Terminal, or says the line to run where it can't, or what stopped it.
    fn open_terminal(self: &Rc<Self>, account_id: String, mine: u64, host: Option<String>) {
        let me = self.clone();
        self.scope.detach(async move {
            if let Err(failed) = me.terminal(account_id, mine, host).await {
                me.failed(mine, &failed);
            }
        });
    }

    async fn terminal(
        &self,
        account_id: String,
        mine: u64,
        host: Option<String>,
    ) -> Result<(), Failed> {
        let since = self.start.checked();
        let opened = self
            .start
            .workspace()
            .calls()
            .call::<calls::SignInAccount>(SignInAccountPayload {
                account_id,
                command_id: command_id(),
                host,
                ..Default::default()
            })
            .await?;
        self.inner.update_if(|inner| {
            inner.change(mine, |flow| {
                flow.step = terminal_at(opened.line, opened.opened);
                flow.since = since;
            })
        });
        Ok(())
    }

    fn failed(&self, mine: u64, failed: &Failed) {
        let said = failed.words();
        self.inner
            .update_if(|inner| inner.change(mine, |flow| flow.step = Step::Failed { said }));
    }

    /// The account a way signs in: the one signing in again, or a new one, made now; none where it is signed in already,
    /// and named, or where the sign-in was left meanwhile.
    async fn account_for(
        &self,
        agent_id: &str,
        name: String,
        grant: Option<String>,
        mine: u64,
    ) -> Result<Option<String>, Failed> {
        let has = self
            .inner
            .read(|inner| inner.flow.as_ref().and_then(|flow| flow.account().cloned()));
        if has.is_some() {
            return Ok(has);
        }
        let account = self
            .start
            .workspace()
            .calls()
            .call::<calls::AddAccount>(AddAccountPayload {
                agent_id: agent_id.to_owned(),
                command_id: command_id(),
                grant,
                name,
                ..Default::default()
            })
            .await?;
        let done = signed_in(&account);
        let still = self.inner.update_if(|inner| {
            inner.change(mine, |flow| {
                flow.made = Some(account.id.clone());
                flow.name = Some(account.name.clone());
                if done {
                    flow.step = naming(&account);
                }
            })
        });
        if !still {
            forget(&self.start, &self.scope, account.id);
            return Ok(None);
        }
        Ok((!done).then_some(account.id))
    }

    /// Signs in by a way: the account made where it is new, then the agent's login, inside Althar or in Terminal.
    fn sign_in_by(
        self: &Rc<Self>,
        how: Option<AgentStatusWay>,
        grant: Option<String>,
        name: String,
        host: Option<String>,
    ) {
        let Some(agent_id) = self.signing_in().map(|flow| flow.agent_id) else {
            return;
        };
        let (me, mine) = (self.clone(), self.token());
        self.scope.detach(async move {
            if let Err(failed) = me.signing(&agent_id, how, grant, name, host, mine).await {
                me.failed(mine, &failed);
            }
        });
    }

    async fn signing(
        self: &Rc<Self>,
        agent_id: &str,
        how: Option<AgentStatusWay>,
        grant: Option<String>,
        name: String,
        host: Option<String>,
        mine: u64,
    ) -> Result<(), Failed> {
        let Some(account_id) = self.account_for(agent_id, name, grant, mine).await? else {
            return Ok(());
        };
        let Some(way) = how else {
            return self.terminal(account_id, mine, host).await;
        };
        let started = self
            .start
            .workspace()
            .calls()
            .call::<calls::StartAccountSignIn>(StartAccountSignInPayload {
                account_id,
                command_id: command_id(),
                host,
                way,
                extra: Default::default(),
            })
            .await?;
        let flow_id = started.flow_id;
        let still = self
            .inner
            .update_if(|inner| inner.change(mine, |flow| flow.flow_id = Some(flow_id.clone())));
        if still {
            self.poll(flow_id, mine);
        } else {
            // Left while it started: what it started is stopped, so a sign-in the person left can't finish behind them.
            stop_login(&self.start, &self.scope, flow_id);
        }
        Ok(())
    }

    /// While Althar runs the agent's login, it is asked how it stands, every second.
    fn poll(&self, flow_id: String, mine: u64) {
        let (start, scope, state) = (
            self.start.clone(),
            self.scope.clone(),
            self.inner.downgrade(),
        );
        let asking = self.scope.spawn(async move {
            loop {
                let asked = start
                    .workspace()
                    .calls()
                    .call_in::<calls::GetAccountSignIn>(
                        GetAccountSignInPayload {
                            flow_id: flow_id.clone(),
                            ..Default::default()
                        },
                        Lane::Immediate,
                    )
                    .await;
                let Some(inner) = state.upgrade() else { return };
                if let Ok(answer) = asked {
                    let done = matches!(answer, AccountSignInState::Done(_));
                    let over = inner.update(|inner| {
                        if inner.token != mine {
                            return true;
                        }
                        let Some(flow) = &inner.flow else { return true };
                        inner.flow = moved(flow, answer, Timestamp::now());
                        inner
                            .flow
                            .as_ref()
                            .is_none_or(|flow| flow.flow_id.is_none())
                    });
                    if done {
                        start.recheck();
                    }
                    if over {
                        return;
                    }
                }
                drop(inner);
                scope.sleep(POLL).await;
            }
        });
        *self.polling.borrow_mut() = Some(asking);
    }

    /// Shows a step at once, the enterprise address kept as `host` says.
    fn show(&self, step: Step, host: Option<Option<String>>) {
        let since = self.start.checked();
        self.inner.update(|inner| {
            if let Some(flow) = &mut inner.flow {
                if matches!(step, Step::Terminal { .. }) {
                    flow.since = since;
                }
                flow.step = step;
                if let Some(host) = host {
                    flow.enterprise_host = host;
                }
            }
        });
    }

    pub fn way(self: &Rc<Self>, way: Way) {
        let Some(flow) = self.signing_in() else {
            return;
        };
        let name = self.fresh(&flow.agent_id);
        match way {
            Way::Browser => {
                self.show(
                    if flow.agent_id == "copilot-direct" {
                        Step::Checking
                    } else {
                        Step::Browser {
                            host: sign_in_words_of(&flow.agent_id).1.to_owned(),
                            link: None,
                            paste: false,
                            paste_error: None,
                        }
                    },
                    Some(None),
                );
                self.sign_in_by(Some(AgentStatusWay::Browser), None, name, None);
            }
            Way::Code => {
                self.show(Step::Checking, None);
                self.sign_in_by(Some(AgentStatusWay::Device), None, name, None);
            }
            Way::Terminal => {
                self.show(opening(), Some(None));
                let host = (flow.agent_id == "copilot").then(|| "github.com".to_owned());
                self.sign_in_by(None, None, name, host);
            }
            Way::Folder => self.show(Step::Folders, None),
        }
    }

    /// GitHub, on github.com or a company's own server.
    pub fn enterprise(self: &Rc<Self>, input: &str) {
        let Some(flow) = self.signing_in() else {
            return;
        };
        if flow.agent_id != "copilot-direct" && flow.agent_id != "copilot" {
            return;
        }
        let Some(host) = sign_in_host(input) else {
            let t = &words().app.settings.account_sign_in;
            return self.show(
                Step::Choose {
                    enterprise: Some(input.to_owned()),
                    error: Some(t.enterprise_host.to_owned()),
                },
                None,
            );
        };
        let cli = flow.agent_id == "copilot";
        let own = (host != "github.com").then(|| host.clone());
        self.show(
            if cli { opening() } else { Step::Checking },
            Some(own.clone()),
        );
        self.sign_in_by(
            (!cli).then_some(AgentStatusWay::Browser),
            None,
            self.fresh(&flow.agent_id),
            if cli { Some(host) } else { own },
        );
    }

    /// Opens the one-time code's page, or the sign-in in Terminal again.
    pub fn reopen(self: &Rc<Self>) {
        let Some(flow) = self.signing_in() else {
            return;
        };
        if let Step::Code { page, .. } = &flow.step {
            self.host.open_page(&format!("https://{page}"));
            self.inner.update(|inner| {
                if let Some(Flow {
                    step: Step::Code { opened, .. },
                    ..
                }) = &mut inner.flow
                {
                    *opened = true;
                }
            });
        } else if let Some(id) = flow.account() {
            self.open_terminal(id.clone(), self.token(), None);
        }
    }

    /// Asks the agent again whether it is signed in, after Terminal. It shows it is checking, so a read that finds the same
    /// answer still visibly happened.
    pub fn check(&self) {
        let mine = self.token();
        let set = move |state: &State<Inner>, on: bool| {
            state.update_if(|inner| {
                inner.change(mine, |flow| {
                    if let Step::Terminal { checking, .. } = &mut flow.step {
                        *checking = on;
                    }
                })
            });
        };
        set(&self.inner, true);
        let (asking, inner) = (self.start.rechecking(), self.inner.clone());
        self.scope.detach(async move {
            asking.await;
            set(&inner, false);
        });
    }

    /// A code the browser's page showed.
    pub fn paste(&self, code: &str) {
        let Some(flow_id) = self.signing_in().and_then(|flow| flow.flow_id) else {
            return;
        };
        let pasting = self
            .start
            .workspace()
            .calls()
            .call::<calls::PasteAccountSignInCode>(PasteAccountSignInCodePayload {
                code: code.to_owned(),
                command_id: command_id(),
                flow_id,
                ..Default::default()
            });
        self.scope.detach(async move {
            // What the runtime made of it is in how the sign-in stands.
            let _ = pasting.await;
        });
    }

    /// Adds a folder a switcher made, by its grant.
    pub fn adopt(self: &Rc<Self>, grant: &str) {
        let Some(place) = self.found().into_iter().find(|one| one.grant == grant) else {
            return;
        };
        self.show(Step::Checking, None);
        self.sign_in_by(None, Some(place.grant), place.name, None);
    }

    /// Adds a folder the person picks. The system's folder picker is what the press shows, at once.
    pub fn choose_folder(self: &Rc<Self>) {
        let Some(flow) = self.signing_in() else {
            return;
        };
        let (me, mine) = (self.clone(), self.token());
        let picked = self.host.pick_folder(PickFor::Account);
        self.scope.detach(async move {
            if let Some(grant) = picked.await
                && mine == me.token()
            {
                me.show(Step::Checking, None);
                me.sign_in_by(None, Some(grant), me.fresh(&flow.agent_id), None);
            }
        });
    }

    /// Back to the ways in, leaving what the way began.
    pub fn back(&self) {
        let Some(flow) = self.signing_in() else {
            return;
        };
        self.inner.update(|inner| {
            inner.token += 1;
            inner.flow = Some(Flow {
                enterprise_host: flow.enterprise_host.clone(),
                ..Flow::new(
                    &flow.agent_id,
                    flow.again.as_deref(),
                    Step::Choose {
                        enterprise: flow.enterprise_host.clone(),
                        error: None,
                    },
                )
            });
        });
        self.cancel_login(flow.flow_id);
        if let Some(made) = flow.made {
            forget(&self.start, &self.scope, made);
        }
    }

    /// Keeps the new account under the name given.
    pub fn done(self: &Rc<Self>, name: &str) {
        let Some(flow) = self.signing_in() else {
            return;
        };
        let (
            Some(made),
            Step::Named {
                name: named,
                who,
                paid,
                ..
            },
        ) = (flow.made, flow.step)
        else {
            return;
        };
        let mine = self.token();
        self.inner.update(|inner| inner.kept = Some(made.clone()));
        let renaming: BoxedLocal<Result<(), Failed>> = if name == named {
            async { Ok(()) }.boxed_local()
        } else {
            self.start
                .workspace()
                .calls()
                .call::<calls::RenameAccount>(RenameAccountPayload {
                    account_id: made,
                    name: name.to_owned(),
                    command_id: command_id(),
                    ..Default::default()
                })
        };
        self.show(
            Step::Named {
                name: named,
                who,
                paid,
                saving: true,
            },
            None,
        );
        let me = self.clone();
        self.scope.detach(async move {
            match renaming.await {
                Ok(()) => {
                    me.start.rechecking().await;
                    me.inner.update_if(|inner| {
                        let still = inner.token == mine;
                        if still {
                            inner.flow = None;
                        }
                        still
                    });
                }
                Err(failed) => me.failed(mine, &failed),
            }
        });
    }
}

/// Closing the screen leaves the sign-in under way, as Cancel does: one still starting is stopped once it has.
impl Drop for AccountSignIn {
    fn drop(&mut self) {
        self.leave();
    }
}

fn stop_login(start: &Rc<StartModel>, scope: &Scope, flow_id: String) {
    let stopping = start
        .workspace()
        .calls()
        .call::<calls::CancelAccountSignIn>(CancelAccountSignInPayload {
            command_id: command_id(),
            flow_id,
            ..Default::default()
        });
    scope.detach(async move {
        let _ = stopping.await;
    });
}

/// Removes an account made for a sign-in that was left; one that can't be signed out is removed anyway.
fn forget(start: &Rc<StartModel>, scope: &Scope, account_id: String) {
    let removing = |anyway: Option<bool>| {
        start
            .workspace()
            .calls()
            .call::<calls::RemoveAccount>(RemoveAccountPayload {
                account_id: account_id.clone(),
                anyway,
                command_id: command_id(),
                ..Default::default()
            })
    };
    let (gently, anyway, start) = (removing(None), removing(Some(true)), start.clone());
    scope.detach(async move {
        if gently.await.is_err() {
            let _ = anyway.await;
        }
        start.recheck();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_companys_own_github_is_a_host_alone() {
        assert_eq!(
            sign_in_host(" GitHub.Halyard.dev/ ").as_deref(),
            Some("github.halyard.dev")
        );
        assert_eq!(
            sign_in_host("https://git.halyard.dev").as_deref(),
            Some("git.halyard.dev")
        );
        for refused in [
            "",
            "localhost",
            "http://git.halyard.dev",
            "git.halyard.dev:8443",
            "git.halyard.dev/team",
            "you@git.halyard.dev",
            "git.halyard.dev?x=1",
            "git..dev",
        ] {
            assert_eq!(sign_in_host(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_page_is_read_by_its_host_and_path() {
        assert_eq!(
            page_of("https://github.com/login/device/"),
            "github.com/login/device"
        );
    }
}

//! The agents and their accounts as the window shows them (`Status`, packages/runtime/src/api/{workspace,kit}.ts): which are
//! here and at what version, and how each account stands. An agent, or an account, that couldn't be looked at says so on its
//! own, and the others are shown as they are.

use std::convert::Infallible;
use std::sync::Arc;

use althar_agents::programs::installs::Whose;
use althar_agents::registry::{Accounts, Agent, PaidBy, SignInWay};
use althar_agents::sign_in::{SignInCheck, SignInStatus};
use althar_kit::background::startup;
use althar_rt_store::ActError;
use althar_rt_store::failures::Failure;
use althar_wire::generated::{
    AccountStatus, AccountStatusProvider, AccountStatusProviderPays, AgentStatus,
    AgentStatusDownload, AgentStatusWay, SignIn,
};
use futures_util::future::join_all;

use super::accounts::Account;
use super::accounts::ending::{Ending, ending_of};
use super::accounts::sign_ins::{ProviderStands, unknown};
use super::accounts::usage::paid_view;
use super::installs::InstallState;
use super::off_thread;
use super::services::AgentServices;

fn sign_in_view(status: SignInStatus) -> SignIn {
    match status {
        SignInStatus::SignedIn => SignIn::SignedIn,
        SignInStatus::SignedOut => SignIn::SignedOut,
        SignInStatus::Unknown => SignIn::Unknown,
    }
}

fn provider_view(provider: ProviderStands) -> AccountStatusProvider {
    AccountStatusProvider {
        id: provider.id,
        name: provider.name,
        pays: provider.pays.map(|pays| match pays {
            PaidBy::Plan => AccountStatusProviderPays::Plan,
            PaidBy::Key => AccountStatusProviderPays::Key,
        }),
        refused_at: provider.refused_at,
        extra: Default::default(),
    }
}

/// One sign-in for all of an agent's accounts: signed in where any is, else unknown where any can't tell. Left with none, as
/// when the person removed its last, it is signed out, as Limits and the pickers read it.
fn any_of(accounts: &[AccountStatus]) -> SignIn {
    let any = |status| accounts.iter().any(|account| account.sign_in == status);
    if any(SignIn::SignedIn) {
        SignIn::SignedIn
    } else if any(SignIn::Unknown) {
        SignIn::Unknown
    } else {
        SignIn::SignedOut
    }
}

/// An account whose sign-in is known this far, and nothing of it else.
fn account_view(account: &Account, check: &SignInCheck) -> AccountStatus {
    AccountStatus {
        id: account.id.clone(),
        name: account.name.clone(),
        home: account.home.clone(),
        sign_in: sign_in_view(check.status),
        paid_by: paid_view(check.paid_by),
        out_until: None,
        adopted_from: account.adopted_from.clone(),
        sign_in_host: account.sign_in_host.clone(),
        ends_at: check.ends_at.clone(),
        ends_soon: None,
        providers: None,
        extra: Default::default(),
    }
}

/// What an agent is, whatever becomes of looking for it.
fn agent_view(agent: &Agent) -> AgentStatus {
    let ways = agent.sign_in.in_app.iter().flat_map(|own| &own.ways);
    AgentStatus {
        id: agent.id.clone(),
        name: agent.name.clone(),
        installed: true,
        kept: false,
        download: None,
        sign_in: SignIn::Unknown,
        login: agent.login(),
        version: None,
        ways: ways
            .map(|way| match way {
                SignInWay::Browser => AgentStatusWay::Browser,
                SignInWay::Device => AgentStatusWay::Device,
            })
            .collect(),
        accounts: Vec::new(),
        adds_accounts: agent.home.accounts != Some(Accounts::One),
        signs_out: None,
        guide: None,
        no_build: None,
        problem: None,
        extra: Default::default(),
    }
}

impl AgentServices {
    /// An account as the window shows it: signed in, checked at most once a minute unless it is asked afresh, paid for how,
    /// and out until when. One whose check failed shows as unknown.
    pub async fn account_status(&self, account: &Account, recheck: bool) -> AccountStatus {
        match self.account_stands(account, recheck).await {
            Ok(status) => status,
            Err(error) => {
                tracing::warn!(agent = account.agent_id, %error, "An account couldn't be looked at");
                self.reports("Status.account", &account.agent_id, &error);
                account_view(account, &unknown())
            }
        }
    }

    /// Kept to the agent whose it is, the others are shown as they are; and the app hears of it, for a crash report.
    fn reports(&self, place: &'static str, agent_id: &str, error: &ActError) {
        self.base.failures.report(Failure {
            place: place.into(),
            agent: Some(agent_id.to_owned()),
            name: "StoreFailed".into(),
            message: error.to_string(),
        });
    }

    async fn account_stands(
        &self,
        account: &Account,
        recheck: bool,
    ) -> Result<AccountStatus, ActError> {
        let check = self.sign_ins.account(account, recheck).await;
        let out = self.limits.out_account(&account.id).await?;
        let providers = self.sign_ins.providers(account, &check).await;
        let ending = ending_of(
            check.ends_at.as_deref(),
            self.base.clock().now_millis(),
            false,
        );
        let soon = ending.is_some_and(|ending| ending != Ending::Later);
        Ok(AccountStatus {
            out_until: out.map(|out| out.until),
            ends_soon: check.ends_at.is_some().then_some(soon),
            providers: providers.map(|all| all.into_iter().map(provider_view).collect()),
            ..account_view(account, &check)
        })
    }

    /// Every agent there is with its accounts, all looked at at once: each check starts the agent's own status command, in
    /// the account's home.
    pub async fn status(&self, recheck: bool) -> Vec<AgentStatus> {
        let agents = self.base.agents.all();
        let clock = self.base.clock();
        let looking = join_all(agents.iter().map(|agent| async move {
            let stage = format!("agent-{}", agent.id);
            let looked = async { Ok::<_, Infallible>(self.agent_status(agent, recheck).await) };
            let Ok(status) = startup(clock, &stage, looked).await;
            status
        }));
        let all = async { Ok::<_, Infallible>(looking.await) };
        let Ok(statuses) = startup(clock, "agent-checks", all).await;
        statuses
    }

    async fn agent_status(&self, agent: &Arc<Agent>, recheck: bool) -> AgentStatus {
        match self.agent_stands(agent, recheck).await {
            Ok(status) => status,
            Err(error) => {
                tracing::warn!(agent = agent.id, %error, "An agent couldn't be looked at");
                self.reports("Status.agent", &agent.id, &error);
                let words = format!(
                    "Althar couldn't check {}. Its log has the details.",
                    agent.name
                );
                AgentStatus {
                    problem: Some(words),
                    ..agent_view(agent)
                }
            }
        }
    }

    async fn agent_stands(
        &self,
        agent: &Arc<Agent>,
        recheck: bool,
    ) -> Result<AgentStatus, ActError> {
        let accounts = self.accounts.of(&agent.id).await?;
        let looking = accounts.iter().map(|account| {
            if recheck {
                // One being signed in in Terminal is asked its models afresh: the sign-in may be done now.
                self.models.sign_in_checked(&account.id);
            }
            self.account_status(account, recheck)
        });
        let accounts = join_all(looking).await;
        let (installs, of) = (self.installs.clone(), agent.clone());
        let install: InstallState = off_thread(move || installs.state(&of)).await;
        let whose = install.located.as_ref().map(|located| located.whose);
        let size = install.size.filter(|_| install.downloadable);
        Ok(AgentStatus {
            installed: agent.cli.is_none() || whose.is_some(),
            kept: whose == Some(Whose::Althar),
            download: size.map(|size| AgentStatusDownload {
                size,
                installing: install.installing,
                pinned: install.pinned,
                extra: Default::default(),
            }),
            sign_in: any_of(&accounts),
            version: self.installs.version(agent).await,
            accounts,
            signs_out: (agent.native.is_none() && agent.sign_in.logout.is_some()).then_some(true),
            guide: agent.cli.as_ref().and_then(|cli| cli.guide.clone()),
            no_build: install.no_build.then_some(true),
            ..agent_view(agent)
        })
    }
}

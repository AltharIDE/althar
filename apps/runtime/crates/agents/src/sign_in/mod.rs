//! An agent's own sign-in (ADR-012): whether an account is signed in, signing it in inside Althar rather than in a
//! terminal, and signing it out. The agent keeps its sign-in; Althar never reads its credential store.
//!
//! Each account has a home, a folder its agent is pointed at by a variable, so several stand side by side. The home is
//! laid over all else a command is given, and every command here is given one account's: none is answered from another's.

mod acp;
mod child;
mod claude;
mod codex;
mod flow;
mod names;
mod nameservers;
mod proxy;
pub mod said;

use std::time::Duration;

use althar_kit::machine::spawner::Spawner;
use serde::Serialize;

pub use claude::claude_who;
pub use flow::{OpenPage, SignInEvent, SignInEvents, SignInFlow, SignInOptions, SignIns};
pub use proxy::{SignInProxy, open_sign_in_proxy};
pub use said::sign_in_failure_of;

use crate::processes::{Given, Ran, in_home, run_to_end};
use crate::registry::{Agent, LaunchSpec, PaidBy, Provider};
use crate::system::Variables;

/// How long a command that says a sign-in, or signs out, has.
const ANSWERS_WITHIN: Duration = Duration::from_secs(15);

/// Whether an account is signed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInStatus {
    /// It is.
    SignedIn,
    /// It isn't.
    SignedOut,
    /// It can't be told: the first prompt will say.
    Unknown,
}

/// An agent's sign-in, and how it is paid for, where its status says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInCheck {
    /// Whether it is signed in.
    pub status: SignInStatus,
    /// How it is paid for, where it says.
    pub paid_by: Option<PaidBy>,
    /// When it ends, as an ISO time, where it says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<String>,
    /// For an agent with a sign-in for each provider it reaches: the providers it lists as signed in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<Provider>,
}

/// Runs one of an agent's commands about its sign-in in an account's home.
async fn ran(
    agent: &Agent,
    spec: &LaunchSpec,
    home: &Variables,
    spawner: &dyn Spawner,
    again: impl Fn(&Ran) -> bool,
) -> Ran {
    let (launched, env) = in_home(spec, home, &agent.computer().env, Given::Whole);
    run_to_end((&launched, &env), spawner, ANSWERS_WITHIN, again).await
}

/// Whether the person is signed in to an agent, and how that is paid for, from its documented status command, run in an
/// account's home. An agent with none, a command that is missing, fails to run, or prints something unexpected is
/// unknown, never an error.
pub async fn sign_in_check(agent: &Agent, home: &Variables, spawner: &dyn Spawner) -> SignInCheck {
    let unknown = SignInCheck {
        status: SignInStatus::Unknown,
        paid_by: None,
        ends_at: None,
        providers: Vec::new(),
    };
    let Ok(Some(first)) = agent.sign_in_status() else {
        return unknown;
    };
    // Its own server didn't start in time (OpenCode 2's private one, loading the person's plugins): the same, asked again.
    let again = |ran: &Ran| ran.code.is_some() && agent.not_started(&ran.output());
    let mut ran = self::ran(agent, &first, home, spawner, again).await;
    // The fallback is for a version that rejects the first's flags: one that answered, even with nothing to read, or
    // failed another way, said what it knows. A missing command or a timeout is no rejection: the plain command would
    // ask the service every account shares.
    if ran.code.is_some()
        && agent.sign_in.status_rejected(&ran.output(), ran.code)
        && let Ok(Some(second)) = agent.sign_in_status_fallback()
    {
        ran = self::ran(agent, &second, home, spawner, again).await;
    }
    if ran.code.is_none() {
        return unknown;
    }
    let output = ran.output();
    let providers = agent.sign_in.providers.as_ref();
    SignInCheck {
        status: match agent.sign_in.read(&output, ran.code) {
            None => SignInStatus::Unknown,
            Some(true) => SignInStatus::SignedIn,
            Some(false) => SignInStatus::SignedOut,
        },
        paid_by: agent.sign_in.paid_by(&output),
        ends_at: agent.sign_in.ends_at(&output),
        providers: providers.map_or_else(Vec::new, |providers| providers.read(&output)),
    }
}

/// Signs an account out with the agent's own sign-out command, run in the account's home: true where it says it did, or
/// where the agent has none (its sign-in is a file in the home). Never an error.
pub async fn sign_out(agent: &Agent, home: &Variables, spawner: &dyn Spawner) -> bool {
    match agent.sign_out() {
        Ok(None) => true,
        Ok(Some(spec)) => ran(agent, &spec, home, spawner, |_| false).await.well(),
        Err(_) => false,
    }
}

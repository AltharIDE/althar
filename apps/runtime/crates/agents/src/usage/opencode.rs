//! OpenCode, which reaches several providers: which of an account's sign-ins are plans and which are keys, from its own
//! listing, and OpenCode Go's limits, as its own server reads them. It opens no credential file: a command that fails, or
//! prints another shape, is a fault to show.

use std::time::Duration;

use althar_kit::js::slice_to;
use althar_kit::machine::spawner::Spawner;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::pairs::{UsagePair, usage_pairs};
use super::providers::percent;
use super::windows::{NO_USE, Unrecognized, iso_time, said};
use super::{AccountUsage, UsageRead, UsageSource, UsageWindow, WindowKind};
use crate::dates;
use crate::json::{fields, number_of, parse};
use crate::processes::{Given, Ran, in_home, run_to_end};
use crate::registry::{Agent, LaunchSpec, PaidBy, open_code_pays};
use crate::system::Variables;

/// How long its listing of sign-ins has.
const LISTS_WITHIN: Duration = Duration::from_secs(15);

/// How long its server has to say Go's limits.
const LIMITS_WITHIN: Duration = Duration::from_secs(20);

/// A sign-in OpenCode lists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenCodeCredential {
    /// The provider it is for.
    pub provider: String,
    /// How it is paid for: none where its method is not one that has been seen, a fault, never taken for a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pays: Option<PaidBy>,
}

/// The sign-ins in `opencode auth list --format json`, each with how it is paid for. None where the output is not that
/// shape: on 1.x it is a count only, which cannot say which provider.
pub fn opencode_credentials(output: &str) -> Option<Vec<OpenCodeCredential>> {
    let Ok(Value::Array(all)) = parse(output) else {
        return None;
    };
    let mut found = Vec::new();
    for entry in &all {
        let provider = entry.get("id")?.as_str()?;
        for connection in entry.get("connections")?.as_array()? {
            let method = connection.get("method").and_then(Value::as_str);
            let method = method.unwrap_or_default().to_lowercase();
            found.push(OpenCodeCredential {
                provider: provider.to_owned(),
                pays: open_code_pays(provider, &method),
            });
        }
    }
    Some(found)
}

/// What an OpenCode credential comes to: the pair that covers it, or why none does. A gap is a fault, never quiet.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CredentialResolution {
    /// A pair covers it.
    Covered {
        /// Which.
        pair: &'static UsagePair,
    },
    /// Its method is not one that has been seen.
    CannotClassify,
    /// A plan with no pair.
    NoPair {
        /// Its provider.
        provider: String,
    },
}

/// The pair a sign-in belongs to. A key is the key pair; a plan needs a declared plan pair for its provider.
pub fn resolve_opencode_credential(credential: &OpenCodeCredential) -> CredentialResolution {
    let Some(pays) = credential.pays else {
        return CredentialResolution::CannotClassify;
    };
    let provider = match pays {
        PaidBy::Key => "api-key",
        PaidBy::Plan => credential.provider.as_str(),
    };
    let mut pairs = usage_pairs().iter();
    let pair = pairs
        .find(|pair| pair.agent == "opencode" && pair.pays == pays && pair.provider == provider);
    match pair {
        Some(pair) => CredentialResolution::Covered { pair },
        None => CredentialResolution::NoPair {
            provider: credential.provider.clone(),
        },
    }
}

/// Why an OpenCode at this major version can't say which sign-ins are plans, so its listing isn't run; none where it can.
/// Unknown is not taken for 2.
pub fn opencode_cannot_list(name: &str, major: Option<u64>) -> Option<String> {
    /// The first major whose `auth list` takes `--standalone --format json`: 1.x has neither, and exits 1.
    const LISTS_FROM: u64 = 2;
    match major {
        None => Some(format!(
            "Althar couldn’t tell which version of {name} this is, so it can’t tell its plans from its API keys. Check that its --version answers."
        )),
        Some(major) if major < LISTS_FROM => Some(format!(
            "{name} {major} can’t tell plans from API keys: it doesn’t list which of its sign-ins are which, so Althar can’t show a plan’s usage."
        )),
        Some(_) => None,
    }
}

/// What a listing of sign-ins came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CredentialsRead {
    /// The sign-ins it lists.
    Credentials {
        /// Each.
        credentials: Vec<OpenCodeCredential>,
    },
    /// It could not be listed, or the listing is not the shape known: a fault, never "no sign-ins".
    Failed {
        /// Why, for the person.
        message: String,
        /// Its own last words, for the log.
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
}

/// Runs one of the agent's commands in an account's home, asked again where its own server didn't start in time.
async fn ran(
    agent: &Agent,
    spec: &LaunchSpec,
    home: &Variables,
    spawner: &dyn Spawner,
    within: Duration,
) -> Ran {
    let (launched, env) = in_home(spec, home, &agent.computer().env, Given::Allowed);
    let again = |ran: &Ran| agent.not_started(&ran.output());
    run_to_end((&launched, &env), spawner, within, again).await
}

/// Runs the agent's own listing of sign-ins in an account's home and reads it.
pub async fn read_opencode_credentials(
    agent: &Agent,
    home: &Variables,
    spawner: &dyn Spawner,
) -> CredentialsRead {
    let name = &agent.name;
    let failed = |message: String, detail: &str| CredentialsRead::Failed {
        message,
        detail: Some(slice_to(detail, 160)).filter(|detail| !detail.is_empty()),
    };
    let spec = match agent.credentials() {
        Ok(Some(spec)) => spec,
        Ok(None) => return failed(format!("{name} cannot list its sign-ins."), ""),
        Err(why) => {
            let message = format!("{name} would not list its sign-ins.");
            return failed(message, &why.to_string());
        }
    };
    let ran = ran(agent, &spec, home, spawner, LISTS_WITHIN).await;
    if !ran.well() {
        // Its own last words go to the log, not on screen: a missing command, an unknown flag, a timeout.
        let message = format!("{name} would not list its sign-ins.");
        return failed(message, ran.last_words());
    }
    match opencode_credentials(&ran.stdout) {
        Some(credentials) => CredentialsRead::Credentials { credentials },
        None => {
            let message = format!("{name} listed its sign-ins in a form Althar does not know.");
            failed(message, "")
        }
    }
}

/// OpenCode Go's plan, as Plan usage names it.
pub const OPENCODE_GO: &str = "OpenCode Go";

/// Whether OpenCode's own server can read Go's limits for an account with these sign-ins: Go's key, or an OpenCode Console
/// sign-in.
pub fn go_readable(credentials: &[OpenCodeCredential]) -> bool {
    credentials
        .iter()
        .any(|credential| matches!(credential.provider.as_str(), "opencode-go" | "opencode"))
}

/// One of Go's windows, the reset in epoch milliseconds (or ISO). Rate-limited is out.
fn go_window(
    raw: Option<&Value>,
    kind: WindowKind,
    minutes: Option<f64>,
) -> Result<Option<UsageWindow>, Unrecognized> {
    let Some(raw) = said(raw) else {
        return Ok(None);
    };
    let window = fields(Some(raw)).ok_or(NO_USE)?;
    let used = number_of(window.get("percent")).ok_or(NO_USE)?;
    let limited = window.get("status").and_then(Value::as_str) == Some("rate-limited")
        || window.get("limited") == Some(&Value::Bool(true));
    Ok(Some(UsageWindow {
        minutes,
        resets_at: iso_time(window.get("resetsAt"))?,
        ..UsageWindow::new(kind, if limited { 100.0 } else { percent(used) })
    }))
}

/// OpenCode Go's windows from its server's usage limits: `{data: {go?: {rolling, weekly, monthly}}}`, the rolling one five
/// hours. `data: null` is no OpenCode Console sign-in, and no `go` a workspace without Go: no reading either way.
/// Anything else is not an answer Althar knows.
pub fn opencode_go_usage(output: &str, now: i64) -> UsageRead {
    let from = output.find('{').unwrap_or_default();
    let answer = parse(output.get(from..).unwrap_or_default()).ok();
    let Some(data) = answer.as_ref().and_then(|answer| answer.get("data")) else {
        return UsageRead::failed(
            "OpenCode answered its usage limits in a form Althar does not know.",
        );
    };
    let Some(go) = fields(data.get("go")) else {
        return UsageRead::None;
    };
    let read = || {
        let windows = [
            go_window(go.get("rolling"), WindowKind::FiveHour, Some(5.0 * 60.0))?,
            go_window(go.get("weekly"), WindowKind::Weekly, None)?,
            go_window(go.get("monthly"), WindowKind::Monthly, None)?,
        ];
        Ok::<Vec<UsageWindow>, Unrecognized>(windows.into_iter().flatten().collect())
    };
    match read() {
        Err(_) => UsageRead::failed("OpenCode answered Go’s usage in a form Althar does not know."),
        Ok(windows) if windows.is_empty() => UsageRead::None,
        Ok(windows) => UsageRead::Usage {
            usage: AccountUsage {
                windows,
                source: UsageSource::Agent,
                observed_at: dates::iso(now).unwrap_or_default(),
                plan: Some(OPENCODE_GO.to_owned()),
            },
        },
    }
}

/// Asks OpenCode's own server for an account's OpenCode Go limits, in the account's home. It reads the answer; the sign-in
/// it is read with stays OpenCode's. A command that fails is a fault, in its own last words, which `usage_failure_of`
/// words for the person.
pub async fn read_opencode_go_usage(
    agent: &Agent,
    home: &Variables,
    spawner: &dyn Spawner,
    now: impl FnOnce() -> i64,
) -> UsageRead {
    let spec = match agent.usage_limits() {
        Ok(Some(spec)) => spec,
        Ok(None) => return UsageRead::None,
        Err(why) => return UsageRead::failed(why.to_string()),
    };
    let ran = ran(agent, &spec, home, spawner, LIMITS_WITHIN).await;
    if !ran.well() {
        return match slice_to(ran.last_words(), 160) {
            why if why.is_empty() => UsageRead::failed("OpenCode couldn’t read Go’s usage."),
            why => UsageRead::Failed { message: why },
        };
    }
    opencode_go_usage(&ran.stdout, now())
}

//! What an agent's own commands print of its sign-in, read: whether it is signed in, how that is paid for, when it ends,
//! and the providers it reaches. Althar runs the documented command and reads its output, never a credential store.

use althar_kit::js::patterns;
use serde::Serialize;
use serde_json::Value;

use super::entry::{Entry, PaidBy, Providers, SignIn};
use super::ways;
use crate::json;

patterns! {
    NOT_LOGGED_IN = any_case(r"not logged in");
    LOGGED_IN = any_case(r"logged in");
    USING_CHATGPT = any_case(r"using chatgpt");
    API_KEY = any_case(r"api key");
    NOT_AUTHENTICATED = any_case(r"not authenticated");
    LOGGED_IN_WITH = any_case(r"logged in with|authenticated via");
    WITH_A_PLAN = any_case(r"logged in with");
    WITH_A_KEY = any_case(r"XAI_API_KEY|deployment key");
    NO_PROVIDERS = any_case(r"no providers configured");
    CREDENTIALS = any_case(r"(\d+)\s+credentials?");
    NOT_ACTIVATED = any_case(r"did not finish activating");
    A_LIST = new(r"\[[\s\S]*\]");
}

/// The text from the first `[` to the last `]`: a listing's JSON among what else a command printed.
fn listing(output: &str) -> Option<&str> {
    let (first, last) = (output.find('[')?, output.rfind(']')?);
    (last > first).then(|| output.get(first..=last)).flatten()
}

/// Whether a listing of OpenCode's has a sign-in: none means it can't tell, as it runs its free models without one.
fn open_code_signed_in(output: &str) -> Option<bool> {
    if let Some(Value::Array(all)) = listing(output).and_then(|text| json::parse(text).ok()) {
        let connected = all.iter().any(|one| {
            one.get("connections")
                .and_then(Value::as_array)
                .is_some_and(|connections| !connections.is_empty())
        });
        return connected.then_some(true);
    }
    // Not the JSON: 1.x's count line.
    let [_, count] = CREDENTIALS.exec::<2>(output)?;
    count?.bytes().any(|digit| digit != b'0').then_some(true)
}

/// How a provider's sign-in at OpenCode is paid for, by its provider and method: none where the method hasn't been seen.
pub(crate) fn open_code_pays(provider: &str, method: &str) -> Option<PaidBy> {
    match (provider, method) {
        ("opencode-go", _) => Some(PaidBy::Plan),
        ("opencode", _) | (_, "key") => Some(PaidBy::Key),
        (_, method) if method.starts_with("chatgpt") => Some(PaidBy::Plan),
        _ => None,
    }
}

/// A provider of OpenCode's the person knows by another name than its listing's.
fn open_code_name(id: &str) -> Option<&'static str> {
    match id {
        "opencode" => Some("OpenCode Zen"),
        "opencode-go" => Some("OpenCode Go"),
        _ => None,
    }
}

/// A provider an agent's status lists as signed in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    /// Its id.
    pub id: String,
    /// Its name, as the person knows it.
    pub name: String,
    /// What it is signed in by, so a changed sign-in is told from the same.
    pub connections: String,
    /// How it is paid for, where that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pays: Option<PaidBy>,
    /// The agent itself says its sign-in must be done again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub needs_sign_in: bool,
}

/// The providers a listing of OpenCode's has with a connection.
fn open_code_providers(output: &str) -> Vec<Provider> {
    let Some(Value::Array(all)) = listing(output).and_then(|text| json::parse(text).ok()) else {
        return Vec::new();
    };
    all.iter()
        .filter_map(|entry| {
            let id = entry.get("id")?.as_str()?;
            let connections = entry.get("connections")?.as_array()?;
            let first = connections.first()?;
            let mut ids: Vec<&str> = connections
                .iter()
                .map(|one| one.get("id").and_then(Value::as_str).unwrap_or_default())
                .collect();
            ids.sort_by(|a, b| althar_kit::js::compare_plain(a, b));
            let method = first.get("method").and_then(Value::as_str);
            let status = |one: &Value| {
                one.get("status")?
                    .get("status")?
                    .as_str()
                    .map(str::to_owned)
            };
            let listed = entry.get("name").and_then(Value::as_str);
            Some(Provider {
                id: id.to_owned(),
                name: open_code_name(id)
                    .or(listed.filter(|name| !name.is_empty()))
                    .unwrap_or(id)
                    .to_owned(),
                connections: ids.join(","),
                pays: open_code_pays(id, &method.unwrap_or_default().to_lowercase()),
                needs_sign_in: connections
                    .iter()
                    .all(|one| status(one).as_deref() == Some("needs_auth")),
            })
        })
        .collect()
}

fn field(output: &str, name: &str) -> Option<Value> {
    json::parse(output).ok()?.get(name).cloned()
}

impl SignIn {
    /// Whether what `status` printed is an older version rejecting its flags.
    pub fn status_rejected(&self, output: &str, exit_code: Option<i64>) -> bool {
        match self.status_rejected {
            None => false,
            Some(ways::StatusRejected::Opencode) => {
                exit_code == Some(1)
                    && !NOT_ACTIVATED.test(output)
                    && (output.contains("show help") || !A_LIST.test(output))
            }
        }
    }

    /// Whether it is signed in: nothing where the output can't tell.
    pub fn read(&self, output: &str, exit_code: Option<i64>) -> Option<bool> {
        let way = match &self.read {
            ways::Said::Always { always } => return always.as_bool(),
            ways::Said::Way(way) => way,
        };
        match way {
            ways::ReadSignIn::LoggedInField => field(output, "loggedIn")?.as_bool(),
            ways::ReadSignIn::Codex if NOT_LOGGED_IN.test(output) => Some(false),
            ways::ReadSignIn::Codex => {
                (LOGGED_IN.test(output) && exit_code == Some(0)).then_some(true)
            }
            ways::ReadSignIn::Opencode => open_code_signed_in(output),
            ways::ReadSignIn::Grok if NOT_AUTHENTICATED.test(output) => Some(false),
            ways::ReadSignIn::Grok => LOGGED_IN_WITH.test(output).then_some(true),
            ways::ReadSignIn::Kimi => NO_PROVIDERS.test(output).then_some(false),
        }
    }

    /// How the sign-in is paid for, from the same output: nothing where it can't tell.
    pub fn paid_by(&self, output: &str) -> Option<PaidBy> {
        let way = match self.paid_by.as_ref()? {
            ways::Said::Always { always } => {
                return serde_json::from_value(always.clone()).ok();
            }
            ways::Said::Way(way) => way,
        };
        match way {
            ways::PaidByOf::ClaudePaidBy => match field(output, "authMethod")?.as_str()? {
                "none" => None,
                "claude.ai" => Some(PaidBy::Plan),
                _ => Some(PaidBy::Key),
            },
            ways::PaidByOf::Codex if USING_CHATGPT.test(output) => Some(PaidBy::Plan),
            ways::PaidByOf::Codex => API_KEY.test(output).then_some(PaidBy::Key),
            ways::PaidByOf::Grok if WITH_A_PLAN.test(output) => Some(PaidBy::Plan),
            ways::PaidByOf::Grok => WITH_A_KEY.test(output).then_some(PaidBy::Key),
        }
    }

    /// When the sign-in ends, from the same output, as an ISO time: nothing where the agent doesn't say.
    pub fn ends_at(&self, output: &str) -> Option<String> {
        match self.ends_at? {
            ways::EndsAt::ClaudeEndsAt => {
                let said = field(output, "loginExpiresAt")?;
                let at = crate::dates::date_parse(said.as_str()?)?;
                Some(althar_kit::clock::iso_of_millis(at))
            }
        }
    }
}

impl Providers {
    /// Each provider the status lists.
    pub fn read(&self, output: &str) -> Vec<Provider> {
        match self.read {
            ways::ReadProviders::OpenCodeProviders => open_code_providers(output),
        }
    }

    /// The provider a model at the agent goes through.
    pub fn of<'a>(&self, model: &'a str) -> Option<&'a str> {
        match self.of {
            ways::ProviderOf::Opencode => model.split_once('/').map(|(provider, _)| provider),
        }
    }

    /// A provider's name where it is no longer listed, as the person knows it.
    pub fn name(&self, id: &str) -> Option<&'static str> {
        match self.name? {
            ways::ProviderName::OpenCodeProviderName => open_code_name(id),
        }
    }
}

impl Entry {
    /// Whether a command that failed says the agent's own server didn't start in time, so it may answer when asked again.
    pub fn not_started(&self, output: &str) -> bool {
        match self.not_started {
            None => false,
            Some(ways::NotStarted::Opencode) => NOT_ACTIVATED.test(output),
        }
    }
}

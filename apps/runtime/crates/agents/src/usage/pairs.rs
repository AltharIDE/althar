//! Where each (agent, provider) pair's plan usage comes from (docs/plans/plan-usage.md, ADR-062). A pair that can be a
//! plan declares its sources, best first: ACP, an adapter's extension, the agent's own channel, the provider's usage
//! address read with the account's own sign-in (`reader`). One with none says why, in words the person reads calmly.
//!
//! They are the TypeScript's, as data (`usagePairs.json`, which `tests/vectors/usageVectors.test.ts` writes), and with
//! them the only addresses a token of an account's may be sent to.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use super::providers::{
    chat_gpt_usage_windows, claude_usage_windows, grok_usage_windows, kimi_usage_windows,
};
use super::{Unrecognized, UsageWindow};
use crate::registry::PaidBy;

/// One step of a path into JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PathStep {
    /// A key.
    Key(String),
    /// The first key that starts so (an entry keyed by its issuer and client, `https://auth.x.ai::…`).
    #[serde(rename_all = "camelCase")]
    Starts {
        /// What it starts with.
        starts_with: String,
    },
}

/// Where a string is, in a file of an account's home.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenLocation {
    /// The file, from the account's home, such as `auth.json`.
    pub file: String,
    /// The path to the string in its JSON.
    pub path: Vec<PathStep>,
}

/// Where a usage read takes the account's token from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum TokenSource {
    /// A file in the account's home.
    File {
        /// Where in it.
        location: TokenLocation,
    },
    /// Claude Code's sign-in: on a Mac its keychain item for the home, elsewhere `.credentials.json` in it.
    Claude {
        /// The path to the token in either's JSON.
        path: Vec<PathStep>,
    },
}

/// A header naming the account, from the token's own file: never a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountHeader {
    /// Its name.
    pub header: String,
    /// The path to its value.
    pub path: Vec<PathStep>,
}

/// The agent's own client, as its CLI names itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserAgent {
    /// Where its version is known, which `<version>` stands for.
    pub known: String,
    /// Where it isn't.
    pub unknown: String,
}

/// A provider's usage address, called with an account's token under ADR-062: only `https`, `GET`, one host and one path,
/// on the allowlist. `seen` is where the request and its answer were seen working.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EndpointSource {
    /// Its id.
    pub id: String,
    /// The address.
    pub url: String,
    /// `GET`.
    pub method: String,
    /// Where the token is.
    pub token: TokenSource,
    /// Headers besides the token's, fixed here.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Headers naming the account.
    #[serde(default)]
    pub account_headers: Vec<AccountHeader>,
    /// Where the address wants the agent's own client named.
    #[serde(default)]
    pub user_agent: Option<UserAgent>,
    /// The least time between two reads of an account, in milliseconds: a minute, unless the provider limits reads
    /// harder.
    #[serde(default)]
    pub every: Option<i64>,
    /// Where it was seen working.
    pub seen: String,
}

impl EndpointSource {
    /// The windows in what it answered.
    pub(super) fn windows(&self, answer: &Value) -> Result<Vec<UsageWindow>, Unrecognized> {
        let read = match self.id.as_str() {
            "claude-oauth" => claude_usage_windows,
            "codex-chatgpt" => chat_gpt_usage_windows,
            "grok-billing" => grok_usage_windows,
            "kimi-usages" => kimi_usage_windows,
            _ => return Err(Unrecognized("a source Althar can’t read")),
        };
        read(answer)
    }
}

/// Where a pair's usage comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UsageSourceSpec {
    /// ACP itself.
    Acp,
    /// An adapter's extension of it.
    AcpExtension {
        /// Which.
        via: String,
    },
    /// The agent's own channel, or its command.
    Agent {
        /// Which.
        channel: String,
    },
    /// The provider's usage address.
    Endpoint(Box<EndpointSource>),
    /// No reading, on purpose.
    None {
        /// Why, as the person reads it.
        why: String,
    },
}

/// How a pair is told apart as plan or key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    /// The agent's sign-in status command (`SignIn::paid_by`).
    Status,
    /// `opencode auth list`'s output, one entry for each provider.
    AuthList,
    /// Whether the plan's sign-in the usage read takes is there: without it, the account is paid another way, as a key.
    Token,
    /// Nothing the agent gives says: the account is taken for a plan, and says it has no reading.
    None,
}

/// A provider an agent signs in to, paid one way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsagePair {
    /// The agent's id.
    pub agent: String,
    /// The provider the sign-in is for, by the agent's own id for it.
    pub provider: String,
    /// A plan has windows to read; a key has none.
    pub pays: PaidBy,
    /// How it is told from the other.
    pub classification: Classification,
    /// Where its usage comes from, best first.
    pub sources: Vec<UsageSourceSpec>,
}

/// A host and a path a usage read may call, with the one query it may carry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Allowed {
    pub host: String,
    pub path: String,
    #[serde(default)]
    pub search: String,
}

#[derive(Default, Deserialize)]
struct Data {
    pairs: Vec<UsagePair>,
    allowed: Vec<Allowed>,
}

static DATA: LazyLock<Data> =
    LazyLock::new(|| serde_json::from_str(include_str!("usagePairs.json")).unwrap_or_default());

/// Every pair.
pub fn usage_pairs() -> &'static [UsagePair] {
    &DATA.pairs
}

/// The hosts and paths a usage read may call, and no others (ADR-062).
pub(super) fn allowed_endpoints() -> &'static [Allowed] {
    &DATA.allowed
}

/// Why a pair has no reading, where it has none: the first `None` among its sources.
pub fn no_reading_of(pair: &UsagePair) -> Option<&str> {
    pair.sources.iter().find_map(|source| match source {
        UsageSourceSpec::None { why } => Some(why.as_str()),
        _ => None,
    })
}

/// An agent's plan pair: the first it declares (OpenCode's are for each provider, read from its own listing).
pub fn plan_pair_of(agent: &str) -> Option<&'static UsagePair> {
    let mut pairs = usage_pairs().iter();
    pairs.find(|pair| pair.agent == agent && pair.pays == PaidBy::Plan)
}

/// Where a source may be asked, or why it may not.
pub(super) fn endpoint_address(
    source: &EndpointSource,
    allowed: &[Allowed],
) -> Result<Url, &'static str> {
    let url = Url::parse(&source.url).map_err(|_| "its URL is not a URL")?;
    if url.scheme() != "https" {
        return Err("its URL is not https");
    }
    let named = !url.username().is_empty() || url.password().is_some_and(|said| !said.is_empty());
    let hash = url.fragment().is_some_and(|hash| !hash.is_empty());
    if named || url.port().is_some() || hash {
        return Err("its URL carries more than a host, a path and a query");
    }
    if source.method != "GET" {
        return Err("it is not a GET");
    }
    let search = url.query().filter(|query| !query.is_empty());
    let search = search.map(|query| format!("?{query}")).unwrap_or_default();
    let listed = allowed.iter().any(|entry| {
        url.host_str() == Some(&entry.host) && entry.path == url.path() && entry.search == search
    });
    if listed {
        Ok(url)
    } else {
        Err("its host, path and query are not on the allowlist")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoints() -> impl Iterator<Item = &'static EndpointSource> {
        let sources = usage_pairs().iter().flat_map(|pair| &pair.sources);
        sources.filter_map(|source| match source {
            UsageSourceSpec::Endpoint(source) => Some(&**source),
            _ => None,
        })
    }

    #[test]
    fn every_endpoint_is_on_the_allowlist_and_has_what_reads_it() {
        let mut ids: Vec<&str> = endpoints().map(|source| source.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(
            ids,
            [
                "claude-oauth",
                "codex-chatgpt",
                "grok-billing",
                "kimi-usages"
            ]
        );
        for source in endpoints() {
            assert!(endpoint_address(source, allowed_endpoints()).is_ok());
            let unread = source.windows(&Value::Null).expect_err("no answer");
            assert_ne!(unread, Unrecognized("a source Althar can’t read"));
        }
    }

    #[test]
    fn turns_away_an_address_that_isnt_the_one_listed() {
        let codex = endpoints().find(|source| source.id == "codex-chatgpt");
        let codex = codex.expect("Codex's");
        let refused = |url: &str| {
            let source = EndpointSource {
                url: url.to_owned(),
                ..codex.clone()
            };
            endpoint_address(&source, allowed_endpoints()).expect_err(url)
        };
        let more = "its URL carries more than a host, a path and a query";
        let unlisted = "its host, path and query are not on the allowlist";
        let own = "chatgpt.com/backend-api/wham/usage";
        assert_eq!(refused(&format!("http://{own}")), "its URL is not https");
        assert_eq!(refused("nope"), "its URL is not a URL");
        assert_eq!(
            refused("https://chatgpt.com:8443/backend-api/wham/usage"),
            more
        );
        assert_eq!(refused(&format!("https://u:p@{own}")), more);
        assert_eq!(refused(&format!("https://{own}#x")), more);
        for url in [
            &format!("https://{own}?x=1"),
            "https://cli-chat-proxy.grok.com/v1/billing?format=other",
            "https://example.com/backend-api/wham/usage",
            "https://chatgpt.com/other",
            "https://api.anthropic.com/v1/messages",
        ] {
            assert_eq!(refused(url), unlisted, "{url}");
        }
        let posted = EndpointSource {
            method: "POST".to_owned(),
            ..codex.clone()
        };
        let refused = endpoint_address(&posted, allowed_endpoints());
        assert_eq!(refused.expect_err("a POST"), "it is not a GET");
    }
}

//! The usage read (ADR-062): an account's access token, read in memory for one call to its provider's usage address on
//! the allowlist, and dropped. The token is a local of one call. It is never written, refreshed, cached, logged, put in a
//! message or sent anywhere but the one address; what leaves is windows, or a fault in fixed words. This is the only
//! module that uses the credential store.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SharedClock;
use althar_kit::machine::spawner::Spawner;
use futures_util::future::BoxFuture;
use reqwest::header::{AUTHORIZATION, HeaderName, RETRY_AFTER};
use reqwest::{Method, Request};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::watch;
use url::Url;

use super::credentials::{KeychainRead, read_claude_keychain_field, read_token_field, security};
use super::pairs::{
    Allowed, EndpointSource, PathStep, TokenLocation, TokenSource, UsagePair, UsageSourceSpec,
    allowed_endpoints, endpoint_address, usage_pairs,
};
use super::{AccountUsage, UsageSource, said};
use crate::dates;
use crate::json::{number_in, parse};
use crate::paths::join;
use crate::registry::PaidBy;
use crate::secret::Secret;
use crate::system::System;
use crate::web::{NoReply, Web, bearer, header_value};

/// Why a read failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageFault {
    /// The provider refused the sign-in: it has expired, and the agent renews it when it next runs. Althar never does.
    Expired,
    /// The provider answered in another shape, or moved the address.
    SourceChanged,
    /// No answer: no network, a timeout, an error status or being asked to wait.
    Unreachable,
    /// There is no such source for the account, or it isn't allowed.
    NoSource,
}

/// Where the provider has just asked Althar to wait.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    /// Its Retry-After, as sent.
    pub retry_after: Option<String>,
    /// When Althar asks again, ISO 8601.
    pub until: String,
}

/// What a read of an account's usage address came to.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum EndpointRead {
    /// Its windows.
    Usage {
        /// The account's usage.
        usage: AccountUsage,
        /// These are the last windows, kept in memory while the provider isn't asked again.
        stale: bool,
    },
    /// The account has no plan sign-in for this read: it is paid another way (a key), or not signed in this way.
    None,
    /// It failed.
    Fault {
        /// Why.
        fault: UsageFault,
        /// What the person is told, in fixed words: never the answer or an error from the network.
        message: String,
        /// What went wrong in more words than the person is shown, for the log only.
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        /// The last windows read.
        #[serde(skip_serializing_if = "Option::is_none")]
        last: Option<AccountUsage>,
        /// Where the provider has just asked Althar to wait.
        #[serde(skip_serializing_if = "Option::is_none")]
        waiting: Option<Waiting>,
    },
}

/// The account a read is for: bound to its agent and provider, so a source is only used for its own pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageAccount {
    /// Its agent's id.
    pub agent: String,
    /// Its provider.
    pub provider: String,
    /// The account's home folder.
    pub home: String,
    /// Whether the account names its home (its variable set), rather than the agent's usual folder: Claude's keychain
    /// item differs by it.
    pub named: bool,
    /// The agent's version as its CLI says it, for a client name that carries one.
    pub agent_version: Option<String>,
}

/// One request: where, and what it says of who asks. Printed, it says neither.
pub(super) struct Ask {
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub token: Secret,
    /// How long the whole of it has, its answer's body too.
    pub within: Duration,
}

/// What came back: its status, how long it asks Althar to wait, and its body, read only where it is wanted.
pub(super) struct Answer {
    pub status: u16,
    pub retry_after: Option<String>,
    pub body: BoxFuture<'static, Option<Value>>,
}

pub(super) type Fetch =
    Arc<dyn Fn(Ask) -> BoxFuture<'static, Result<Answer, NoReply>> + Send + Sync>;

/// What a reader is built from. The runtime's (`UsageReader::new`) takes none of the sources or the allowlist from a
/// caller; only this module's tests build another.
pub(super) struct Policy {
    pub pairs: Vec<UsagePair>,
    pub allowed: Vec<Allowed>,
    pub fetch: Fetch,
    pub keychain: KeychainRead,
}

/// At most one call for an account this often, unless its source says longer, in milliseconds.
pub(super) const MIN_INTERVAL: i64 = 60_000;
/// The longest wait after being asked to.
const MAX_BACKOFF: i64 = 24 * 60 * 60_000;
/// The longest wait where the provider asks for one without saying how long.
const UNSAID_BACKOFF: i64 = 15 * 60_000;
/// How long a provider has to answer.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

/// What is kept of an account: windows, never a token.
#[derive(Clone, Default)]
struct Memory {
    usage: Option<AccountUsage>,
    not_before: i64,
    strikes: i32,
    /// What the last read said where it read no windows, said again while the account isn't asked.
    said: Option<EndpointRead>,
}

struct Inner {
    policy: Policy,
    clock: SharedClock,
    memory: Mutex<HashMap<String, Memory>>,
    /// A read under way for an account: a second asker gets its answer, not a second call.
    going: Mutex<HashMap<String, watch::Receiver<Option<EndpointRead>>>>,
}

/// Reads accounts' usage from their providers, with its own memory of when each account was last asked and what it said.
/// The runtime has one, shared by every caller.
#[derive(Clone)]
pub struct UsageReader {
    inner: Arc<Inner>,
    background: Background,
    /// The reads under way, which outlast whoever asked for them.
    scope: Arc<Scope>,
}

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn fault(fault: UsageFault, message: &str, last: Option<AccountUsage>) -> EndpointRead {
    EndpointRead::Fault {
        fault,
        message: message.to_owned(),
        detail: None,
        last,
        waiting: None,
    }
}

fn no_source(detail: String) -> EndpointRead {
    EndpointRead::Fault {
        fault: UsageFault::NoSource,
        message: said::UNKNOWN.to_owned(),
        detail: Some(detail),
        last: None,
        waiting: None,
    }
}

/// How long a 429 asks Althar to wait, in milliseconds, from its Retry-After (seconds, or a date); none where it doesn't
/// say.
fn retry_after(said: Option<&str>, now: i64) -> Option<i64> {
    let said = said.filter(|said| !althar_kit::js::trim(said).is_empty())?;
    let wait = match number_in(said) {
        Some(seconds) => (seconds * 1000.0) as i64,
        None => dates::date_parse(said)?.saturating_sub(now),
    };
    Some(wait.max(0))
}

/// The network, for a reader.
fn fetch_over(web: Web) -> Fetch {
    Arc::new(move |ask| {
        let web = web.clone();
        Box::pin(async move {
            let mut request = Request::new(Method::GET, ask.url);
            *request.timeout_mut() = Some(ask.within);
            for (name, value) in &ask.headers {
                let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| NoReply)?;
                request.headers_mut().insert(name, header_value(value)?);
            }
            request
                .headers_mut()
                .insert(AUTHORIZATION, bearer(&ask.token)?);
            let answer = web.send(request).await?;
            let wait = answer.headers().get(RETRY_AFTER);
            Ok(Answer {
                status: answer.status().as_u16(),
                retry_after: wait.map(|wait| String::from_utf8_lossy(wait.as_bytes()).into_owned()),
                body: Box::pin(async move {
                    let bytes = answer.bytes().await.ok()?;
                    let text = String::from_utf8_lossy(&bytes);
                    parse(text.strip_prefix('\u{feff}').unwrap_or(&text)).ok()
                }),
            })
        })
    })
}

impl UsageReader {
    /// The reader the runtime uses: the registry's sources, the fixed allowlist, and one memory shared by every caller.
    pub fn new(background: &Background, web: &Web, spawner: Arc<dyn Spawner>) -> Self {
        Self::built(
            background,
            Policy {
                pairs: usage_pairs().to_vec(),
                allowed: allowed_endpoints().to_vec(),
                fetch: fetch_over(web.clone()),
                keychain: security(spawner),
            },
        )
    }

    pub(super) fn built(background: &Background, policy: Policy) -> Self {
        Self {
            inner: Arc::new(Inner {
                policy,
                clock: background.clock().clone(),
                memory: Mutex::default(),
                going: Mutex::default(),
            }),
            background: background.clone(),
            scope: Arc::new(Scope::new()),
        }
    }

    /// One account's windows from the registry's source `source`, which must be one of the sources of the account's own
    /// (agent, provider) plan pair. After a limit error, a successful cached reading is gone past; failures and the
    /// provider's own waits still hold.
    pub async fn read(
        &self,
        source: &str,
        account: &UsageAccount,
        after_limit: bool,
    ) -> EndpointRead {
        // The source is the registry's, for this account's own pair: a caller names it, and cannot supply one.
        let own = |pair: &&UsagePair| {
            pair.agent == account.agent
                && pair.provider == account.provider
                && pair.pays == PaidBy::Plan
        };
        let sources = self.inner.policy.pairs.iter().filter(own);
        let named = sources
            .flat_map(|pair| &pair.sources)
            .find_map(|one| match one {
                UsageSourceSpec::Endpoint(one) if one.id == source => Some(&**one),
                _ => None,
            });
        let Some(source) = named else {
            return no_source("This account has no such usage source.".to_owned());
        };
        let url = match endpoint_address(source, &self.inner.policy.allowed) {
            Ok(url) => url,
            Err(why) => return no_source(format!("The usage source is not allowed: {why}.")),
        };
        let key = format!("{}\n{}", source.id, join(System::here(), &[&account.home]));
        let mut heard = self.under_way(key, source, url, account, after_limit);
        let read = heard.wait_for(Option::is_some).await;
        read.ok().and_then(|read| read.clone()).unwrap_or_else(|| {
            // The runtime is stopping.
            fault(UsageFault::Unreachable, said::NO_REPLY, None)
        })
    }

    /// The read under way for an account, started where there is none.
    fn under_way(
        &self,
        key: String,
        source: &EndpointSource,
        url: Url,
        account: &UsageAccount,
        after_limit: bool,
    ) -> watch::Receiver<Option<EndpointRead>> {
        let mut going = locked(&self.inner.going);
        // One whose work has gone without an answer isn't under way.
        if let Some(heard) = going.get(&key).filter(|heard| heard.has_changed().is_ok()) {
            return heard.clone();
        }
        let (tell, heard) = watch::channel(None);
        going.insert(key.clone(), heard.clone());
        let inner = Arc::clone(&self.inner);
        let (source, account) = (source.clone(), account.clone());
        let work = async move {
            let read = inner.run(&source, url, &account, &key, after_limit).await;
            locked(&inner.going).remove(&key);
            tell.send_replace(Some(read));
        };
        self.background.fork("a plan's usage", &self.scope, work);
        heard
    }
}

impl Inner {
    fn remember(&self, key: &str, memory: Memory) {
        locked(&self.memory).insert(key.to_owned(), memory);
    }

    /// A string of the account's own sign-in, from where its agent keeps it.
    async fn string_of(
        &self,
        token: &TokenSource,
        account: &UsageAccount,
        path: Option<&[PathStep]>,
    ) -> Option<Secret> {
        let location = match token {
            TokenSource::File { location } => TokenLocation {
                file: location.file.clone(),
                path: path.unwrap_or(&location.path).to_vec(),
            },
            TokenSource::Claude { path: own } => {
                // Claude Code's: its keychain item for the home on a Mac, else the file in it.
                let path = path.unwrap_or(own);
                let named = account.named.then_some(account.home.as_str());
                let kept = read_claude_keychain_field(named, path, &self.policy.keychain);
                if let Some(found) = kept.await {
                    return Some(found);
                }
                TokenLocation {
                    file: ".credentials.json".to_owned(),
                    path: path.to_vec(),
                }
            }
        };
        let home = account.home.clone();
        let read = move || read_token_field(home.as_ref(), &location);
        tokio::task::spawn_blocking(read).await.ok().flatten()
    }

    /// What is said without asking: within the interval, or waiting as the provider asked, the last windows, or what the
    /// last read said.
    fn kept(before: &Memory, at: i64, after_limit: bool) -> Option<EndpointRead> {
        let plain = before.usage.is_some() && before.strikes == 0 && before.said.is_none();
        if at >= before.not_before || (after_limit && plain) {
            return None;
        }
        // During a provider's own wait the last windows are shown. Other failures stay visible until a fresh read.
        if let (0, Some(said)) = (before.strikes, &before.said) {
            return Some(said.clone());
        }
        Some(match (&before.usage, &before.said) {
            (Some(usage), _) => EndpointRead::Usage {
                usage: usage.clone(),
                stale: true,
            },
            (None, Some(said)) => said.clone(),
            (None, None) => fault(UsageFault::Unreachable, said::RATE_LIMITED, None),
        })
    }

    /// Asks a provider with an account's token, which lives in this call only: none where it has no such sign-in.
    async fn asked(
        &self,
        source: &EndpointSource,
        url: Url,
        account: &UsageAccount,
    ) -> Option<Result<Answer, NoReply>> {
        let token = self.string_of(&source.token, account, None).await?;
        let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];
        let own = source.headers.iter();
        headers.extend(own.map(|(name, value)| (name.clone(), value.clone())));
        for named in &source.account_headers {
            let value = self
                .string_of(&source.token, account, Some(&named.path))
                .await;
            headers.extend(value.map(|value| (named.header.clone(), value.told().to_owned())));
        }
        if let Some(named) = &source.user_agent {
            let client = match &account.agent_version {
                Some(version) => named.known.replace("<version>", version),
                None => named.unknown.clone(),
            };
            headers.push(("User-Agent".to_owned(), client));
        }
        let ask = Ask {
            url,
            headers,
            token,
            within: ANSWERS_WITHIN,
        };
        Some((self.policy.fetch)(ask).await)
    }

    async fn run(
        &self,
        source: &EndpointSource,
        url: Url,
        account: &UsageAccount,
        key: &str,
        after_limit: bool,
    ) -> EndpointRead {
        let before = locked(&self.memory).get(key).cloned();
        let at = self.clock.now_millis();
        if let Some(before) = &before
            && let Some(kept) = Self::kept(before, at, after_limit)
        {
            return kept;
        }
        let before = before.unwrap_or_default();
        let every = source.every.unwrap_or(MIN_INTERVAL);
        // The interval is taken before anything is waited for, so no second read can start inside it.
        self.remember(
            key,
            Memory {
                not_before: at + every,
                said: None,
                ..before.clone()
            },
        );
        let failed = |why, message: &str, strikes, wait: i64| {
            let read = fault(why, message, before.usage.clone());
            // What it said, as it said it: a read failed for another reason isn't shown as a wait the provider asked for.
            self.remember(
                key,
                Memory {
                    usage: before.usage.clone(),
                    not_before: at.saturating_add(wait),
                    strikes,
                    said: Some(read.clone()),
                },
            );
            read
        };
        let answer = match self.asked(source, url, account).await {
            None => {
                let memory = Memory {
                    not_before: at + every,
                    said: Some(EndpointRead::None),
                    ..Memory::default()
                };
                self.remember(key, memory);
                return EndpointRead::None;
            }
            Some(Err(NoReply)) => {
                return failed(UsageFault::Unreachable, said::NO_REPLY, 0, every);
            }
            Some(Ok(answer)) => answer,
        };
        match answer.status {
            401 | 403 => return failed(UsageFault::Expired, "Sign-in expired.", 0, every),
            429 => {
                let strikes = before.strikes + 1;
                let unsaid = MIN_INTERVAL.saturating_mul(1 << strikes.min(20));
                let asked = retry_after(answer.retry_after.as_deref(), at);
                let wait = asked.unwrap_or(unsaid.min(UNSAID_BACKOFF));
                let wait = wait.max(every).min(MAX_BACKOFF);
                let mut read = failed(UsageFault::Unreachable, said::RATE_LIMITED, strikes, wait);
                if let EndpointRead::Fault { waiting, .. } = &mut read {
                    *waiting = Some(Waiting {
                        retry_after: answer.retry_after,
                        until: dates::iso(at + wait).unwrap_or_default(),
                    });
                }
                return read;
            }
            300..=399 => return failed(UsageFault::SourceChanged, said::UNKNOWN, 0, every),
            200..=299 => {}
            _ => return failed(UsageFault::Unreachable, said::PROVIDER_ERROR, 0, every),
        }
        let body = answer.body.await;
        let Some(Ok(windows)) = body.map(|body| source.windows(&body)) else {
            return failed(UsageFault::SourceChanged, said::UNKNOWN, 0, every);
        };
        // Stamped when it was asked, not when it came: what a session said on its way here may be the newer, and stays so
        // each time this is given again.
        let usage = AccountUsage {
            windows,
            source: UsageSource::Endpoint,
            observed_at: dates::iso(at).unwrap_or_default(),
            plan: None,
        };
        self.remember(
            key,
            Memory {
                usage: Some(usage.clone()),
                not_before: at + every,
                ..Memory::default()
            },
        );
        EndpointRead::Usage {
            usage,
            stale: false,
        }
    }
}

#[cfg(test)]
mod tests;

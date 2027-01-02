//! The network as Althar itself asks it: code hosts and trackers, a provider's usage, Copilot's models, the person's MCP
//! servers. Over HTTP/1.1, as the TypeScript's `fetch` goes: by the proxy the environment names, trusting the certificates
//! this computer trusts beside Mozilla's own, following no redirect. What a request carries, a token among it, is in none of
//! its errors: one that got no answer says only that.

mod proxies;
mod secret;

use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use rustls::{ClientConfig, RootCertStore};

pub use proxies::Proxies;
pub use secret::Secret;

/// How long a connection nothing goes over is kept for the next request, as Node keeps one.
const KEPT: Duration = Duration::from_secs(4);

/// How long a connection has to open, as Node gives one.
const OPENS_WITHIN: Duration = Duration::from_secs(10);

/// How many redirects are followed.
const REDIRECTS: usize = 5;

/// No answer: no network, a proxy that can't be used, a time limit reached, a stream cut off. Never why, as an error of
/// the network's own can name what was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("No reply.")]
pub struct NoReply;

/// Why there was no answer, for who has to say which: what failed on the way, never what was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unanswered {
    pub why: Why,
    /// What the network said of it, in its own words, without the address: for a log, never for the person.
    pub said: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Its name has no address here.
    Lookup,
    /// Nothing there took the connection, or kept it.
    Connect,
    /// It took too long.
    Slow,
}

impl From<reqwest::Error> for Unanswered {
    fn from(error: reqwest::Error) -> Self {
        let (connecting, late) = (error.is_connect(), error.is_timeout());
        let error = error.without_url();
        let mut said = Vec::new();
        let mut at: Option<&dyn std::error::Error> = Some(&error);
        while let Some(error) = at {
            said.push(error.to_string());
            at = error.source();
        }
        // As the connector names it, whatever the system said.
        let unknown = said.iter().any(|said| said == "dns error");
        let why = match (unknown, late && !connecting) {
            (true, _) => Why::Lookup,
            (_, true) => Why::Slow,
            _ => Why::Connect,
        };
        let said = said.join(" <- ");
        Self { why, said }
    }
}

/// The network, as Althar asks it. Its copies share their connections and the proxy they go by.
#[derive(Clone)]
pub struct Web {
    shared: Arc<Shared>,
}

struct Shared {
    proxies: Arc<RwLock<Proxies>>,
    /// Made at the first request: reading the certificates this computer trusts takes a while on a Mac.
    client: OnceLock<Option<reqwest::Client>>,
    /// One that follows a redirect, within the origin it asked.
    within_origin: OnceLock<Option<reqwest::Client>>,
}

impl Web {
    /// The network by these proxies.
    pub fn new(proxies: Proxies) -> Self {
        Self {
            shared: Arc::new(Shared {
                proxies: Arc::new(RwLock::new(proxies)),
                client: OnceLock::new(),
                within_origin: OnceLock::new(),
            }),
        }
    }

    /// Goes by these proxies from here on, as a laptop's change between the office and home.
    pub fn follow(&self, proxies: Proxies) {
        *self
            .shared
            .proxies
            .write()
            .unwrap_or_else(PoisonError::into_inner) = proxies;
    }

    /// The client requests are made with: none where it couldn't be made.
    async fn client(&self) -> Result<reqwest::Client, NoReply> {
        self.made(|shared| &shared.client, Policy::none).await
    }

    /// The client a server of the person's is asked with: it follows a redirect that keeps what was asked, and only to
    /// where the server is, as what signs a request in is the server's alone. None where the address's proxy can't be
    /// used.
    pub async fn client_within_origin(&self, url: &str) -> Result<reqwest::Client, NoReply> {
        self.usable(&reqwest::Url::parse(url).map_err(|_| NoReply)?)?;
        let policy = || {
            Policy::custom(|attempt| {
                let from = attempt.previous().last();
                let kept = matches!(attempt.status().as_u16(), 307 | 308);
                let within = from.is_some_and(|from| within_origin(from, attempt.url()));
                if kept && within && attempt.previous().len() <= REDIRECTS {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            })
        };
        self.made(|shared| &shared.within_origin, policy).await
    }

    async fn made(
        &self,
        which: fn(&Shared) -> &OnceLock<Option<reqwest::Client>>,
        redirects: fn() -> Policy,
    ) -> Result<reqwest::Client, NoReply> {
        if let Some(made) = which(&self.shared).get() {
            return made.clone().ok_or(NoReply);
        }
        let shared = Arc::clone(&self.shared);
        let made = move || {
            let make = || client(&shared.proxies, redirects());
            which(&shared).get_or_init(make).clone()
        };
        // Reads the system's certificates.
        let made = tokio::task::spawn_blocking(made).await;
        made.ok().flatten().ok_or(NoReply)
    }

    /// Whether an address can be asked: never past the person's proxy because Althar can't read which it is.
    fn usable(&self, url: &reqwest::Url) -> Result<(), NoReply> {
        let proxies = self.shared.proxies.read();
        let proxies = proxies.unwrap_or_else(PoisonError::into_inner);
        proxies.to(url).map(drop).map_err(|_| NoReply)
    }

    /// Sends a request and gives the answer once its head has come, whatever its status.
    pub async fn send(&self, request: reqwest::Request) -> Result<reqwest::Response, NoReply> {
        self.usable(request.url())?;
        let client = self.client().await?;
        client.execute(request).await.map_err(|_| NoReply)
    }

    /// The same, for who has to say why none came.
    pub async fn try_send(
        &self,
        request: reqwest::Request,
    ) -> Result<reqwest::Response, Unanswered> {
        let unusable = |_| Unanswered {
            why: Why::Connect,
            said: "the proxy can't be used".to_owned(),
        };
        self.usable(request.url()).map_err(unusable)?;
        let client = self.client().await.map_err(unusable)?;
        Ok(client.execute(request).await?)
    }
}

/// A header's value, without the space around it, as `fetch` takes one; what can't be one sends no request.
pub fn header_value(text: &str) -> Result<HeaderValue, NoReply> {
    let text = text.trim_matches([' ', '\t', '\r', '\n']);
    HeaderValue::from_str(text).map_err(|_| NoReply)
}

/// The header that sends a token to where it is for, which nothing prints.
pub fn bearer(token: &Secret) -> Result<HeaderValue, NoReply> {
    let mut value = header_value(&format!("Bearer {}", token.told()))?;
    value.set_sensitive(true);
    Ok(value)
}

/// Whether an address is where another is: the same scheme, host and port, or its `https:` form.
pub fn within_origin(from: &reqwest::Url, to: &reqwest::Url) -> bool {
    let safer = from.scheme() == "http" && to.scheme() == "https";
    let place = from.host_str() == to.host_str()
        && (from.origin() == to.origin()
            || (safer && from.port().is_none() && to.port().is_none()));
    place && from.username() == to.username() && from.password() == to.password()
}

fn client(proxies: &Arc<RwLock<Proxies>>, redirects: Policy) -> Option<reqwest::Client> {
    let proxies = Arc::clone(proxies);
    let by = move |url: &reqwest::Url| {
        let proxies = proxies.read().unwrap_or_else(PoisonError::into_inner);
        proxies.to(url).ok().flatten()
    };
    // As Node's `fetch` says of itself, where a request says nothing else.
    let said = [
        (header::ACCEPT_LANGUAGE, "*"),
        (header::CONNECTION, "keep-alive"),
        (HeaderName::from_static("sec-fetch-mode"), "cors"),
        (header::USER_AGENT, "node"),
    ];
    let said = said.map(|(name, value)| (name, HeaderValue::from_static(value)));
    reqwest::Client::builder()
        .default_headers(HeaderMap::from_iter(said))
        .tls_backend_preconfigured(tls()?)
        .http1_only()
        .no_proxy()
        .proxy(reqwest::Proxy::custom(by))
        .redirect(redirects)
        .referer(false)
        .retry(reqwest::retry::never())
        .connect_timeout(OPENS_WITHIN)
        .pool_idle_timeout(KEPT)
        .build()
        .ok()
}

/// The certificates trusted: Mozilla's, as Node brings them, and those this computer trusts, a company's own among them
/// (`--use-system-ca`), as its own GitLab or Jira often needs. `SSL_CERT_FILE` and `SSL_CERT_DIR` name others on Linux, as
/// they do for Node. It reads the disk.
pub fn trusted() -> RootCertStore {
    let mut roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let own = rustls_native_certs::load_native_certs();
    if !own.errors.is_empty() {
        tracing::warn!(
            unread = own.errors.len(),
            "Some of the certificates this computer trusts couldn’t be read."
        );
    }
    roots.add_parsable_certificates(own.certs);
    roots
}

fn tls() -> Option<ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(trusted())
        .with_no_client_auth();
    Some(config)
}

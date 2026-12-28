//! The network itself: HTTP/1.1 by the proxy the environment names, trusting the certificates this computer trusts beside
//! Mozilla's own, as the TypeScript's `fetch` goes. What a request carries, a token among it, is in none of its errors.
//!
//! A redirect is followed here, by hand: what signs a request in goes only to the place it was for, and what a request
//! sends goes nowhere it wasn't sent.

mod proxies;

use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::BoxFuture;
use futures_util::{StreamExt as _, TryStreamExt as _};
use reqwest::Method;
use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use rustls::{ClientConfig, RootCertStore};
use url::Url;

pub use proxies::Proxies;

use crate::http::{
    CUT_OFF, Fetch, Headers, NoReply, REDIRECTS_FOLLOWED, Redirects, Request, Response, UNANSWERED,
    redirects,
};

/// How long a connection nothing goes over is kept for the next request, as Node keeps one.
const KEPT: Duration = Duration::from_secs(4);

/// How long a connection has to open, as Node gives one.
const OPENS_WITHIN: Duration = Duration::from_secs(10);

/// The headers that say nothing of the account or the service, which go on with a request that leaves it.
const EVERYWHERE: &[&str] = &["user-agent", "accept"];

/// The network, as Althar asks it. Its copies share their connections and the proxy they go by.
#[derive(Clone)]
pub struct Web {
    shared: Arc<Shared>,
}

struct Shared {
    proxies: Arc<RwLock<Proxies>>,
    /// Made at the first request: reading the certificates this computer trusts takes a while on a Mac.
    client: OnceLock<Option<reqwest::Client>>,
}

impl Web {
    /// The network by these proxies.
    pub fn new(proxies: Proxies) -> Self {
        Self {
            shared: Arc::new(Shared {
                proxies: Arc::new(RwLock::new(proxies)),
                client: OnceLock::new(),
            }),
        }
    }

    /// Goes by these proxies from here on, as a laptop's change between the office and home.
    pub fn follow(&self, proxies: Proxies) {
        let held = self.shared.proxies.write();
        *held.unwrap_or_else(PoisonError::into_inner) = proxies;
    }

    async fn client(&self) -> Result<reqwest::Client, NoReply> {
        if let Some(made) = self.shared.client.get() {
            return made.clone().ok_or(UNANSWERED);
        }
        let shared = Arc::clone(&self.shared);
        let made = move || {
            let make = || client(&shared.proxies);
            shared.client.get_or_init(make).clone()
        };
        // Reads the system's certificates.
        let made = tokio::task::spawn_blocking(made).await;
        made.ok().flatten().ok_or(UNANSWERED)
    }

    /// Sends a request once, whatever it is answered.
    async fn once(&self, request: &Request, url: &Url) -> Result<reqwest::Response, NoReply> {
        {
            // Never past the person's proxy because Althar can't read which it is.
            let proxies = self.shared.proxies.read();
            let proxies = proxies.unwrap_or_else(PoisonError::into_inner);
            proxies.to(url)?;
        }
        let method = Method::from_bytes(request.method.as_bytes()).map_err(|_| UNANSWERED)?;
        let mut sent = reqwest::Request::new(method, url.clone());
        for (name, value) in request.headers.iter() {
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| UNANSWERED)?;
            sent.headers_mut().insert(name, header_value(value)?);
        }
        if let Some(authorization) = &request.authorization {
            let mut value = header_value(authorization.told())?;
            value.set_sensitive(true);
            sent.headers_mut().insert(header::AUTHORIZATION, value);
        }
        *sent.body_mut() = request.body.clone().map(reqwest::Body::from);
        let client = self.client().await?;
        client.execute(sent).await.map_err(|_| UNANSWERED)
    }

    async fn asked(&self, mut request: Request) -> Result<Response, NoReply> {
        let mut at = Url::parse(&request.url).map_err(|_| UNANSWERED)?;
        for hop in 0.. {
            let answer = self.once(&request, &at).await?;
            let next = match request.redirects {
                Redirects::Manual => None,
                Redirects::Follow => next(&mut request, &at, &answer),
            };
            match next {
                None => return Ok(said(answer)),
                Some(_) if hop == REDIRECTS_FOLLOWED => break,
                Some(next) => at = next,
            }
        }
        Err(UNANSWERED)
    }
}

impl Fetch for Web {
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        Box::pin(self.asked(request))
    }
}

/// Where an answer sends a request on to, and the request made what goes there: none where it stops here. One that leaves the
/// place it was for goes without what signs it in and without the service's own headers, and one that would take a body
/// along doesn't go at all.
fn next(request: &mut Request, at: &Url, answer: &reqwest::Response) -> Option<Url> {
    let status = answer.status().as_u16();
    if !redirects(status) {
        return None;
    }
    let location = answer.headers().get(header::LOCATION)?.to_str().ok()?;
    let to = at.join(location).ok()?;
    if !matches!(to.scheme(), "http" | "https") {
        return None;
    }
    let read = matches!(request.method.as_str(), "GET" | "HEAD");
    let becomes_a_read = !read && (status == 303 || (request.method == "POST" && status < 303));
    let within = within_origin(at, &to);
    if !within && !becomes_a_read && request.body.is_some() {
        return None;
    }
    if becomes_a_read {
        request.method = "GET".to_owned();
        request.body = None;
    }
    if !within {
        request.authorization = None;
        request.headers.keep(EVERYWHERE);
    }
    Some(to)
}

/// Whether an address is where another is: the same scheme, host and port, or its `https:` form.
fn within_origin(from: &Url, to: &Url) -> bool {
    let safer = from.scheme() == "http" && to.scheme() == "https";
    let place = from.host_str() == to.host_str()
        && (from.origin() == to.origin()
            || (safer && from.port().is_none() && to.port().is_none()));
    place && from.username() == to.username() && from.password() == to.password()
}

/// An answer, its body as it comes.
fn said(answer: reqwest::Response) -> Response {
    let mut headers = Headers::new();
    for (name, value) in answer.headers() {
        // As `fetch` reads one: each byte a character.
        let value: String = value
            .as_bytes()
            .iter()
            .map(|byte| char::from(*byte))
            .collect();
        headers.add(name.as_str(), value);
    }
    Response {
        status: answer.status().as_u16(),
        headers,
        body: answer.bytes_stream().map_err(|_| CUT_OFF).boxed(),
    }
}

/// A header's value, without the space around it, as `fetch` takes one; what can't be one sends no request.
fn header_value(text: &str) -> Result<HeaderValue, NoReply> {
    let text = text.trim_matches([' ', '\t', '\r', '\n']);
    HeaderValue::from_maybe_shared(Bytes::copy_from_slice(text.as_bytes())).map_err(|_| UNANSWERED)
}

fn client(proxies: &Arc<RwLock<Proxies>>) -> Option<reqwest::Client> {
    let proxies = Arc::clone(proxies);
    let by = move |url: &Url| {
        let proxies = proxies.read().unwrap_or_else(PoisonError::into_inner);
        proxies.to(url).ok().flatten()
    };
    // As Node's `fetch` says of itself, where a request says nothing else.
    let said = [
        (header::ACCEPT_LANGUAGE, "*"),
        (header::CONNECTION, "keep-alive"),
        (HeaderName::from_static("sec-fetch-mode"), "cors"),
    ];
    let said = said.map(|(name, value)| (name, HeaderValue::from_static(value)));
    reqwest::Client::builder()
        .default_headers(HeaderMap::from_iter(said))
        .tls_backend_preconfigured(tls()?)
        .http1_only()
        .no_proxy()
        .proxy(reqwest::Proxy::custom(by))
        .redirect(Policy::none())
        .referer(false)
        .retry(reqwest::retry::never())
        .connect_timeout(OPENS_WITHIN)
        .pool_idle_timeout(KEPT)
        .build()
        .ok()
}

/// The certificates trusted: Mozilla's, as Node brings them, and those this computer trusts, a company's own among them, as
/// its own GitLab, Bitbucket or Jira often needs. `SSL_CERT_FILE` and `SSL_CERT_DIR` name others on Linux, as they do for
/// Node.
fn tls() -> Option<ClientConfig> {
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
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Some(config)
}

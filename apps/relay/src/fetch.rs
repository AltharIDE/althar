//! Fetching the trust bundle (PROTOCOL.md §6): an HTTPS GET every 30 seconds, offered to the node's trust.
//!
//! The client is hyper's HTTP/1.1 connection over tokio-rustls, both already in the relay for its own reasons, with
//! a fresh connection per fetch: one small request twice a minute needs no pool, no redirects and no proxy
//! support, and a larger client (reqwest) would bring all three and a second TLS stack's worth of dependencies.
//! Every fetch is bounded in time and size.

use std::{sync::Arc, time::Duration};

use bytes::Bytes;
use http::{Request, StatusCode, Uri, header};
use http_body_util::{BodyExt, Empty, Limited};
use hyper_util::rt::TokioIo;
use rustls::{ClientConfig, pki_types::ServerName};
use thiserror::Error;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tracing::{debug, info, warn};

use crate::{
    node::Node,
    trust::{MAX_BYTES, Offer, TrustError},
};

/// Why a fetch failed.
#[derive(Debug, Error)]
pub enum FetchError {
    /// The URL can't be fetched from.
    #[error("bad trust URL: {0}")]
    Url(&'static str),
    /// Connecting, TLS or HTTP failed.
    #[error("{0}")]
    Connection(String),
    /// The server answered with something other than 200.
    #[error("the trust URL answered {0}")]
    Status(StatusCode),
    /// The body was larger than any bundle.
    #[error("the answer was larger than any trust bundle")]
    TooLarge,
    /// No answer in time.
    #[error("no answer in time")]
    Timeout,
}

/// Fetches one URL over HTTPS.
#[derive(Clone)]
pub struct Fetcher {
    uri: Uri,
    host: String,
    port: u16,
    name: ServerName<'static>,
    tls: Arc<ClientConfig>,
}

impl std::fmt::Debug for Fetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fetcher").field("uri", &self.uri).finish()
    }
}

impl Fetcher {
    /// A fetcher for an `https://` URL, trusting `tls`'s authorities.
    pub fn new(url: &str, tls: ClientConfig) -> Result<Self, FetchError> {
        let uri: Uri = url.parse().map_err(|_| FetchError::Url("not a URL"))?;
        if uri.scheme_str() != Some("https") {
            return Err(FetchError::Url("not https"));
        }
        let authority = uri.authority().ok_or(FetchError::Url("no host"))?;
        if authority.as_str().contains('@') {
            return Err(FetchError::Url("credentials in the URL"));
        }
        let host = authority
            .host()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned();
        let name = ServerName::try_from(host.clone()).map_err(|_| FetchError::Url("bad host"))?;
        Ok(Self {
            port: authority.port_u16().unwrap_or(443),
            host,
            name,
            tls: Arc::new(tls),
            uri,
        })
    }

    /// GETs the URL, within `within`, and returns its body.
    pub async fn fetch(&self, within: Duration) -> Result<Vec<u8>, FetchError> {
        tokio::time::timeout(within, self.get())
            .await
            .map_err(|_| FetchError::Timeout)?
    }

    async fn get(&self) -> Result<Vec<u8>, FetchError> {
        let failed = |error: &dyn std::fmt::Display| FetchError::Connection(error.to_string());
        let socket = TcpStream::connect((self.host.as_str(), self.port))
            .await
            .map_err(|error| failed(&error))?;
        let tls = TlsConnector::from(self.tls.clone())
            .connect(self.name.clone(), socket)
            .await
            .map_err(|error| failed(&error))?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
            .await
            .map_err(|error| failed(&error))?;
        let connection = tokio::spawn(connection);
        let path = self
            .uri
            .path_and_query()
            .map_or("/", |path| path.as_str())
            .to_owned();
        let host = match self.port {
            443 => self.host.clone(),
            port => format!("{}:{port}", self.uri.host().unwrap_or(&self.host)),
        };
        let request = Request::get(path)
            .header(header::HOST, host)
            .header(
                header::USER_AGENT,
                concat!("althar-relay/", env!("CARGO_PKG_VERSION")),
            )
            .header(header::ACCEPT, "application/json")
            .body(Empty::<Bytes>::new())
            .map_err(|error| failed(&error))?;
        let result = async {
            let response = sender
                .send_request(request)
                .await
                .map_err(|error| failed(&error))?;
            if response.status() != StatusCode::OK {
                return Err(FetchError::Status(response.status()));
            }
            let body = Limited::new(response.into_body(), MAX_BYTES)
                .collect()
                .await
                .map_err(|_| FetchError::TooLarge)?;
            Ok(body.to_bytes().to_vec())
        }
        .await;
        connection.abort();
        result
    }
}

/// Fetches the bundle now and every `trust.every`, offering each to the node's trust, until the node stops.
pub async fn run(node: Arc<Node>, fetcher: Fetcher) {
    let mut every = tokio::time::interval(node.config.trust.every);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut failing = false;
    loop {
        tokio::select! {
            _ = every.tick() => {}
            () = node.stop.cancelled() => return,
        }
        let fetched = fetcher.fetch(node.config.timings.trust_fetch).await;
        let raw = match fetched {
            Ok(raw) => raw,
            Err(error) => {
                node.metrics.trust_fetches.get("failed").inc();
                if failing {
                    debug!(%error, "fetching the trust bundle failed again");
                } else {
                    warn!(%error, "fetching the trust bundle failed");
                    failing = true;
                }
                continue;
            }
        };
        failing = false;
        match node.trust.offer(raw, node.clock.now()).await {
            Ok(Offer::Accepted { seq }) => {
                node.metrics.trust_fetches.get("accepted").inc();
                node.observe_trust();
                info!(seq, "trust bundle accepted");
            }
            Ok(Offer::Stale { held, offered }) => {
                node.metrics.trust_fetches.get("stale").inc();
                if offered < held {
                    warn!(
                        held,
                        offered,
                        "the trust URL served an older bundle than the one held; kept the newer"
                    );
                }
            }
            Err(TrustError::Store(error)) => {
                node.metrics.trust_fetches.get("failed").inc();
                warn!(%error, "couldn't store a new trust bundle, so it isn't used");
            }
            Err(TrustError::NotYet(issued_at)) => {
                node.metrics.trust_fetches.get("early").inc();
                info!(%issued_at, "the trust URL served a bundle issued ahead of this node's clock; it's taken once in force");
            }
            Err(error) => {
                node.metrics.trust_fetches.get("rejected").inc();
                warn!(%error, "the trust URL served a bundle that isn't valid");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> ClientConfig {
        match crate::tls::https_client(None) {
            Ok(config) => config,
            Err(error) => panic!("{error}"),
        }
    }

    async fn listening() -> (tokio::net::TcpListener, String) {
        let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
            panic!("a port");
        };
        let Ok(address) = listener.local_addr() else {
            panic!("an address");
        };
        (
            listener,
            format!("https://127.0.0.1:{}/trust", address.port()),
        )
    }

    #[test]
    fn takes_only_https_urls_with_a_host() {
        let fetcher = Fetcher::new("https://cloud.althar.ai/v1/relay/trust", client());
        // Logged by its URL alone.
        assert!(fetcher.is_ok_and(|fetcher| format!("{fetcher:?}")
            == r#"Fetcher { uri: https://cloud.althar.ai/v1/relay/trust }"#));
        let with_port = Fetcher::new("https://127.0.0.1:8443/trust?region=eu", client());
        assert!(with_port.is_ok_and(|fetcher| fetcher.port == 8443 && fetcher.host == "127.0.0.1"));
        for url in [
            "http://cloud.althar.ai/trust",
            "https://user:secret@cloud.althar.ai/trust",
            "cloud.althar.ai/trust",
            "https:///trust",
        ] {
            assert!(Fetcher::new(url, client()).is_err(), "{url}");
        }
    }

    #[tokio::test]
    async fn fails_cleanly_when_nothing_answers() {
        let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
            panic!("a port");
        };
        let Ok(address) = listener.local_addr() else {
            panic!("an address");
        };
        drop(listener);
        let Ok(fetcher) = Fetcher::new(
            &format!("https://127.0.0.1:{}/trust", address.port()),
            client(),
        ) else {
            panic!("a fetcher");
        };
        let result = fetcher.fetch(Duration::from_secs(5)).await;
        assert!(
            matches!(result, Err(FetchError::Connection(_))),
            "{result:?}"
        );
        // Something that answers, but not with TLS.
        let (listener, url) = listening().await;
        tokio::spawn(async move { drop(listener.accept().await) });
        let Ok(fetcher) = Fetcher::new(&url, client()) else {
            panic!("a fetcher");
        };
        let result = fetcher.fetch(Duration::from_secs(5)).await;
        assert!(
            matches!(result, Err(FetchError::Connection(_))),
            "{result:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn gives_up_on_a_server_that_never_answers() {
        let (listener, url) = listening().await;
        tokio::spawn(async move {
            let _connection = listener.accept().await;
            std::future::pending::<()>().await
        });
        let Ok(fetcher) = Fetcher::new(&url, client()) else {
            panic!("a fetcher");
        };
        let result = fetcher.fetch(Duration::from_secs(5)).await;
        assert!(matches!(result, Err(FetchError::Timeout)), "{result:?}");
    }
}

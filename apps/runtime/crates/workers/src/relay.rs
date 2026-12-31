//! An operator's own relay for workers that can't reach the workspace (`connectHomeRelay`,
//! packages/worker-protocol/src/relay/relayClient.ts): the workspace dials it, and once a worker has dialled the other end, what
//! it carries is that worker's own TLS with the workspace, taken as a connection on the workers' port. The relay reads none of it.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http::HeaderValue;
use http::header::AUTHORIZATION;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::{WebSocketStream, client_async_with_config};
use url::Url;

use crate::listener::Listener;

/// The longest a frame is.
const MOST_FRAME: usize = 256 * 1024;
/// What the relay says once both ends are there.
const READY: &[u8] = &[1];
const DIAL_WITHIN: Duration = Duration::from_secs(5);
/// How long before it is dialled again, twice as long each time to a most.
const FIRST_WAIT: Duration = Duration::from_millis(250);
const LONGEST_WAIT: Duration = Duration::from_secs(5);
/// How much waits between the relay and the port, each way.
const HELD: usize = 32 * 1024;
const TOKEN: usize = 43;

/// Where the relay is, the credential it knows the workspace by, and the only authority it is trusted by.
#[derive(Clone)]
pub(crate) struct HomeRelay {
    url: Url,
    host: ServerName<'static>,
    authorization: HeaderValue,
    trusted: Arc<RootCertStore>,
}

impl HomeRelay {
    /// The link; none where it isn't the workspace's end of a route at a relay reached over TLS, with its credential.
    pub(crate) fn of(url: &str, token: &str, trusted: Arc<RootCertStore>) -> Option<Self> {
        let url = Url::parse(url).ok()?;
        let route = url.path().strip_prefix("/v1/worker-relay/")?;
        let is_link = url.scheme() == "wss"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().unwrap_or_default().is_empty()
            && url.fragment().unwrap_or_default().is_empty()
            && route
                .strip_suffix("/home")
                .is_some_and(|route| crate::is_protocol_id(route, "wrl_"));
        let is_token = token.len() == TOKEN
            && token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
        if !is_link || !is_token || trusted.is_empty() {
            return None;
        }
        let named = url.host_str()?.trim_matches(['[', ']']).to_owned();
        let mut authorization = HeaderValue::from_str(&format!("Bearer {token}")).ok()?;
        authorization.set_sensitive(true);
        Some(Self {
            host: ServerName::try_from(named).ok()?,
            url,
            authorization,
            trusted,
        })
    }

    /// Keeps a way through the relay to the port open in `scope`, dialled again as each ends.
    pub(crate) fn keep(self, listener: Listener, background: &Background, scope: &Scope) {
        background.run("the workers' relay", scope, |looping| async move {
            let mut wait = FIRST_WAIT;
            loop {
                let dialled = tokio::time::timeout(DIAL_WITHIN, self.dial()).await;
                if let Ok(Some(mut socket)) = dialled
                    && is_paired(&mut socket).await
                {
                    wait = FIRST_WAIT;
                    let (ours, theirs) = tokio::io::duplex(HELD);
                    listener.inject(theirs, || {});
                    carry(socket, ours).await;
                }
                looping.sleep(wait).await;
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        });
    }

    async fn dial(&self) -> Option<Carried> {
        let host = self.url.host_str()?.trim_matches(['[', ']']);
        let port = self.url.port_or_known_default()?;
        let socket = TcpStream::connect((host, port)).await.ok()?;
        let _ = socket.set_nodelay(true);
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
            .ok()?
            .with_root_certificates(self.trusted.clone())
            .with_no_client_auth();
        let tls = TlsConnector::from(Arc::new(config));
        let socket = tls.connect(self.host.clone(), socket).await.ok()?;
        let mut request = self.url.as_str().into_client_request().ok()?;
        let headers = request.headers_mut();
        headers.insert(AUTHORIZATION, self.authorization.clone());
        let config = WebSocketConfig::default()
            .max_message_size(Some(MOST_FRAME))
            .max_frame_size(Some(MOST_FRAME));
        let opened = client_async_with_config(request, socket, Some(config)).await;
        opened.ok().map(|(socket, _)| socket)
    }
}

type Carried = WebSocketStream<TlsStream<TcpStream>>;

/// Waits for a worker at the other end, as long as that takes: false where the relay ends or says anything else first.
async fn is_paired(socket: &mut Carried) -> bool {
    while let Some(Ok(message)) = socket.next().await {
        match message {
            Message::Ping(_) | Message::Pong(_) => {}
            message => return matches!(message, Message::Binary(said) if *said == *READY),
        }
    }
    false
}

/// Carries both ways until either end is over.
async fn carry(socket: Carried, port: DuplexStream) {
    let (mut to_relay, mut from_relay) = socket.split();
    let (mut from_port, mut to_port) = tokio::io::split(port);
    let out = async {
        let mut held = vec![0; HELD];
        while let Ok(count @ 1..) = from_port.read(&mut held).await {
            let frame = Message::Binary(Bytes::copy_from_slice(&held[..count]));
            if to_relay.send(frame).await.is_err() {
                return;
            }
        }
    };
    let back = async {
        while let Some(Ok(message)) = from_relay.next().await {
            let written = match message {
                Message::Binary(bytes) => to_port.write_all(&bytes).await,
                Message::Ping(_) | Message::Pong(_) => Ok(()),
                _ => return,
            };
            if written.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = out => {}
        () = back => {}
    }
}

#[cfg(test)]
mod tests {
    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::pem::PemObject;

    use super::*;

    #[test]
    fn only_the_workspaces_end_of_a_route_over_tls_with_its_credential_is_a_link() {
        let authority = althar_rt_reach::certificates::new_authority("relay", 0).unwrap();
        let mut trusted = RootCertStore::empty();
        let certificate = CertificateDer::from_pem_slice(authority.certificate.as_bytes());
        trusted.add(certificate.unwrap()).unwrap();
        let trusted = Arc::new(trusted);
        let route = format!("wrl_{}", "a".repeat(32));
        let url = format!("wss://relay.example:7443/v1/worker-relay/{route}/home");
        let token = "a".repeat(TOKEN);
        let link = HomeRelay::of(&url, &token, trusted.clone()).unwrap();
        assert!(link.authorization.is_sensitive());
        for other in [
            url.replace("wss:", "ws:"),
            url.replace("relay.example", "me@relay.example"),
            url.replace("relay.example", "me:it@relay.example"),
            format!("{url}?a=1"),
            format!("{url}#here"),
            format!("{url}/more"),
            url.replace("/home", "/worker"),
            url.replace("/v1/", "/v2/"),
            url.replace(&route, "wrl_1"),
        ] {
            assert!(
                HomeRelay::of(&other, &token, trusted.clone()).is_none(),
                "{other}"
            );
        }
        for other in ["a".repeat(TOKEN - 1), format!("{}=", "a".repeat(TOKEN - 1))] {
            assert!(HomeRelay::of(&url, &other, trusted.clone()).is_none());
        }
        assert!(HomeRelay::of(&url, &token, Arc::new(RootCertStore::empty())).is_none());
    }
}

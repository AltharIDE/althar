//! The workspace's own network (packages/runtime/tests/api/clients/networkApi.test.ts): a request for another name, or from
//! another's page, is refused before anything is read of it, an upgrade as well as a question.

#[path = "support/home.rs"]
mod support;

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_rt_reach::certificates::{Served, self_signed};
use althar_rt_reach::door::{ServesApi, SocketIn, SocketOut};
use althar_rt_reach::network::{Listens, NetworkListener, NetworkOptions};
use althar_wire::generated::ClientIdentity;
use futures_util::future::BoxFuture;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use support::{NOW, home_of};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

struct Nobody;

impl ServesApi for Nobody {
    fn serve(&self, _: ClientIdentity, _: SocketIn, _: SocketOut) -> BoxFuture<'static, ()> {
        panic!("nobody is let in here")
    }
}

/// What a request is answered: its status, and what it says after its head.
async fn asks(tls: &TlsConnector, port: u16, request: String) -> (u16, String) {
    let socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let name = ServerName::try_from("mac.local").unwrap();
    let mut socket = tls.connect(name, socket).await.unwrap();
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut said = Vec::new();
    // Each asks to be let go of, so its answer is all there is.
    let read = tokio::time::timeout(Duration::from_secs(10), socket.read_to_end(&mut said));
    let _ = read.await.unwrap();
    let said = String::from_utf8(said).unwrap();
    let (head, body) = said.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, body.to_owned())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refuses_a_request_for_another_name_or_from_anothers_page() {
    let home = home_of(&format!("home_{:032}", 1)).await;
    // Good now, whenever that is: the client reads the computer's own clock.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = i64::try_from(now.unwrap().as_millis()).unwrap().max(NOW);
    let made = self_signed("Althar", &["mac.local".to_owned()], now, None).unwrap();
    let mut roots = rustls::RootCertStore::empty();
    let certificate = CertificateDer::from_pem_slice(made.certificate.as_bytes()).unwrap();
    roots.add(certificate).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let tls = TlsConnector::from(Arc::new(client));

    let scope = Scope::new();
    let on = Listens {
        identities: home.identities.clone(),
        pairings: home.pairings.clone(),
        serves: Arc::new(Nobody),
        clock: home.clock.shared(),
        background: Background::new(home.clock.shared()),
    };
    let options = NetworkOptions {
        origin: "https://mac.local:0".to_owned(),
        address: "127.0.0.1:0".parse().unwrap(),
        served: Served {
            certificate: made.certificate.into_bytes(),
            key: made.key.into_bytes(),
            authority: None,
        },
        version: "0.0.0".to_owned(),
        confirmed_by: None,
    };
    let listener = NetworkListener::open(&on, &scope, options).await.unwrap();
    let port = listener.port();
    let own = format!("mac.local:{port}");
    let refused = "{\"error\":\"ConnectionRefused\"}";
    let page = |origin: &str| format!("origin: {origin}\r\n");
    let upgrade = "connection: upgrade\r\nupgrade: websocket\r\nsec-websocket-version: 13\r\nsec-websocket-key: YSBtYWRlLXVwIGtleSAxNg==\r\n";
    let info = async |host: &str, more: &str| {
        let head =
            format!("GET /v1/info HTTP/1.1\r\nhost: {host}\r\nconnection: close\r\n{more}\r\n");
        asks(&tls, port, head).await
    };

    assert_eq!(info(&own, "").await.0, 200);
    assert_eq!(info(&own.to_uppercase(), "").await.0, 200);
    assert_eq!(info(&own, &page(&format!("https://{own}"))).await.0, 200);
    for host in ["evil.example", "mac.local", "127.0.0.1", "", "mac.local:1"] {
        assert_eq!(info(host, "").await, (403, refused.to_owned()), "{host}");
    }
    for origin in ["https://evil.example", "null", "https://mac.local", ""] {
        let answered = info(&own, &page(origin)).await;
        assert_eq!(answered, (403, refused.to_owned()), "{origin}");
    }
    // An upgrade is turned down with a status and nothing said, whoever it is for: this one has no proof.
    let foreign = page("https://evil.example");
    for (host, path, more) in [
        ("evil.example", "/v1/api", ""),
        (own.as_str(), "/v1/api", foreign.as_str()),
        (own.as_str(), "/v1/other", ""),
        (own.as_str(), "/v1/api", ""),
    ] {
        let head = format!("GET {path} HTTP/1.1\r\nhost: {host}\r\n{upgrade}{more}\r\n");
        let answered = asks(&tls, port, head).await;
        assert_eq!(answered, (403, String::new()), "{host} {path} {more}");
    }
    listener.close().await;
}

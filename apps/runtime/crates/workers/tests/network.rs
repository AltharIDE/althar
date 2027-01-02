//! The workspace's side of its workers, opened as the window's Add a worker opens it, by an operator's certificates, and through
//! an operator's relay (packages/runtime/tests/api/workerWorkspace/{workerWorkspaceAdd,workerWorkspaceNetwork}.test.ts).
#![allow(clippy::disallowed_methods, reason = "a test's own relay")]

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::{Clock, SharedClock, SteppedClock, SystemClock};
use althar_kit::files::write_private;
use althar_rt_reach::certificates::Certified;
use althar_rt_workers::authority::{Authority, SERVER_NAME, key_fingerprint, worker_key};
use althar_rt_workers::codes::Grant;
use althar_rt_workers::network::{Opens, WORKER_PORT, Workers};
use althar_worker::grpc::{WorkerEnrollment, probe_home};
use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use futures_util::{SinkExt, StreamExt};
use rcgen::{KeyPair, PublicKeyData};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use serde_json::{Value, json};
use socket2::{Domain, Socket, Type};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

fn workspace_id() -> String {
    format!("home_{}", "1".repeat(32))
}

/// One test at a time: on a Mac a port a workspace holds on every address is given to who asks for any on one of them, so a
/// test's own relay, or its code's port, could answer in another's place.
static ONE: Mutex<()> = Mutex::new(());

struct Here {
    root: TempDir,
    opens: Opens,
    scope: Scope,
    _alone: MutexGuard<'static, ()>,
}

impl Here {
    fn at(clock: SharedClock) -> Self {
        let alone = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let root = tempfile::tempdir().unwrap();
        let folder = |name: &str| {
            let folder = root.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            folder
        };
        let opens = Opens {
            profile: folder("profile"),
            worktrees: folder("worktrees").into(),
            workspace_id: workspace_id(),
            background: Background::new(clock),
            release: None,
            connects: None,
        };
        Self {
            root,
            opens,
            scope: Scope::new(),
            _alone: alone,
        }
    }

    fn new() -> Self {
        Self::at(SystemClock::shared())
    }

    fn configuration(&self) -> Value {
        let kept = std::fs::read(self.opens.profile.join("workers.json")).unwrap();
        serde_json::from_slice(&kept).unwrap()
    }

    fn configured(&self, value: &Value) {
        let path = self.opens.profile.join("workers.json");
        write_private(&path, value.to_string().as_bytes()).unwrap();
    }

    async fn kept(&self) -> Result<Option<Workers>, String> {
        let kept = Workers::kept(&self.opens, &self.scope).await;
        kept.map_err(|error| error.message)
    }

    async fn open(&self) -> Workers {
        Workers::open(&self.opens, &self.scope).await.unwrap()
    }
}

fn key_of(pair: &KeyPair) -> Vec<u8> {
    pair.subject_public_key_info()
}

async fn is_greeted(port: u16, grant: &Grant, pair: &KeyPair) -> bool {
    let key = pair.serialize_pem();
    let enrollment = WorkerEnrollment {
        home_id: &grant.workspace_id,
        worker_id: &grant.worker_id,
        home_ca_pem: grant.authority.as_bytes(),
        worker_certificate_pem: grant.certificate.as_bytes(),
        worker_private_key_pem: key.as_bytes(),
        server_name: Some(&grant.server_name),
    };
    let address = format!("https://127.0.0.1:{port}");
    probe_home(&address, enrollment).await.is_ok()
}

/// A code, as a worker reads it.
fn read(code: &str) -> Value {
    let read = code.strip_prefix("althar-worker1.").unwrap();
    serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(read).unwrap()).unwrap()
}

fn trusting(authority: CertificateDer<'static>) -> TlsConnector {
    let mut trusted = RootCertStore::empty();
    trusted.add(authority).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(trusted)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
}

/// What the enrollment port of a code answers a request, by the workspace's own certificate alone; else why it gave none, as
/// where it lets go of it.
async fn said(
    code: &Value,
    method: &str,
    path: &str,
    body: &str,
) -> Result<(u16, String, Value), String> {
    let port = u16::try_from(code["port"].as_u64().unwrap()).unwrap();
    let authority = BASE64_URL_SAFE_NO_PAD.decode(code["authority"].as_str().unwrap());
    let tls = trusting(CertificateDer::from(authority.unwrap()));
    let socket = TcpStream::connect(("127.0.0.1", port)).await;
    let socket = socket.map_err(|error| format!("nothing is open on {port}: {error}"))?;
    let name = ServerName::try_from(SERVER_NAME).unwrap();
    // A port let go of may be another program's by now, with certificates of its own.
    let socket = tls.connect(name, socket).await;
    let mut socket = socket.map_err(|error| format!("{port} isn't its own: {error}"))?;
    let length = body.len();
    let asked = format!(
        "{method} {path} HTTP/1.1\r\nhost: {SERVER_NAME}\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n{body}"
    );
    socket.write_all(asked.as_bytes()).await.unwrap();
    let mut heard = Vec::new();
    // One let go of may end unsaid.
    let ended = socket.read_to_end(&mut heard).await;
    let heard = String::from_utf8(heard).unwrap();
    let Some((head, body)) = heard.split_once("\r\n\r\n") else {
        return Err(format!("{port} ended {ended:?} after saying {heard:?}"));
    };
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    Ok((status, head.to_owned(), serde_json::from_str(body).unwrap()))
}

async fn enrolls(code: &Value, key: &[u8]) -> (u16, Value) {
    let key = BASE64_URL_SAFE_NO_PAD.encode(key);
    let body = json!({ "token": code["token"], "publicKey": key, "name": "laptop" }).to_string();
    let answered = said(code, "POST", "/v1/workers/enroll", &body).await;
    let (status, head, body) = answered.unwrap();
    assert!(head.contains("cache-control: no-store"), "{head}");
    (status, body)
}

#[tokio::test(flavor = "multi_thread")]
async fn it_opens_when_asked_signs_a_workers_own_key_and_takes_it_and_is_open_again_at_the_next_start()
 {
    let here = Here::new();
    assert!(here.kept().await.unwrap().is_none());
    let workers = here.open().await;
    assert!(workers.is_managed());
    let kept = json!({ "version": 2, "port": workers.port() });
    assert_eq!(here.configuration(), kept);
    let pair = KeyPair::generate().unwrap();
    let grant = workers.enroll(&key_of(&pair), "build-box", Some("root@build-box"));
    let grant = grant.unwrap();
    assert_eq!(grant.addresses, workers.addresses());
    assert!(grant.relays.is_none());
    assert!(is_greeted(workers.port(), &grant, &pair).await);
    // The same key again, as a setup picked up again: the same worker.
    let again = workers.enroll(&key_of(&pair), "build-box", None).unwrap();
    assert_eq!(again.worker_id, grant.worker_id);
    let enrolled = workers.workers().unwrap();
    assert_eq!(enrolled[0].name.as_deref(), Some("build-box"));
    // Closed, and there again for it at the next start.
    workers.close().await;
    assert!(!is_greeted(workers.port(), &grant, &pair).await);
    let workers = here.kept().await.unwrap().unwrap();
    assert!(is_greeted(workers.port(), &grant, &pair).await);
    // Removed, then added again with the key it kept: a new worker; the removed one stays out.
    workers.ledger().revoke(&grant.worker_id).unwrap();
    assert!(!is_greeted(workers.port(), &grant, &pair).await);
    let again = workers.enroll(&key_of(&pair), "build-box", None).unwrap();
    assert_ne!(again.worker_id, grant.worker_id);
    assert!(is_greeted(workers.port(), &again, &pair).await);
}

/// Holds a port as another program does that takes it on IPv6 and IPv4 both, on IPv4 alone where there is no IPv6.
fn held(port: u16) -> std::io::Result<Socket> {
    let on = |domain, address: SocketAddr| -> std::io::Result<Socket> {
        let socket = Socket::new(domain, Type::STREAM, None)?;
        if domain == Domain::IPV6 {
            socket.set_only_v6(false)?;
        }
        // One just let go of, as `TcpListener` takes it.
        #[cfg(unix)]
        socket.set_reuse_address(true)?;
        socket.bind(&address.into())?;
        socket.listen(1)?;
        Ok(socket)
    };
    match on(
        Domain::IPV6,
        SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)),
    ) {
        // Held already: taken for IPv4 alone, which Windows lets, it would be free again for both once that one lets go.
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => Err(error),
        Err(_) => on(
            Domain::IPV4,
            SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
        ),
        held => held,
    }
}

/// As `held`, once the tests beside this one that open their workers there have let it go; none where a program of this
/// computer's keeps it, which holds it as well.
async fn held_at_last(port: u16) -> Option<Socket> {
    for _ in 0..300 {
        if let Ok(listener) = held(port) {
            return Some(listener);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    None
}

#[tokio::test(flavor = "multi_thread")]
async fn a_port_something_else_holds_is_another_kept_for_next_time_and_a_kept_one_taken_is_for_this_run()
 {
    let here = Here::new();
    let _holder = held_at_last(WORKER_PORT).await;
    let workers = here.open().await;
    let port = workers.port();
    assert_ne!(port, WORKER_PORT);
    assert_eq!(here.configuration(), json!({ "version": 2, "port": port }));
    workers.close().await;
    let _holder = held(port).unwrap();
    let workers = here.kept().await.unwrap().unwrap();
    assert_ne!(workers.port(), port);
    assert_eq!(here.configuration(), json!({ "version": 2, "port": port }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_without_ssh_enrolls_with_a_one_time_code_once_and_again_for_a_reply_it_lost() {
    let here = Here::new();
    let workers = here.open().await;
    let made = workers.code("laptop").await.unwrap();
    let code = read(&made.code);
    assert_eq!(code["homeId"], workspace_id());
    let pair = KeyPair::generate().unwrap();
    let (status, first) = enrolls(&code, &key_of(&pair)).await;
    assert_eq!((status, &first["port"]), (200, &json!(workers.port())));
    let grant: Grant = serde_json::from_value(first.clone()).unwrap();
    assert!(is_greeted(workers.port(), &grant, &pair).await);
    assert_eq!(workers.joined_with(&grant.worker_id), [made.id]);
    let (status, again) = enrolls(&code, &key_of(&pair)).await;
    assert_eq!((status, &again["workerId"]), (200, &first["workerId"]));
    let other = KeyPair::generate().unwrap();
    let used = json!({ "message": "This code was used by another worker." });
    assert_eq!(enrolls(&code, &key_of(&other)).await, (403, used));
    // Another code is on the same port, which answers nothing else, and lets go of what is too long.
    let second = read(&workers.code("other").await.unwrap().code);
    assert_eq!(second["port"], code["port"]);
    for (method, path) in [
        ("GET", "/v1/workers/enroll"),
        ("POST", "/"),
        ("POST", "/v1/workers/enroll?a"),
    ] {
        let (status, _, body) = said(&code, method, path, "").await.unwrap();
        assert_eq!((status, body), (404, json!({ "message": "Not found" })));
    }
    let long = "a".repeat(4097);
    assert!(
        said(&code, "POST", "/v1/workers/enroll", &long)
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_port_codes_enroll_on_is_open_only_while_one_waits() {
    let clock = SteppedClock::at(SystemClock.now_millis());
    let here = Here::at(clock.shared());
    let workers = here.open().await;
    let is_open = async |code: &Value| {
        let port = u16::try_from(code["port"].as_u64().unwrap()).unwrap();
        TcpStream::connect(("127.0.0.1", port)).await.is_ok()
    };
    let closes = async |code: &Value| {
        for _ in 0..500 {
            if !is_open(code).await {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    };
    let asleep = async || {
        while clock.sleeping() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let minutes = |minutes: u64| Duration::from_secs(minutes * 60);
    let first = read(&workers.code("laptop").await.unwrap().code);
    asleep().await;
    clock.advance(minutes(9)).await;
    // One made later holds it open for its own time.
    let second = read(&workers.code("laptop").await.unwrap().code);
    clock.advance(minutes(2)).await;
    let pair = KeyPair::generate().unwrap();
    assert_eq!(enrolls(&first, &key_of(&pair)).await.0, 403);
    // One used is kept past its time, for the window that made it.
    assert_eq!(enrolls(&second, &key_of(&pair)).await.0, 200);
    asleep().await;
    clock.advance(minutes(9)).await;
    asleep().await;
    assert!(is_open(&second).await);
    clock.advance(minutes(10)).await;
    assert!(closes(&second).await);
    // Another opens it again.
    let third = read(&workers.code("laptop").await.unwrap().code);
    assert!(is_open(&third).await);
    workers.close().await;
    assert!(closes(&third).await);
}

/// An operator's own authority, with what it certified, in files of theirs.
struct Operator {
    authority: Authority,
    folder: std::path::PathBuf,
}

impl Operator {
    fn at(root: &Path) -> Self {
        let folder = root.join("operator");
        std::fs::create_dir(&folder).unwrap();
        let authority = Authority::of(&folder, SystemClock.now_millis()).unwrap();
        let operator = Self { authority, folder };
        operator.keeps("ca.pem", operator.authority.certificate());
        operator.keeps("home.pem", &operator.authority.serves.certificate);
        operator.keeps("home.key", &operator.authority.serves.key);
        operator
    }

    fn keeps(&self, name: &str, holds: &str) -> std::path::PathBuf {
        let path = self.folder.join(name);
        write_private(&path, holds.as_bytes()).unwrap();
        path
    }

    fn configuration(&self) -> Value {
        json!({
            "version": 1,
            "address": "127.0.0.1",
            "port": 0,
            "ca": self.folder.join("ca.pem"),
            "certificate": self.folder.join("home.pem"),
            "key": self.folder.join("home.key"),
        })
    }

    fn worker(&self, workers: &Workers, pair: &KeyPair) -> Grant {
        let key = worker_key(&key_of(pair)).unwrap();
        let project = format!("proj_{}", "2".repeat(32));
        let ledger = workers.ledger();
        let worker_id = ledger
            .enroll(&key_fingerprint(&key), Some(&project))
            .unwrap();
        let now = SystemClock.now_millis();
        Grant {
            workspace_id: workspace_id(),
            certificate: self.authority.issue(&key, &worker_id, now).unwrap(),
            worker_id,
            authority: self.authority.certificate().to_owned(),
            server_name: SERVER_NAME.to_owned(),
            port: workers.port(),
            addresses: Vec::new(),
            relays: None,
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_operators_certificates_are_served_and_it_adds_no_worker_itself() {
    let here = Here::new();
    let operator = Operator::at(here.root.path());
    here.configured(&operator.configuration());
    let workers = here.kept().await.unwrap().unwrap();
    assert!(!workers.is_managed());
    let pair = KeyPair::generate().unwrap();
    let grant = operator.worker(&workers, &pair);
    assert!(is_greeted(workers.port(), &grant, &pair).await);
    let theirs = "This workspace takes workers by its operator’s certificates.";
    let refused = workers.code("laptop").await.unwrap_err();
    assert_eq!(refused.message, theirs);
    let refused = workers.enroll(&key_of(&pair), "laptop", None).unwrap_err();
    assert_eq!(refused.message, theirs);
    // Its port taken, it says so: an operator's isn't moved.
    let mut taken = operator.configuration();
    taken["port"] = json!(workers.port());
    here.configured(&taken);
    let refused = here.kept().await.err().unwrap();
    assert!(
        refused.starts_with("Could not start the worker listener"),
        "{refused}"
    );
    here.configured(&Value::Null);
    assert!(here.kept().await.unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_isnt_an_operators_own_private_certificates_is_refused() {
    let here = Here::new();
    let operator = Operator::at(here.root.path());
    let checkout = here.opens.worktrees.now().join("key.pem");
    write_private(&checkout, operator.authority.serves.key.as_bytes()).unwrap();
    let other = KeyPair::generate().unwrap().serialize_pem();
    let other = operator.keeps("other.key", &other);
    let linked = operator.folder.join("linked.key");
    std::fs::copy(operator.folder.join("home.key"), &linked).unwrap();
    std::fs::hard_link(&linked, operator.folder.join("again.key")).unwrap();
    for (name, wrong) in [
        ("address", json!("localhost")),
        ("port", json!(65_536)),
        ("ca", json!("relative.pem")),
        ("ca", json!(operator.folder.join("home.pem"))),
        ("certificate", json!(operator.folder.join("none.pem"))),
        ("key", json!(here.opens.profile.join("none.pem"))),
        ("key", json!(checkout)),
        ("key", json!(other)),
        ("version", json!(3)),
    ] {
        let mut configuration = operator.configuration();
        configuration[name] = wrong;
        here.configured(&configuration);
        let refused = here.kept().await.err();
        let refused = refused.unwrap_or_else(|| panic!("{name} is taken"));
        assert!(
            refused.starts_with("Workers need an IP listen address"),
            "{refused}"
        );
    }
    // One that may be changed by another name is said to be, as the TypeScript says it.
    let mut configuration = operator.configuration();
    configuration["key"] = json!(linked);
    here.configured(&configuration);
    let refused = here.kept().await.err().unwrap();
    assert!(
        refused.starts_with("Host files must be owned by this user"),
        "{refused}"
    );
    write_private(&here.opens.profile.join("workers.json"), b"{").unwrap();
    assert!(here.kept().await.is_err());
}

/// A relay of an operator's, whose other end is this port: each worker that dials it is carried to the workspace.
async fn relay(certified: Certified, token: String) -> (u16, u16) {
    let certificate = CertificateDer::from_pem_slice(certified.certificate.as_bytes()).unwrap();
    let key = PrivateKeyDer::from_pem_slice(certified.key.as_bytes()).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .unwrap();
    let tls = TlsAcceptor::from(Arc::new(config));
    let homes = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let workers = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ports = [&homes, &workers].map(|listener| listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        loop {
            let (socket, _) = homes.accept().await.unwrap();
            let socket = tls.accept(socket).await.unwrap();
            #[allow(clippy::result_large_err, reason = "tungstenite's own")]
            let is_known = |request: &Request, response: Response| {
                assert_eq!(
                    request.headers()["authorization"],
                    format!("Bearer {token}")
                );
                Ok(response)
            };
            let mut home = accept_hdr_async(socket, is_known).await.unwrap();
            home.send(Message::Ping(vec![1].into())).await.unwrap();
            let (worker, _) = workers.accept().await.unwrap();
            home.send(Message::Binary(vec![1].into())).await.unwrap();
            let (mut from_worker, mut to_worker) = worker.into_split();
            let (mut to_home, mut from_home) = home.split();
            let up = async {
                let mut held = vec![0; 1024];
                while let Ok(count @ 1..) = from_worker.read(&mut held).await {
                    let frame = Message::Binary(held[..count].to_vec().into());
                    to_home.send(frame).await.unwrap();
                }
            };
            let down = async {
                while let Some(Ok(message)) = from_home.next().await {
                    if let Message::Binary(bytes) = message {
                        to_worker.write_all(&bytes).await.unwrap();
                    }
                }
            };
            tokio::select! { () = up => {} () = down => {} }
        }
    });
    (ports[0], ports[1])
}

#[tokio::test(flavor = "multi_thread")]
async fn an_operators_relay_carries_its_workers_one_after_another_and_the_port_is_open_without_it()
{
    let here = Here::new();
    let operator = Operator::at(here.root.path());
    let now = SystemClock.now_millis();
    let made = Operator::at(&here.opens.worktrees.now());
    let relays = althar_rt_reach::certificates::new_authority("relay", now).unwrap();
    let hosts = ["localhost".to_owned()];
    let lasting = althar_rt_reach::certificates::Lasting::Long;
    let served = althar_rt_reach::certificates::authority_signed(
        "relay", &hosts, now, &relays, None, lasting,
    );
    let token = "a".repeat(43);
    let (home, worker) = relay(served.unwrap(), token.clone()).await;
    let route = format!("wrl_{}", "a".repeat(32));
    let link = json!({
        "url": format!("wss://localhost:{home}/v1/worker-relay/{route}/home"),
        "tokenFile": operator.keeps("relay-token", &format!("{token}\n")),
        "caFile": operator.keeps("relay-ca.pem", &relays.certificate),
    });
    let mut configuration = operator.configuration();
    configuration["relay"] = json!(operator.folder.join("relay.json"));
    here.configured(&configuration);
    for (name, wrong) in [
        ("tokenFile", json!("relative")),
        ("caFile", json!(operator.folder.join("none.pem"))),
        ("url", json!("ws://localhost:1/worker-relay")),
        ("tokenFile", json!(made.keeps("token", &token))),
    ] {
        let mut link = link.clone();
        link[name] = wrong;
        operator.keeps("relay.json", &link.to_string());
        let refused = here.kept().await.err().unwrap();
        assert!(
            refused.starts_with("Choose a private worker relay link"),
            "{refused}"
        );
    }
    operator.keeps("relay.json", &link.to_string());
    let workers = here.kept().await.unwrap().unwrap();
    let pair = KeyPair::generate().unwrap();
    let grant = operator.worker(&workers, &pair);
    for _ in 0..2 {
        assert!(is_greeted(worker, &grant, &pair).await);
    }
    // Its relay out of reach, its port is open all the same.
    workers.close().await;
    let mut offline = link.clone();
    offline["url"] = json!(format!("wss://localhost:1/v1/worker-relay/{route}/home"));
    operator.keeps("relay.json", &offline.to_string());
    let workers = here.kept().await.unwrap().unwrap();
    assert!(is_greeted(workers.port(), &grant, &pair).await);
}

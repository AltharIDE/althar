//! What the relay's integration tests share: certificates made for the test, passes and trust bundles signed with
//! the vectors' keys, nodes on loopback, a fake home that links and serves its own TLS, and a client that reaches
//! the home through a node and checks the home's certificate by its pin.
// Each test file compiles this on its own and uses part of it.
#![allow(dead_code)]

use std::{
    future::Future,
    io,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use althar_relay::{
    canonical::canonical,
    config::Config,
    frames::{MAX_FRAME, PREAMBLE},
    h2io::{H2Reader, H2Writer},
    keys,
    names::HomeId,
    node::{self, Listeners, Node, Running},
    time::{Clock, OffsetClock, Timestamp},
};
use bytes::Bytes;
use http::{HeaderMap, Response, StatusCode};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use ring::digest::{SHA256, digest};
use rustls::{
    ClientConfig, DigitallySignedStruct, RootCertStore, ServerConfig, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{
        CryptoProvider, ring::default_provider, verify_tls12_signature, verify_tls13_signature,
    },
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Notify, mpsc},
};
use tokio_rustls::{TlsAcceptor, TlsConnector, client::TlsStream};
use tokio_util::sync::CancellationToken;

pub const DOMAIN: &str = "althar-relay.net";
pub const NOW: &str = "2026-12-01T09:00:00.000Z";
pub const LINK_NAME: &str = "link.eu.althar-relay.net";

pub fn vectors() -> Value {
    match serde_json::from_str(include_str!("../../testdata/vectors.json")) {
        Ok(vectors) => vectors,
        Err(error) => panic!("vectors.json: {error}"),
    }
}

pub fn at(text: &str) -> Timestamp {
    Timestamp::parse(text).unwrap_or_else(|| panic!("a timestamp: {text}"))
}

/// The home the vectors' pass is for.
pub fn home_id() -> HomeId {
    HomeId::from_id(
        vectors()["pass"]["signed"]["pass"]["home"]
            .as_str()
            .unwrap_or_default(),
    )
    .unwrap_or_else(|| panic!("the vectors' home"))
}

/// That home's name in a region.
pub fn home_name(region: &str) -> String {
    format!("h-{}.{region}.{DOMAIN}", home_id().hex())
}

/// That home's name for its workers in a region.
pub fn workers_name(region: &str) -> String {
    format!("w-{}.{region}.{DOMAIN}", home_id().hex())
}

/// Signs `message` with the key grown from `seed`.
pub fn sign(seed: &str, message: &[u8]) -> String {
    let seed = keys::decode(seed).unwrap_or_default();
    let Ok(pair) = ring::signature::Ed25519KeyPair::from_seed_unchecked(&seed) else {
        panic!("a 32-byte seed");
    };
    keys::encode(pair.sign(message).as_ref())
}

/// The vectors' pass, changed by `edit`, signed by the vectors' signing key.
pub fn signed_pass(edit: impl FnOnce(&mut Value)) -> Value {
    let vectors = vectors();
    let mut pass = vectors["pass"]["signed"]["pass"].clone();
    edit(&mut pass);
    let message = format!("althar.relay-pass.v1\n{}", canonical(&pass));
    json!({
        "pass": pass,
        "kid": vectors["keys"]["signing"]["kid"],
        "sig": sign(vectors["keys"]["signing"]["seed"].as_str().unwrap_or_default(), message.as_bytes()),
    })
}

/// A pass valid from an hour before `now` until `lasts` after it.
pub fn pass_lasting(now: Timestamp, lasts: Duration) -> Value {
    signed_pass(|pass| {
        pass["issuedAt"] = json!(now.add_millis(-3_600_000).to_string());
        pass["notBefore"] = json!(now.add_millis(-3_600_000).to_string());
        pass["notAfter"] = json!(now.add_millis(lasts.as_millis() as i64).to_string());
    })
}

/// The vectors' trust bundle, changed by `edit`, signed by the vectors' root.
pub fn signed_bundle(edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let vectors = vectors();
    let mut bundle = vectors["bundle"]["signed"]["bundle"].clone();
    edit(&mut bundle);
    let message = format!("althar.relay-trust.v1\n{}", canonical(&bundle));
    let sig = sign(
        vectors["keys"]["root"]["seed"].as_str().unwrap_or_default(),
        message.as_bytes(),
    );
    json!({"bundle": bundle, "sig": sig})
        .to_string()
        .into_bytes()
}

/// A certificate authority made for the test.
pub struct Authority {
    params: CertificateParams,
    key: KeyPair,
    pub pem: String,
}

impl Authority {
    pub fn new(name: &str) -> Self {
        let Ok(key) = KeyPair::generate() else {
            panic!("a key");
        };
        let Ok(mut params) = CertificateParams::new(Vec::<String>::new()) else {
            panic!("parameters");
        };
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        params.distinguished_name.push(DnType::CommonName, name);
        let Ok(certificate) = params.self_signed(&key) else {
            panic!("a CA certificate");
        };
        Self {
            pem: certificate.pem(),
            params,
            key,
        }
    }

    /// A certificate for `names`, for servers and clients both, and its key, in PEM.
    pub fn issue(&self, names: &[&str]) -> (String, String) {
        let Ok(key) = KeyPair::generate() else {
            panic!("a key");
        };
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        let Ok(mut params) = CertificateParams::new(names) else {
            panic!("parameters");
        };
        params.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let issuer = Issuer::from_params(&self.params, &self.key);
        let Ok(certificate) = params.signed_by(&key, &issuer) else {
            panic!("a certificate");
        };
        (certificate.pem(), key.serialize_pem())
    }

    pub fn roots(&self) -> RootCertStore {
        let mut roots = RootCertStore::empty();
        for certificate in CertificateDer::pem_slice_iter(self.pem.as_bytes()) {
            let Ok(certificate) = certificate else {
                panic!("a PEM certificate");
            };
            let _ = roots.add(certificate);
        }
        roots
    }
}

pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(default_provider())
}

/// Everything a test's nodes and homes share: a folder, the public CA links trust, the mesh's private CA, and the
/// home's own certificate.
pub struct World {
    pub folder: tempfile::TempDir,
    pub public: Authority,
    pub mesh: Authority,
    pub home_certificate: (String, String),
    pub clock: Arc<OffsetClock>,
}

impl World {
    pub fn new() -> Self {
        // RELAY_TEST_LOG=1 shows the nodes' logs, for when a test needs explaining.
        if std::env::var_os("RELAY_TEST_LOG").is_some() {
            let _ = tracing_subscriber::fmt()
                .with_test_writer()
                .with_max_level(tracing::Level::DEBUG)
                .try_init();
        }
        let Ok(folder) = tempfile::tempdir() else {
            panic!("a temporary folder");
        };
        let public = Authority::new("Test public CA");
        let mesh = Authority::new("Test mesh CA");
        // The home's certificate is its own, pinned by its clients: self-signed, for its relay names.
        let Ok(home) = rcgen::generate_simple_self_signed(vec![home_name("eu"), home_name("na")])
        else {
            panic!("the home's certificate");
        };
        Self {
            folder,
            public,
            mesh,
            home_certificate: (home.cert.pem(), home.signing_key.serialize_pem()),
            clock: Arc::new(OffsetClock::at(at(NOW))),
        }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn write(&self, name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.path(name);
        if let Err(error) = std::fs::write(&path, contents) {
            panic!("{}: {error}", path.display());
        }
        path
    }

    /// The SHA-256 of the home's certificate, as its clients pin it.
    pub fn home_pin(&self) -> [u8; 32] {
        let der = CertificateDer::from_pem_slice(self.home_certificate.0.as_bytes())
            .unwrap_or_else(|error| panic!("{error}"));
        let mut pin = [0u8; 32];
        pin.copy_from_slice(digest(&SHA256, der.as_ref()).as_ref());
        pin
    }

    /// The configuration of node `name`, read from its file's text, with the timings the tests wait on shortened.
    pub fn config(&self, options: &NodeOptions) -> Config {
        let text = self.config_text(options);
        let mut config = match Config::parse(&text, self.folder.path()) {
            Ok(config) => config,
            Err(error) => panic!("the test's configuration doesn't parse: {error}"),
        };
        config.timings.ping = options.ping;
        config.timings.pass_recheck = Duration::from_millis(50);
        config.timings.renewal_spacing = options.renewal_spacing;
        config.timings.stream_open = Duration::from_secs(5);
        config.timings.close_grace = options.close_grace;
        config.timings.lookup = Duration::from_secs(2);
        config.timings.peer_request = Duration::from_secs(2);
        config.timings.peer_backoff = Duration::from_millis(200);
        config.timings.trust_fetch = Duration::from_secs(2);
        config.trust.every = options.trust_every;
        if let Some(drain) = options.drain {
            config.drain = drain;
        }
        config
    }

    /// The configuration of node `name`, as a file would say it, with `extra` appended to the top level (before
    /// any table) and `tables` after; the files it names are written beside it.
    pub fn config_text(&self, options: &NodeOptions) -> String {
        let name = options.name;
        let (chain, key) = self.public.issue(&[
            &format!("link.{}.{DOMAIN}", options.region),
            "link.na.althar-relay.net",
        ]);
        let chain = self.write(&format!("{name}-link.pem"), chain);
        let key = self.write(&format!("{name}-link.key"), key);
        let root = vectors()["keys"]["root"]["publicKey"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let state = self.path(&format!("{name}-trust.json"));
        let mut text = format!(
            "domain = \"{DOMAIN}\"\nregion = \"{}\"\nnode = \"{name}\"\nproxy_protocol = \"{}\"\n{}\n",
            options.region,
            if options.proxy { "required" } else { "off" },
            options.top,
        );
        // Every test connects from loopback, which stands in for the balancer unless a test names its own.
        if options.proxy && !options.top.contains("proxy_protocol_from") {
            text += "proxy_protocol_from = [\"127.0.0.0/8\"]\n";
        }
        text += "[listen]\npublic = \"127.0.0.1:0\"\nadmin = \"127.0.0.1:0\"\n";
        if options.mesh {
            text += "mesh = \"127.0.0.1:0\"\n";
        }
        text += &format!("[tls]\ncertificate = {chain:?}\nkey = {key:?}\n");
        text += &format!("[trust]\nroot = \"{root}\"\nstate = {state:?}\nevery_seconds = 1\n");
        if let Some((url, ca)) = &options.trust_url {
            text += &format!("url = \"{url}\"\nca = {ca:?}\n");
        }
        if options.mesh {
            let (certificate, key) = self.mesh.issue(&[name]);
            let certificate = self.write(&format!("{name}-mesh.pem"), certificate);
            let key = self.write(&format!("{name}-mesh.key"), key);
            let ca = self.write("mesh-ca.pem", &self.mesh.pem);
            let peers: Vec<String> = options
                .peers
                .iter()
                .map(|(peer, address)| format!("{{ name = \"{peer}\", address = \"{address}\" }}"))
                .collect();
            text += &format!(
                "[mesh]\nca = {ca:?}\ncertificate = {certificate:?}\nkey = {key:?}\npeers = [{}]\n",
                peers.join(", ")
            );
        }
        // Tests move bytes as fast as they can, unless they are testing the limit.
        text += "[limits]\n";
        if !options.limits.contains("stream_bytes_per_second") {
            text += "stream_bytes_per_second = 1000000000\n";
        }
        text += &format!("{}\n", options.limits);
        text += "[drain]\ngrace_seconds = 1\ntimeout_seconds = 5\n";
        text += "[log]\nformat = \"text\"\nlevel = \"debug\"\nclient_addresses = true\n";
        text
    }

    /// Starts a node on `listeners`, with `bundle` stored as its trust if given.
    pub fn start(
        &self,
        options: NodeOptions,
        listeners: Listeners,
        bundle: Option<Vec<u8>>,
    ) -> TestNode {
        let config = self.config(&options);
        if let Some(bundle) = bundle {
            let _ = std::fs::write(&config.trust.state, bundle);
        }
        let public = listeners
            .public
            .local_addr()
            .unwrap_or_else(|error| panic!("{error}"));
        let admin = listeners
            .admin
            .local_addr()
            .unwrap_or_else(|error| panic!("{error}"));
        let mesh = listeners
            .mesh
            .as_ref()
            .and_then(|mesh| mesh.local_addr().ok());
        let clock: Arc<dyn Clock> = self.clock.clone();
        let node = match node::prepare(config, clock) {
            Ok(node) => node,
            Err(error) => panic!("prepare: {error}"),
        };
        let running = node::start(node, listeners);
        TestNode {
            node: running.node().clone(),
            running: Some(running),
            public,
            admin,
            mesh,
        }
    }
}

/// How a test node is set up.
pub struct NodeOptions {
    pub name: &'static str,
    pub region: &'static str,
    pub proxy: bool,
    pub mesh: bool,
    pub peers: Vec<(String, SocketAddr)>,
    pub top: String,
    pub limits: String,
    pub trust_url: Option<(String, PathBuf)>,
    /// How often the trust URL is fetched.
    pub trust_every: Duration,
    pub ping: Duration,
    pub drain: Option<althar_relay::config::DrainSettings>,
    /// How long a link that was told why it ends is held open for its home to hear it.
    pub close_grace: Duration,
    /// How soon after one renewed pass the next is checked.
    pub renewal_spacing: Duration,
}

impl NodeOptions {
    pub fn named(name: &'static str) -> Self {
        Self {
            name,
            region: "eu",
            proxy: false,
            mesh: false,
            peers: Vec::new(),
            top: String::new(),
            limits: String::new(),
            trust_url: None,
            trust_every: Duration::from_secs(1),
            ping: Duration::from_secs(1),
            drain: None,
            close_grace: Duration::from_millis(500),
            renewal_spacing: Duration::ZERO,
        }
    }
}

/// Binds a node's ports on loopback.
pub async fn bind(mesh: bool) -> Listeners {
    let bind = || async {
        TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|error| panic!("{error}"))
    };
    Listeners {
        public: bind().await,
        mesh: if mesh { Some(bind().await) } else { None },
        admin: bind().await,
    }
}

pub struct TestNode {
    pub node: Arc<Node>,
    pub running: Option<Running>,
    pub public: SocketAddr,
    pub admin: SocketAddr,
    pub mesh: Option<SocketAddr>,
}

impl TestNode {
    /// Stops the node at once and waits for it.
    pub async fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            running.stop();
            let stopped = tokio::time::timeout(Duration::from_secs(10), running.stopped()).await;
            assert!(stopped.is_ok(), "the node stops");
        }
    }

    /// A metric's value from the admin port.
    pub async fn metric(&self, line: &str) -> Option<f64> {
        let (_, body) = admin_get(self.admin, "/metrics").await;
        body.lines()
            .find_map(|written| written.strip_prefix(line)?.strip_prefix(' ')?.parse().ok())
    }
}

impl Drop for TestNode {
    fn drop(&mut self) {
        if let Some(running) = &self.running {
            running.stop();
        }
    }
}

/// A GET on the admin port: the status and the body.
pub async fn admin_get(address: SocketAddr, path: &str) -> (u16, String) {
    let Ok(mut socket) = TcpStream::connect(address).await else {
        return (0, String::new());
    };
    let request = format!("GET {path} HTTP/1.1\r\nHost: admin\r\nConnection: close\r\n\r\n");
    if socket.write_all(request.as_bytes()).await.is_err() {
        return (0, String::new());
    }
    let mut response = String::new();
    let _ =
        tokio::time::timeout(Duration::from_secs(5), socket.read_to_string(&mut response)).await;
    let status = response
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_owned())
        .unwrap_or_default();
    (status, body)
}

/// Waits up to `within` for `check` to hold.
pub async fn eventually<F, Fut>(within: Duration, mut check: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    let deadline = tokio::time::Instant::now() + within;
    loop {
        if check().await {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// A frame: length, then JSON.
pub fn frame(value: &Value) -> Vec<u8> {
    let payload = value.to_string().into_bytes();
    let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
    frame.extend_from_slice(&payload);
    frame
}

pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> io::Result<Value> {
    let mut length = [0u8; 4];
    reader.read_exact(&mut length).await?;
    let length = u32::from_be_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(io::Error::other("frame too long"));
    }
    let mut payload = vec![0u8; length];
    reader.read_exact(&mut payload).await?;
    serde_json::from_slice(&payload).map_err(io::Error::other)
}

/// How a fake home proves its key.
#[derive(Clone)]
pub enum Proof {
    /// Over this TLS session, with the pass's key.
    Good,
    /// Over keying material from some other session.
    OtherSession,
    /// With another key.
    OtherKey,
}

/// What a fake home's server does with a client's connection, once TLS is up.
#[derive(Clone)]
pub enum App {
    /// Sends back what it reads.
    Echo,
    /// Waits for the signal, then echoes.
    EchoAfter(Arc<Notify>),
    /// Sends this many bytes, counting them as they go, then closes.
    Send(usize, Arc<AtomicUsize>),
}

/// How a fake home links.
#[derive(Clone)]
pub struct HomeOptions {
    pub pass: Value,
    pub protocols: Vec<u64>,
    pub proof: Proof,
    pub alpn: Vec<Vec<u8>>,
    pub status: StatusCode,
    pub app: App,
    pub proxy_header: Option<Vec<u8>>,
    pub server_name: String,
    /// Once welcomed, the home waits for this before it answers the relay's HTTP/2, control stream and all.
    pub answer_after: Option<Arc<Notify>>,
}

impl HomeOptions {
    pub fn with_pass(pass: Value) -> Self {
        Self {
            pass,
            protocols: vec![1],
            proof: Proof::Good,
            alpn: vec![b"althar-link/1".to_vec()],
            status: StatusCode::OK,
            app: App::Echo,
            proxy_header: None,
            server_name: LINK_NAME.to_owned(),
            answer_after: None,
        }
    }
}

impl Default for HomeOptions {
    fn default() -> Self {
        Self::with_pass(vectors()["pass"]["signed"].clone())
    }
}

/// A client's stream as a fake home was asked to open it: the `CONNECT`'s `:authority`, and its headers.
pub struct Opened {
    pub authority: String,
    pub headers: HeaderMap,
}

impl Opened {
    /// A header's value, as text.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok()
    }
}

/// A linked fake home.
pub struct Home {
    pub welcome: Value,
    pub control: mpsc::UnboundedReceiver<Value>,
    pub clients: mpsc::UnboundedReceiver<Opened>,
    to_relay: mpsc::UnboundedSender<Value>,
    pub ended: CancellationToken,
    pub hang_up: CancellationToken,
}

impl Home {
    /// Sends a frame on the control stream.
    pub fn send(&self, message: Value) {
        let _ = self.to_relay.send(message);
    }

    /// Ends the home's side of the control stream, as a home does once it has heard why its link ends.
    pub fn end_control(&self) {
        let _ = self.to_relay.send(Value::Null);
    }

    /// The next control frame from the relay, within `within`.
    pub async fn next_control(&mut self, within: Duration) -> Option<Value> {
        tokio::time::timeout(within, self.control.recv())
            .await
            .ok()
            .flatten()
    }

    /// Whether the link ends within `within`.
    pub async fn ends_within(&self, within: Duration) -> bool {
        tokio::time::timeout(within, self.ended.cancelled())
            .await
            .is_ok()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        self.hang_up.cancel();
    }
}

/// How a fake home's attempt to link ended.
pub enum Linked {
    Welcome(Home),
    Refused(String),
}

impl Linked {
    pub fn home(self) -> Home {
        match self {
            Self::Welcome(home) => home,
            Self::Refused(reason) => panic!("the link was refused: {reason}"),
        }
    }

    pub fn refusal(self) -> String {
        match self {
            Self::Welcome(home) => panic!("the link was welcomed: {}", home.welcome),
            Self::Refused(reason) => reason,
        }
    }
}

/// TLS 1.3 to the relay as a home's link: trusting the test's public CA.
pub fn link_client(world: &World, alpn: &[Vec<u8>]) -> ClientConfig {
    let Ok(builder) = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
    else {
        panic!("TLS 1.3");
    };
    let mut config = builder
        .with_root_certificates(world.public.roots())
        .with_no_client_auth();
    config.alpn_protocols = alpn.to_vec();
    config
}

/// Links a fake home to the node at `address`.
pub async fn link(world: &World, address: SocketAddr, options: HomeOptions) -> io::Result<Linked> {
    let mut socket = TcpStream::connect(address).await?;
    if let Some(header) = &options.proxy_header {
        socket.write_all(header).await?;
    }
    let connector = TlsConnector::from(Arc::new(link_client(world, &options.alpn)));
    let name = ServerName::try_from(options.server_name.clone()).map_err(io::Error::other)?;
    let mut tls = connector.connect(name, socket).await?;
    let exporter = match options.proof {
        Proof::OtherSession => [7u8; 32],
        _ => tls
            .get_ref()
            .1
            .export_keying_material([0u8; 32], b"EXPORTER-althar-relay-link", None)
            .map_err(io::Error::other)?,
    };
    let vectors = vectors();
    let seed = match options.proof {
        Proof::OtherKey => vectors["keys"]["signing"]["seed"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        _ => vectors["keys"]["home"]["seed"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    };
    let mut message = b"althar.relay-link.v1\n".to_vec();
    message.extend_from_slice(&exporter);
    let hello = json!({
        "type": "hello",
        "protocols": options.protocols,
        "pass": options.pass,
        "proof": sign(&seed, &message),
        "software": "althar test",
    });
    tls.write_all(PREAMBLE).await?;
    tls.write_all(&frame(&hello)).await?;
    tls.flush().await?;
    let answer = tokio::time::timeout(Duration::from_secs(10), read_frame(&mut tls))
        .await
        .map_err(|_| io::Error::other("no answer to the hello"))??;
    match answer["type"].as_str() {
        Some("refused") => {
            return Ok(Linked::Refused(
                answer["reason"].as_str().unwrap_or_default().to_owned(),
            ));
        }
        Some("welcome") => {}
        _ => return Err(io::Error::other(format!("unexpected answer {answer}"))),
    }
    let (control_sender, control) = mpsc::unbounded_channel();
    let (to_relay, from_test) = mpsc::unbounded_channel();
    let (clients_sender, clients) = mpsc::unbounded_channel();
    let ended = CancellationToken::new();
    let hang_up = CancellationToken::new();
    let server = home_server(world, &options);
    tokio::spawn(serve_home(
        tls,
        options,
        server,
        control_sender,
        from_test,
        clients_sender,
        ended.clone(),
        hang_up.clone(),
    ));
    Ok(Linked::Welcome(Home {
        welcome: answer,
        control,
        clients,
        to_relay,
        ended,
        hang_up,
    }))
}

/// Links a fake home to `node` and waits until the node routes to it: after the welcome, the link still opens its
/// control stream before clients can reach it.
pub async fn linked(world: &World, node: &TestNode, options: HomeOptions) -> Home {
    let home = match link(world, node.public, options).await {
        Ok(linked) => linked.home(),
        Err(error) => panic!("the home links: {error}"),
    };
    let link = home.welcome["link"].as_str().unwrap_or_default().to_owned();
    let routed = eventually(Duration::from_secs(5), || async {
        node.node
            .router
            .local(&home_id())
            .is_some_and(|held| held.id == link)
    })
    .await;
    assert!(routed, "the node routes to the home's link");
    home
}

/// The home's own TLS server, for its clients.
fn home_server(world: &World, _options: &HomeOptions) -> Arc<ServerConfig> {
    let chain: Vec<CertificateDer<'static>> =
        CertificateDer::pem_slice_iter(world.home_certificate.0.as_bytes())
            .filter_map(Result::ok)
            .collect();
    let Ok(key) = PrivateKeyDer::from_pem_slice(world.home_certificate.1.as_bytes()) else {
        panic!("the home's key");
    };
    let Ok(builder) =
        ServerConfig::builder_with_provider(provider()).with_safe_default_protocol_versions()
    else {
        panic!("TLS versions");
    };
    let Ok(mut config) = builder.with_no_client_auth().with_single_cert(chain, key) else {
        panic!("the home's certificate");
    };
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Arc::new(config)
}

#[allow(clippy::too_many_arguments)]
async fn serve_home(
    tls: TlsStream<TcpStream>,
    options: HomeOptions,
    server: Arc<ServerConfig>,
    control: mpsc::UnboundedSender<Value>,
    mut from_test: mpsc::UnboundedReceiver<Value>,
    clients: mpsc::UnboundedSender<Opened>,
    ended: CancellationToken,
    hang_up: CancellationToken,
) {
    if let Some(signal) = &options.answer_after {
        signal.notified().await;
    }
    let handshake = h2::server::Builder::new()
        .initial_window_size(1 << 20)
        .initial_connection_window_size(16 << 20)
        .max_concurrent_streams(256)
        .handshake::<_, Bytes>(tls)
        .await;
    let Ok(mut connection) = handshake else {
        ended.cancel();
        return;
    };
    let mut control_writer: Option<h2::SendStream<Bytes>> = None;
    loop {
        tokio::select! {
            request = connection.accept() => match request {
                Some(Ok((request, mut respond))) => {
                    let authority = request.uri().authority().map(|authority| authority.to_string()).unwrap_or_default();
                    if authority == "control.althar-link:0" {
                        let Ok(send) = respond.send_response(Response::new(()), false) else { break };
                        control_writer = Some(send);
                        let control = control.clone();
                        let mut reader = H2Reader::new(request.into_body());
                        tokio::spawn(async move {
                            while let Ok(frame) = read_frame(&mut reader).await {
                                if control.send(frame).is_err() {
                                    return;
                                }
                            }
                        });
                        continue;
                    }
                    let _ = clients.send(Opened { authority, headers: request.headers().clone() });
                    let response = Response::builder().status(options.status).body(()).unwrap_or_default();
                    let Ok(send) = respond.send_response(response, options.status != StatusCode::OK) else { continue };
                    if options.status == StatusCode::OK {
                        let stream = tokio::io::join(H2Reader::new(request.into_body()), H2Writer::new(send));
                        tokio::spawn(serve_client(stream, server.clone(), options.app.clone()));
                    }
                }
                _ => break,
            },
            message = from_test.recv() => match (message, control_writer.as_mut()) {
                (Some(Value::Null), Some(writer)) => {
                    let _ = writer.send_data(Bytes::new(), true);
                }
                (Some(message), Some(writer)) => {
                    let _ = writer.send_data(Bytes::from(frame(&message)), false);
                }
                (Some(_), None) => {}
                (None, _) => {}
            },
            () = hang_up.cancelled() => break,
        }
    }
    ended.cancel();
}

/// The home's side of a client's connection: its own TLS, then the app.
async fn serve_client<S>(stream: S, server: Arc<ServerConfig>, app: App)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let Ok(tls) = TlsAcceptor::from(server).accept(stream).await else {
        return;
    };
    let (mut reader, mut writer) = tokio::io::split(tls);
    match app {
        App::Echo => {
            let _ = tokio::io::copy(&mut reader, &mut writer).await;
            let _ = writer.shutdown().await;
        }
        App::EchoAfter(signal) => {
            signal.notified().await;
            let _ = tokio::io::copy(&mut reader, &mut writer).await;
            let _ = writer.shutdown().await;
        }
        App::Send(total, written) => {
            let chunk = vec![0x5au8; 64 * 1024];
            let mut left = total;
            while left > 0 {
                let count = left.min(chunk.len());
                if writer.write_all(&chunk[..count]).await.is_err() {
                    return;
                }
                written.fetch_add(count, Ordering::Relaxed);
                left -= count;
            }
            let _ = writer.shutdown().await;
        }
    }
}

/// A client's certificate check that trusts exactly one certificate, by the SHA-256 of its DER, as a paired
/// device trusts its home.
#[derive(Debug)]
pub struct Pinned {
    pin: [u8; 32],
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if digest(&SHA256, end_entity.as_ref()).as_ref() == self.pin {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("not the pinned certificate".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            certificate,
            signature,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// A client of the home: TCP to the node, then TLS with the home's name and the given ALPN, checked by pin.
pub async fn client(
    world: &World,
    address: SocketAddr,
    name: &str,
    alpn: &[&[u8]],
    proxy_header: Option<Vec<u8>>,
) -> io::Result<TlsStream<TcpStream>> {
    let mut socket = TcpStream::connect(address).await?;
    if let Some(header) = proxy_header {
        socket.write_all(&header).await?;
    }
    let provider = provider();
    let Ok(builder) =
        ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions()
    else {
        panic!("TLS versions");
    };
    let mut config = builder
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned {
            pin: world.home_pin(),
            provider,
        }))
        .with_no_client_auth();
    config.alpn_protocols = alpn.iter().map(|protocol| protocol.to_vec()).collect();
    let name = ServerName::try_from(name.to_owned()).map_err(io::Error::other)?;
    tokio::time::timeout(
        Duration::from_secs(10),
        TlsConnector::from(Arc::new(config)).connect(name, socket),
    )
    .await
    .map_err(|_| io::Error::other("TLS to the home timed out"))?
}

/// The TLS alert a failed connection received, if that's how it failed.
pub fn alert_of(error: &io::Error) -> Option<rustls::AlertDescription> {
    match error.get_ref()?.downcast_ref::<rustls::Error>()? {
        rustls::Error::AlertReceived(alert) => Some(*alert),
        _ => None,
    }
}

/// Writes `message` and reads the same back.
pub async fn echo_round<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S, message: &[u8]) -> bool {
    if stream.write_all(message).await.is_err() || stream.flush().await.is_err() {
        return false;
    }
    let mut back = vec![0u8; message.len()];
    matches!(
        tokio::time::timeout(Duration::from_secs(10), stream.read_exact(&mut back)).await,
        Ok(Ok(_))
    ) && back == message
}

/// Whether a client reaches the home and its echo, within ten seconds.
pub async fn reaches_home(world: &World, address: SocketAddr, region: &str) -> bool {
    reaches(world, address, &home_name(region)).await
}

/// Whether a client asking for `name` reaches the home and its echo, within ten seconds.
pub async fn reaches(world: &World, address: SocketAddr, name: &str) -> bool {
    match client(world, address, name, &[b"h2"], None).await {
        Ok(mut stream) => echo_round(&mut stream, b"are you there").await,
        Err(_) => false,
    }
}

/// A PROXY protocol v2 header for TCP over IPv4.
pub fn proxy_header(source: SocketAddr, destination: SocketAddr) -> Vec<u8> {
    let mut header = b"\r\n\r\n\0\r\nQUIT\n".to_vec();
    header.extend_from_slice(&[0x21, 0x11, 0, 12]);
    for address in [source, destination] {
        match address.ip() {
            std::net::IpAddr::V4(ip) => header.extend_from_slice(&ip.octets()),
            std::net::IpAddr::V6(_) => panic!("IPv4 only"),
        }
    }
    header.extend_from_slice(&source.port().to_be_bytes());
    header.extend_from_slice(&destination.port().to_be_bytes());
    header
}

pub fn path_of(path: &Path) -> String {
    path.display().to_string()
}

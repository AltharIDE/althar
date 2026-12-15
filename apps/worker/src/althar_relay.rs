//! The home through Althar's relay (apps/relay/PROTOCOL.md): where none of its own addresses answers, a worker reaches its
//! home by the home's names for its workers there, `w-<home>.<region>.<domain>`, which the home tells it with each
//! heartbeat. It connects to its region's nodes and gives the name only in TLS; the relay passes the TLS through,
//! untouched, to the home's door for its workers, which is its worker listener's own: mutual TLS, the home's certificate
//! from its own authority, HTTP/2. The name only routes: the worker checks the home's certificate by the name it was
//! enrolled with, as at the home's own addresses.

use std::{
    fs, io,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use rustls::{
    ClientConfig, DigitallySignedStruct, DistinguishedName, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, ring},
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject},
};
use tokio::{
    net::{TcpStream, ToSocketAddrs},
    time::Instant,
};
use tokio_rustls::{TlsConnector, client::TlsStream};

use crate::{grpc::WorkerEnrollment, valid_id};

type Failure = Box<dyn std::error::Error + Send + Sync>;

/// Where a region's nodes take clients.
const RELAY_PORT: u16 = 443;
/// One for each region the home's pass names, at most.
const MAX_NAMES: usize = 8;
/// What a worker's previews through the relay take of their streams, all of them together: a quarter of the 8 MB/s the
/// relay carries each way on a stream, so a dev server's traffic can't crowd out its run's (PROTOCOL.md, sections 8, 9).
pub(crate) const PREVIEW_BYTES_PER_SECOND: u64 = 2_000_000;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// One of the home's names for its workers at the relay, and where its region's nodes are.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RelayName {
    /// `w-<home>.<region>.<domain>`: given only in TLS.
    pub(crate) name: String,
    /// `<region>.<domain>`: the only part of it that is looked up.
    pub(crate) nodes: String,
}

/// `given`, where it is one of this home's names for its workers at the relay: `w-`, the home id's 32 hex digits, a
/// region of 2 to 8 lower-case letters, and a domain of two labels or more, lower-case. Anything else, or another home's,
/// is nothing.
pub(crate) fn relay_name(given: &str, home_id: &str) -> Option<RelayName> {
    if !valid_id(home_id, "home_") || given.len() > 253 {
        return None;
    }
    let nodes = given
        .strip_prefix("w-")?
        .strip_prefix(&home_id["home_".len()..])?
        .strip_prefix('.')?;
    let (region, domain) = nodes.split_once('.')?;
    let label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    };
    ((2..=8).contains(&region.len())
        && region.bytes().all(|byte| byte.is_ascii_lowercase())
        && domain.contains('.')
        && domain.split('.').all(label))
    .then(|| RelayName {
        name: given.to_owned(),
        nodes: nodes.to_owned(),
    })
}

/// Those of `names` that are this home's, once each, in order, as many as it may have.
fn relay_names<'a>(names: impl IntoIterator<Item = &'a str>, home_id: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for name in names {
        if found.len() == MAX_NAMES {
            break;
        }
        if relay_name(name, home_id).is_some() && !found.iter().any(|one| one == name) {
            found.push(name.to_owned());
        }
    }
    found
}

/// The home's names for its workers at the relay, as its heartbeats last said them, kept in the worker's folder for its
/// next start (`relays`, a name a line). All its streams share them.
#[derive(Clone)]
pub struct RelayNames(Arc<Mutex<Heard>>);

struct Heard {
    path: PathBuf,
    home_id: String,
    names: Vec<String>,
}

impl RelayNames {
    /// What the worker kept at `path`: only names of `home_id`'s; none where it can't be read.
    pub fn open(path: PathBuf, home_id: &str) -> Self {
        let text = fs::read_to_string(&path).unwrap_or_default();
        let names = relay_names(text.lines().map(str::trim), home_id);
        Self(Arc::new(Mutex::new(Heard {
            path,
            home_id: home_id.to_owned(),
            names,
        })))
    }

    /// Its names now, in the order to try them.
    pub fn names(&self) -> Vec<String> {
        self.0.lock().expect("relay names").names.clone()
    }

    /// What a heartbeat's reply said, kept, and written for the next start, where it names any and they differ from what
    /// it holds. One that names none (an older home's, or one with no relay) leaves what it heard last: a name the relay
    /// no longer routes costs a refused handshake to try, while one forgotten leaves the worker no way home.
    pub(crate) fn hear(&self, said: &[String]) {
        let mut heard = self.0.lock().expect("relay names");
        let names = relay_names(said.iter().map(String::as_str), &heard.home_id);
        if names.is_empty() || names == heard.names {
            return;
        }
        let text = names
            .iter()
            .map(|name| format!("{name}\n"))
            .collect::<String>();
        if let Err(error) = fs::write(&heard.path, text) {
            eprintln!("Couldn't keep the home's names at Althar's relay: {error}");
        }
        heard.names = names;
    }
}

/// Checks the home's certificate against its own authority by the name it was enrolled with, whatever name the TLS
/// handshake gave: through the relay that is the home's `w-` name, which only routes the connection (PROTOCOL.md,
/// section 9).
#[derive(Debug)]
pub(crate) struct EnrolledName {
    authority: Arc<WebPkiServerVerifier>,
    name: ServerName<'static>,
}

impl EnrolledName {
    pub(crate) fn new(
        home_ca_pem: &[u8],
        name: &str,
        provider: Arc<CryptoProvider>,
    ) -> Result<Self, Failure> {
        let mut roots = RootCertStore::empty();
        for certificate in CertificateDer::pem_slice_iter(home_ca_pem) {
            roots.add(certificate?)?;
        }
        if roots.is_empty() {
            return Err(invalid("A trusted home is required").into());
        }
        Ok(Self {
            authority: WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
                .build()?,
            name: ServerName::try_from(name.to_owned())?,
        })
    }
}

impl ServerCertVerifier for EnrolledName {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _routed_by: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.authority
            .verify_server_cert(end_entity, intermediates, &self.name, ocsp_response, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.authority.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.authority.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.authority.supported_verify_schemes()
    }

    fn root_hint_subjects(&self) -> Option<&[DistinguishedName]> {
        self.authority.root_hint_subjects()
    }
}

/// The worker's side of the home's door for its workers: its own certificate, HTTP/2, and the home checked by the name it
/// was enrolled with.
pub(crate) fn worker_tls(enrollment: &WorkerEnrollment<'_>) -> Result<Arc<ClientConfig>, Failure> {
    let name = enrollment.server_name.ok_or_else(|| {
        invalid("Reaching the home through the relay needs the name its certificate carries")
    })?;
    let provider = Arc::new(ring::default_provider());
    let verifier = EnrolledName::new(enrollment.home_ca_pem, name, provider.clone())?;
    let chain = CertificateDer::pem_slice_iter(enrollment.worker_certificate_pem)
        .collect::<Result<Vec<_>, _>>()?;
    let key = PrivateKeyDer::from_pem_slice(enrollment.worker_private_key_pem)?;
    let mut tls = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_client_auth_cert(chain, key)?;
    tls.alpn_protocols = vec![b"h2".to_vec()];
    Ok(Arc::new(tls))
}

/// A TLS session with the home, its TCP connection to `to` and `name` only in TLS.
pub(crate) async fn handshake(
    to: impl ToSocketAddrs,
    name: &str,
    tls: Arc<ClientConfig>,
) -> io::Result<TlsStream<TcpStream>> {
    let name = ServerName::try_from(name.to_owned())
        .map_err(|_| invalid("Not a name at Althar's relay"))?;
    let connection = TcpStream::connect(to).await?;
    connection.set_nodelay(true)?;
    TlsConnector::from(tls).connect(name, connection).await
}

/// A channel to the home through the relay, by `name`, one of the home's names for its workers there: one connection,
/// which a worker's streams share (agent_slots.rs). Its TLS is the worker's own, so the channel speaks HTTP/2 over it as
/// it is.
#[cfg(target_os = "linux")]
pub(crate) async fn relayed_channel(
    name: &str,
    enrollment: &WorkerEnrollment<'_>,
) -> Result<tonic::transport::Channel, Failure> {
    use hyper_util::rt::TokioIo;
    use tower::service_fn;

    let relay = relay_name(name, enrollment.home_id)
        .ok_or_else(|| invalid("Not one of the home's names at Althar's relay"))?;
    let tls = worker_tls(enrollment)?;
    Ok(
        crate::grpc::kept_alive(tonic::transport::Endpoint::from_shared(format!(
            "http://{}",
            relay.name
        ))?)
        .connect_with_connector(service_fn(move |_| {
            let (relay, tls) = (relay.clone(), tls.clone());
            async move {
                let stream =
                    handshake((relay.nodes.as_str(), RELAY_PORT), &relay.name, tls).await?;
                Ok::<_, io::Error>(TokioIo::new(stream))
            }
        }))
        .await?,
    )
}

/// What a worker's previews through the relay take of their streams, all of them together: a burst at once, then
/// `PREVIEW_BYTES_PER_SECOND`.
pub(crate) struct PreviewPace(Mutex<Bucket>);

struct Bucket {
    per_second: u64,
    burst: i64,
    /// What may go now without waiting; below none, what those waiting have taken ahead.
    bytes: i64,
    at: Instant,
}

impl Bucket {
    fn new(per_second: u64, now: Instant) -> Self {
        let burst = i64::try_from(per_second / 8).unwrap_or(i64::MAX);
        Self {
            per_second,
            burst,
            bytes: burst,
            at: now,
        }
    }

    /// Takes `bytes` as at `now`: how long they wait to go, for the bucket to have had them.
    fn take(&mut self, bytes: usize, now: Instant) -> Duration {
        let since = now.saturating_duration_since(self.at);
        self.at = self.at.max(now);
        let grown = since.as_nanos() * u128::from(self.per_second) / 1_000_000_000;
        self.bytes = self
            .bytes
            .saturating_add(i64::try_from(grown).unwrap_or(i64::MAX))
            .min(self.burst)
            .saturating_sub(i64::try_from(bytes).unwrap_or(i64::MAX));
        if self.bytes >= 0 || self.per_second == 0 {
            return Duration::ZERO;
        }
        let owed =
            u128::from(self.bytes.unsigned_abs()) * 1_000_000_000 / u128::from(self.per_second);
        Duration::from_nanos(u64::try_from(owed).unwrap_or(u64::MAX))
    }
}

impl PreviewPace {
    pub(crate) fn new(per_second: u64) -> Self {
        Self(Mutex::new(Bucket::new(per_second, Instant::now())))
    }

    /// Waits until `bytes` more of a preview may go.
    pub(crate) async fn pace(&self, bytes: usize) {
        let wait = self
            .0
            .lock()
            .expect("preview pace")
            .take(bytes, Instant::now());
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

impl Default for PreviewPace {
    fn default() -> Self {
        Self::new(PREVIEW_BYTES_PER_SECOND)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcgen::{
        BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
        KeyUsagePurpose,
    };
    use rustls::{ServerConfig, server::WebPkiClientVerifier, server::danger::ClientCertVerifier};
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;

    const HOME: &str = "home_0123456789abcdef0123456789abcdef";
    const ENROLLED: &str = "home.althar.invalid";

    fn name(region: &str) -> String {
        format!("w-0123456789abcdef0123456789abcdef.{region}.althar-relay.net")
    }

    /// A certificate authority made for the test, and what it issues: a certificate and its key, in PEM.
    struct Authority {
        params: CertificateParams,
        key: KeyPair,
        pem: String,
    }

    impl Authority {
        fn new() -> Self {
            let key = KeyPair::generate().expect("a key");
            let mut params = CertificateParams::new(Vec::<String>::new()).expect("parameters");
            params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
            params.key_usages = vec![
                KeyUsagePurpose::KeyCertSign,
                KeyUsagePurpose::DigitalSignature,
            ];
            let pem = params.self_signed(&key).expect("a CA certificate").pem();
            Self { params, key, pem }
        }

        fn issue(&self, names: &[&str], purpose: ExtendedKeyUsagePurpose) -> (String, String) {
            let key = KeyPair::generate().expect("a key");
            let names = names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>();
            let mut params = CertificateParams::new(names).expect("parameters");
            params.extended_key_usages = vec![purpose];
            let issuer = Issuer::from_params(&self.params, &self.key);
            let certificate = params.signed_by(&key, &issuer).expect("a certificate");
            (certificate.pem(), key.serialize_pem())
        }
    }

    fn der(pem: &str) -> CertificateDer<'static> {
        CertificateDer::from_pem_slice(pem.as_bytes()).expect("a PEM certificate")
    }

    fn checks(
        authority: &Authority,
        certificate: &str,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let verifier = EnrolledName::new(
            authority.pem.as_bytes(),
            ENROLLED,
            Arc::new(ring::default_provider()),
        )
        .expect("a verifier");
        let routed_by = ServerName::try_from(name("eu")).expect("a server name");
        verifier.verify_server_cert(&der(certificate), &[], &routed_by, &[], UnixTime::now())
    }

    #[test]
    fn reads_only_this_homes_names_for_its_workers() {
        assert_eq!(
            relay_name(&name("eu"), HOME),
            Some(RelayName {
                name: name("eu"),
                nodes: "eu.althar-relay.net".to_owned(),
            })
        );
        assert_eq!(
            relay_name(
                "w-0123456789abcdef0123456789abcdef.na.relay.example.org",
                HOME
            )
            .map(|name| name.nodes),
            Some("na.relay.example.org".to_owned())
        );
        for wrong in [
            // Its API's door, another home's, a home id that isn't one, a region or a domain that isn't one.
            "h-0123456789abcdef0123456789abcdef.eu.althar-relay.net".to_owned(),
            "w-ffffffffffffffffffffffffffffffff.eu.althar-relay.net".to_owned(),
            "w-0123456789ABCDEF0123456789ABCDEF.eu.althar-relay.net".to_owned(),
            "w-0123456789abcdef0123456789abcdef.e.althar-relay.net".to_owned(),
            "w-0123456789abcdef0123456789abcdef.europe12.althar-relay.net".to_owned(),
            "w-0123456789abcdef0123456789abcdef.EU.althar-relay.net".to_owned(),
            "w-0123456789abcdef0123456789abcdef.eu.localhost".to_owned(),
            "w-0123456789abcdef0123456789abcdef.eu.-relay.net".to_owned(),
            "w-0123456789abcdef0123456789abcdef.eu.althar-relay.net.".to_owned(),
            "w-0123456789abcdef0123456789abcdef.eu.althar relay.net".to_owned(),
            "w-0123456789abcdef0123456789abcdef.eu.althar-relay.net:443".to_owned(),
            format!("{}.{}.net", name("eu"), "a".repeat(250)),
            String::new(),
        ] {
            assert_eq!(relay_name(&wrong, HOME), None, "{wrong}");
        }
        assert_eq!(relay_name(&name("eu"), "home_x"), None);
    }

    #[test]
    fn keeps_the_names_the_home_says_last_for_its_next_start() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("relays");
        fs::write(
            &path,
            format!("{}\nnot a name\n{}\n", name("eu"), name("eu")),
        )
        .expect("written");
        let names = RelayNames::open(path.clone(), HOME);
        assert_eq!(names.names(), [name("eu")]);

        // In the order said, once each, only this home's.
        names.hear(&[
            name("na"),
            "w-ffffffffffffffffffffffffffffffff.eu.althar-relay.net".to_owned(),
            name("eu"),
            name("na"),
        ]);
        assert_eq!(names.names(), [name("na"), name("eu")]);
        assert_eq!(
            RelayNames::open(path.clone(), HOME).names(),
            [name("na"), name("eu")]
        );

        // An older home's reply, or one with no relay, says none: what it heard last stays.
        names.hear(&[]);
        names.hear(&["not a name".to_owned()]);
        assert_eq!(names.names(), [name("na"), name("eu")]);

        // As many as regions a pass may name, at most.
        let many = (0..12)
            .map(|index| name(&format!("r{}", char::from(b'a' + index))))
            .collect::<Vec<_>>();
        names.hear(&many);
        assert_eq!(names.names(), many[..MAX_NAMES]);
        assert_eq!(
            RelayNames::open(path, "home_ffffffffffffffffffffffffffffffff").names(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn checks_the_home_by_its_enrolled_name_and_authority_not_the_relay_name() {
        let authority = Authority::new();
        let (home, _) = authority.issue(&[ENROLLED], ExtendedKeyUsagePurpose::ServerAuth);
        assert!(checks(&authority, &home).is_ok());
        // Another authority's certificate for the same name, and the home's authority's for the relay name: neither.
        let (stranger, _) =
            Authority::new().issue(&[ENROLLED], ExtendedKeyUsagePurpose::ServerAuth);
        assert!(checks(&authority, &stranger).is_err());
        let (routed, _) =
            authority.issue(&[name("eu").as_str()], ExtendedKeyUsagePurpose::ServerAuth);
        assert!(checks(&authority, &routed).is_err());
    }

    /// The home's door for its workers, as the relay passes a connection to it: TLS with the worker's certificate asked
    /// for, HTTP/2. What it saw of the worker's handshake: the server name, the protocol, and whether a certificate came.
    async fn door(
        authority: &Authority,
        names: &[&str],
    ) -> (
        u16,
        tokio::task::JoinHandle<io::Result<(Option<String>, Option<Vec<u8>>, bool)>>,
    ) {
        let (certificate, key) = authority.issue(names, ExtendedKeyUsagePurpose::ServerAuth);
        let mut roots = RootCertStore::empty();
        roots.add(der(&authority.pem)).expect("a root");
        let provider = Arc::new(ring::default_provider());
        let workers: Arc<dyn ClientCertVerifier> =
            WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone())
                .build()
                .expect("a client verifier");
        let mut tls = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_client_cert_verifier(workers)
            .with_single_cert(
                vec![der(&certificate)],
                PrivateKeyDer::from_pem_slice(key.as_bytes()).expect("a key"),
            )
            .expect("a server config");
        tls.alpn_protocols = vec![b"h2".to_vec()];
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let accepted = tokio::spawn(async move {
            let (connection, _) = listener.accept().await?;
            let stream = TlsAcceptor::from(Arc::new(tls)).accept(connection).await?;
            let (_, session) = stream.get_ref();
            Ok((
                session.server_name().map(str::to_owned),
                session.alpn_protocol().map(<[u8]>::to_vec),
                session
                    .peer_certificates()
                    .is_some_and(|chain| !chain.is_empty()),
            ))
        });
        (port, accepted)
    }

    #[tokio::test]
    async fn reaches_the_home_by_its_relay_name_with_its_own_certificate() {
        let authority = Authority::new();
        let (worker, worker_key) =
            authority.issue(&["worker"], ExtendedKeyUsagePurpose::ClientAuth);
        let enrollment = WorkerEnrollment {
            home_id: HOME,
            worker_id: "wrk_0123456789abcdef0123456789abcdef",
            home_ca_pem: authority.pem.as_bytes(),
            worker_certificate_pem: worker.as_bytes(),
            worker_private_key_pem: worker_key.as_bytes(),
            server_name: Some(ENROLLED),
        };
        let tls = worker_tls(&enrollment).expect("the worker's TLS");

        let (port, seen) = door(&authority, &[ENROLLED]).await;
        // Open until the door has taken it all in.
        let _through = handshake(("127.0.0.1", port), &name("eu"), tls.clone())
            .await
            .expect("through");
        let (server_name, protocol, certified) =
            seen.await.expect("the door").expect("a handshake");
        assert_eq!(server_name, Some(name("eu")));
        assert_eq!(protocol.as_deref(), Some(&b"h2"[..]));
        assert!(certified);

        // A door with another authority's certificate, for the name the worker was enrolled with: refused.
        let (port, _) = door(&Authority::new(), &[ENROLLED]).await;
        assert!(
            handshake(("127.0.0.1", port), &name("eu"), tls)
                .await
                .is_err()
        );
    }

    #[test]
    fn previews_through_the_relay_go_at_its_pace() {
        let start = Instant::now();
        let mut bucket = Bucket::new(PREVIEW_BYTES_PER_SECOND, start);
        // A burst goes at once.
        assert_eq!(bucket.take(250_000, start), Duration::ZERO);
        // Then 10 MB at once, in a preview's chunks, waits five seconds by its last.
        let mut last = Duration::ZERO;
        for _ in 0..5_000 {
            last = bucket.take(2_000, start);
        }
        assert_eq!(last, Duration::from_secs(5));
        // Once they've gone, the next waits for itself alone; after a pause, a burst goes at once again.
        let later = start + Duration::from_secs(5);
        assert_eq!(bucket.take(2_000, later), Duration::from_millis(1));
        let much_later = later + Duration::from_secs(60);
        assert_eq!(bucket.take(250_000, much_later), Duration::ZERO);
        assert_eq!(bucket.take(2_000_000, much_later), Duration::from_secs(1));
    }
}

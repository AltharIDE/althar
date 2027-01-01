//! Whether a worker can reach its workspace, from the worker (apps/host/src/worker/workerReach.ts): a worker calls its
//! workspace, never the other way round, so only the worker can say which of the addresses it was given it reaches. Each is
//! tried at once as the worker's own connection is made, where it has its enrollment: TCP, then TLS trusting only its
//! workspace's authority and showing its own certificate, then the workspace's first HTTP/2 settings, which it sends only once
//! it has taken the worker. So an answer is the workspace taking this worker, never only a port open.

use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::join_all;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{AlertDescription, CertificateError, ClientConfig, RootCertStore};
use serde::Serialize;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

/// How long one address may take to answer: a workspace on the same network answers within milliseconds.
const WITHIN: Duration = Duration::from_secs(5);
/// What a client says first on a gRPC connection: HTTP/2's preface, and settings that change none.
const HELLO: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0";

/// What an address gave back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reached {
    /// Its workspace took this worker.
    Answered,
    NoAnswer,
    Refused,
    NoRoute,
    /// Its name is unknown here.
    NoName,
    /// Something answered that isn't its workspace.
    NotHome,
    /// Its workspace, which didn't take this worker.
    Rejected,
    /// It couldn't be tried.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Tried {
    /// `host:port`, an IPv6 host in brackets.
    pub address: String,
    pub result: Reached,
    /// What TLS said, where the workspace refused this worker or something else answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<&'static str>,
}

/// This worker's own network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OwnNetwork {
    /// Another computer may reach it at these, IPv4 first.
    pub addresses: Vec<String>,
    pub tailscale: bool,
}

/// What a worker shows its workspace, as its enrollment keeps it: each PEM.
pub struct Identity {
    pub authority: Vec<u8>,
    pub certificate: Vec<u8>,
    pub key: Vec<u8>,
    /// The name its workspace's certificate carries.
    pub server_name: String,
}

/// Why a connection didn't come about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Gone(pub Reached, pub Option<&'static str>);

impl Gone {
    /// As a code's `join` says it, which knows no more of an address than whether it was reached and answered in time.
    pub(super) fn plainly(self) -> Reached {
        match self {
            Self(Reached::NotHome | Reached::Rejected, Some(LATE)) => Reached::NoAnswer,
            Self(Reached::NotHome | Reached::Rejected, _) => Reached::Failed,
            Self(result, _) => result,
        }
    }
}

const LATE: &str = "ETIMEDOUT";
const RESET: &str = "ECONNRESET";

/// `host:port`, as its two parts; an IPv6 host comes in brackets.
pub(super) fn parts(address: &str) -> Option<(&str, u16)> {
    let (host, port) = address.rsplit_once(':')?;
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    let port = port.parse().ok().filter(|port| *port > 0)?;
    (!host.is_empty()).then_some((host, port))
}

/// Connects, with no more than TCP.
pub(super) async fn tcp(host: &str, port: u16, within: Duration) -> Result<TcpStream, Gone> {
    let connecting = async {
        let named = tokio::net::lookup_host((host, port)).await;
        let named: Vec<SocketAddr> = named.map_err(|_| Gone(Reached::NoName, None))?.collect();
        let connected = TcpStream::connect(&named[..]).await;
        connected.map_err(|error| {
            let result = match error.kind() {
                ErrorKind::ConnectionRefused => Reached::Refused,
                ErrorKind::TimedOut => Reached::NoAnswer,
                ErrorKind::HostUnreachable
                | ErrorKind::NetworkUnreachable
                | ErrorKind::NetworkDown
                | ErrorKind::AddrNotAvailable => Reached::NoRoute,
                _ => Reached::Failed,
            };
            Gone(result, None)
        })
    };
    let connected = tokio::time::timeout(within, connecting).await;
    connected.unwrap_or(Err(Gone(Reached::NoAnswer, None)))
}

/// A certificate another computer refused, by the name OpenSSL has for what it said, as the TypeScript says it.
fn alert(said: AlertDescription) -> &'static str {
    match said {
        AlertDescription::HandshakeFailure => "ERR_SSL_SSL/TLS_ALERT_HANDSHAKE_FAILURE",
        AlertDescription::BadCertificate => "ERR_SSL_SSL/TLS_ALERT_BAD_CERTIFICATE",
        AlertDescription::UnsupportedCertificate => "ERR_SSL_SSL/TLS_ALERT_UNSUPPORTED_CERTIFICATE",
        AlertDescription::CertificateRevoked => "ERR_SSL_SSL/TLS_ALERT_CERTIFICATE_REVOKED",
        AlertDescription::CertificateExpired => "ERR_SSL_SSL/TLS_ALERT_CERTIFICATE_EXPIRED",
        AlertDescription::CertificateUnknown => "ERR_SSL_SSL/TLS_ALERT_CERTIFICATE_UNKNOWN",
        AlertDescription::UnknownCA => "ERR_SSL_TLSV1_ALERT_UNKNOWN_CA",
        AlertDescription::AccessDenied => "ERR_SSL_TLSV1_ALERT_ACCESS_DENIED",
        AlertDescription::DecryptError => "ERR_SSL_TLSV1_ALERT_DECRYPT_ERROR",
        AlertDescription::ProtocolVersion => "ERR_SSL_TLSV1_ALERT_PROTOCOL_VERSION",
        AlertDescription::InternalError => "ERR_SSL_TLSV1_ALERT_INTERNAL_ERROR",
        AlertDescription::CertificateRequired => "ERR_SSL_TLSV13_ALERT_CERTIFICATE_REQUIRED",
        AlertDescription::NoApplicationProtocol => "ERR_SSL_TLSV1_ALERT_NO_APPLICATION_PROTOCOL",
        _ => "ERR_SSL_ALERT",
    }
}

/// What failed once there was a connection, before its workspace's TLS was made.
fn not_secure(error: &std::io::Error) -> Gone {
    let said = error.get_ref().and_then(|error| error.downcast_ref());
    match said {
        // Its server's own word on this worker's certificate: its workspace, refusing it.
        Some(rustls::Error::AlertReceived(said)) => Gone(Reached::Rejected, Some(alert(*said))),
        Some(rustls::Error::InvalidCertificate(why)) => {
            let detail = match why {
                CertificateError::Expired | CertificateError::ExpiredContext { .. } => {
                    "CERT_HAS_EXPIRED"
                }
                CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => {
                    "CERT_NOT_YET_VALID"
                }
                CertificateError::NotValidForName
                | CertificateError::NotValidForNameContext { .. } => "ERR_TLS_CERT_ALTNAME_INVALID",
                CertificateError::BadSignature => "CERT_SIGNATURE_FAILURE",
                _ => "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
            };
            Gone(Reached::NotHome, Some(detail))
        }
        Some(_) => Gone(Reached::NotHome, Some("ERR_SSL_WRONG_VERSION_NUMBER")),
        None => Gone(Reached::Rejected, Some(RESET)),
    }
}

/// Trusts one authority alone, and shows a certificate where it has one.
pub(super) fn trusting(authority: &[u8], shows: Option<(&[u8], &[u8])>) -> Option<ClientConfig> {
    let mut roots = RootCertStore::empty();
    for certificate in CertificateDer::pem_slice_iter(authority) {
        roots.add(certificate.ok()?).ok()?;
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(roots);
    let Some((certificate, key)) = shows else {
        return Some(config.with_no_client_auth());
    };
    let chain = CertificateDer::pem_slice_iter(certificate).collect::<Result<Vec<_>, _>>();
    let key = PrivateKeyDer::from_pem_slice(key).ok()?;
    config.with_client_auth_cert(chain.ok()?, key).ok()
}

/// Connects as `config` has it, to the workspace by the name its certificate carries.
pub(super) async fn secure(
    (host, port): (&str, u16),
    (config, server_name): (&Arc<ClientConfig>, &str),
    within: Duration,
) -> Result<TlsStream<TcpStream>, Gone> {
    let server_name = ServerName::try_from(server_name.to_owned());
    let server_name = server_name.map_err(|_| Gone(Reached::Failed, None))?;
    let stream = tcp(host, port, within).await?;
    let connector = TlsConnector::from(Arc::clone(config));
    match tokio::time::timeout(within, connector.connect(server_name, stream)).await {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(error)) => Err(not_secure(&error)),
        Err(_) => Err(Gone(Reached::NotHome, Some(LATE))),
    }
}

/// The worker's own connection, as far as its workspace taking it.
async fn taken(at: (&str, u16), config: &Arc<ClientConfig>, server_name: &str) -> Result<(), Gone> {
    let mut stream = secure(at, (config, server_name), WITHIN).await?;
    let heard = async {
        stream.write_all(HELLO).await?;
        stream.flush().await?;
        stream.read(&mut [0; 9]).await
    };
    // Its workspace's TLS, then no settings: it didn't take this worker's certificate.
    let why = match tokio::time::timeout(WITHIN, heard).await {
        Ok(Ok(read)) if read > 0 => return Ok(()),
        Ok(Ok(_)) => RESET,
        Ok(Err(error)) => match not_secure(&error) {
            Gone(Reached::Rejected, Some(said)) => said,
            _ => RESET,
        },
        Err(_) => LATE,
    };
    Err(Gone(Reached::Rejected, Some(why)))
}

/// Each address tried at once, in the order given, as the worker connects where it knows who it is, else as far as TCP.
pub async fn reach_workspace(addresses: &[String], identity: Option<&Identity>) -> Vec<Tried> {
    let config = identity.map(|who| {
        let config = trusting(&who.authority, Some((&who.certificate, &who.key)));
        let config = config.map(|mut config| {
            config.alpn_protocols = vec![b"h2".to_vec()];
            Arc::new(config)
        });
        (config, &who.server_name)
    });
    let tries = addresses.iter().map(async |address| {
        let gone = match (parts(address), &config) {
            (None, _) | (_, Some((None, _))) => Err(Gone(Reached::Failed, None)),
            (Some(at), Some((Some(config), name))) => taken(at, config, name).await,
            (Some((host, port)), None) => tcp(host, port, WITHIN).await.map(drop),
        };
        let Gone(result, detail) = gone.err().unwrap_or(Gone(Reached::Answered, None));
        Tried {
            address: address.clone(),
            result,
            detail,
        }
    });
    join_all(tries).await
}

/// Whether an address is a tailnet's: Tailscale's own range, 100.64.0.0/10.
fn is_tailnet(address: &str) -> bool {
    address.parse().is_ok_and(|ip| match ip {
        IpAddr::V4(ip) => ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64,
        IpAddr::V6(_) => false,
    })
}

/// This computer's addresses another could reach it at, and whether one is Tailscale's.
pub fn own_network() -> OwnNetwork {
    let found = if_addrs::get_if_addrs().unwrap_or_default();
    // One set up but not running, as Docker's with nothing in it, is reached by nobody, and Node doesn't name it.
    let found = found
        .into_iter()
        .filter(|one| one.is_oper_up() && !one.is_loopback());
    let found: Vec<(String, IpAddr)> = found.map(|one| (one.name.clone(), one.ip())).collect();
    let of_a_link = |ip: &IpAddr| matches!(ip, IpAddr::V6(ip) if ip.is_unicast_link_local());
    let (four, six): (Vec<_>, Vec<_>) = found.iter().partition(|(_, ip)| ip.is_ipv4());
    let mut addresses: Vec<String> = Vec::new();
    for (_, ip) in four.into_iter().chain(six) {
        let address = ip.to_string();
        if !of_a_link(ip) && !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    OwnNetwork {
        tailscale: found.iter().any(|(name, _)| name.starts_with("tailscale"))
            || addresses.iter().any(|address| is_tailnet(address)),
        addresses,
    }
}

fn host_of(address: &str) -> Option<&str> {
    parts(address).map(|(host, _)| host)
}

fn said(tried: &Tried) -> String {
    let address = &tried.address;
    match tried.result {
        Reached::Answered => format!("{address} answered"),
        Reached::NoAnswer => format!("{address} didn’t answer"),
        Reached::Refused => format!("{address} refused the connection"),
        Reached::NoRoute => format!("{address} isn’t reachable from here"),
        Reached::NoName => {
            let host = host_of(address).unwrap_or(address);
            format!("{host} isn’t a name here")
        }
        Reached::NotHome => format!("something other than the workspace answered at {address}"),
        Reached::Rejected => format!("the workspace at {address} didn’t take this worker"),
        Reached::Failed => format!("{address} couldn’t be tried"),
    }
}

fn listed(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

fn results(tried: &[Tried]) -> String {
    listed(&tried.iter().map(said).collect::<Vec<_>>())
}

const REJECTED: &str = "The workspace didn’t take this worker’s certificate: remove it in Settings › Computers, then add it again.";

fn has(tried: &[Tried], result: Reached) -> bool {
    tried.iter().any(|one| one.result == result)
}

/// Why a worker can't reach its workspace, and what to do: each address and what it gave back, this computer's network, and
/// the way through that fits.
pub fn unreachable_words(tried: &[Tried], own: &OwnNetwork) -> String {
    let plain: Vec<String> = (own.addresses.iter())
        .filter(|address| !is_tailnet(address))
        .take(2)
        .cloned()
        .collect();
    let place = match (plain.is_empty(), own.tailscale) {
        (true, true) => "This machine has no network address but Tailscale’s.".to_owned(),
        (true, false) => "This machine has no network address.".to_owned(),
        (false, on) => {
            let on = if on {
                ", and on Tailscale"
            } else {
                ", and isn’t on Tailscale"
            };
            format!("This machine is on {}{on}.", listed(&plain))
        }
    };
    let theirs = tried
        .iter()
        .any(|one| host_of(&one.address).is_some_and(is_tailnet));
    let todo = match (own.tailscale, theirs) {
        _ if has(tried, Reached::Rejected) => REJECTED,
        _ if has(tried, Reached::Refused) => {
            "The workspace’s computer is there but Althar isn’t taking workers on it: check Althar is running there, then run the line Settings › Computers shows now."
        }
        (true, true) => {
            "Both are on Tailscale: check they’re signed in to the same tailnet, and that the workspace’s firewall lets Althar take connections, then run the line Settings › Computers shows now."
        }
        (true, false) => {
            "Run Tailscale on the workspace too, or put this machine on the workspace’s network, then run the line Settings › Computers shows now."
        }
        (false, true) => {
            "Run Tailscale on this machine, signed in to the workspace’s tailnet, or put it on the workspace’s network, then run the line Settings › Computers shows now."
        }
        (false, false) => {
            "Run Tailscale on both, or put this machine on the workspace’s network, then run the line Settings › Computers shows now."
        }
    };
    format!(
        "Can’t reach the workspace: {}. {place} {todo}",
        results(tried)
    )
}

/// Why a worker that joined can't connect, and what to do: its workspace took it at its enrollment port, and not at the port
/// its workers connect on, as a firewall that lets one through alone does.
pub fn joined_words(tried: &[Tried], own: &OwnNetwork) -> String {
    let todo = if has(tried, Reached::Rejected) {
        REJECTED.to_owned()
    } else {
        let port = tried.first().and_then(|one| parts(&one.address));
        let port = port.map_or(6770, |(_, port)| port);
        let tailscale = if own.tailscale {
            ""
        } else {
            ", or run Tailscale on both"
        };
        format!(
            "Let Althar take incoming connections on port {port} in the workspace’s firewall{tailscale}. The worker keeps trying, and connects by itself once it can; where the workspace’s network changed since, run the line Settings › Computers shows now."
        )
    };
    let results = results(tried);
    format!("Joined the workspace, but can’t connect to it: {results}. {todo}")
}

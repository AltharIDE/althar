//! A node's configuration: one TOML file, read and checked at start, every mistake named with the setting it's in.
//! Paths are read from the file's own folder when they aren't absolute. Every limit has PROTOCOL.md §8's default.
//!
//! [`Timings`] are the protocol's fixed intervals (15-second PINGs, six hours' warning before a pass ends), kept
//! out of the file: they are part of the protocol, not a node's choice. Tests shorten them.

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;
use thiserror::Error;

use crate::{
    keys::{self, PublicKey},
    limits::Rate,
    names::{valid_domain, valid_label, valid_region},
    proxy::Cidr,
};

/// The most client streams a link carries: the home takes 256 at once (§3.3), and one is the control stream.
pub const MAX_STREAMS_PER_LINK: usize = 255;

/// Why the configuration can't be used.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// The file couldn't be read.
    #[error("couldn't read {path}: {source}")]
    Read {
        /// The file.
        path: PathBuf,
        /// What reading it said.
        source: std::io::Error,
    },
    /// The file isn't TOML of the expected shape.
    #[error("{0}")]
    Parse(String),
    /// A setting's value can't be used.
    #[error("{setting}: {reason}")]
    Invalid {
        /// The setting, as the file names it.
        setting: &'static str,
        /// Why.
        reason: String,
    },
}

fn invalid(setting: &'static str, reason: impl Into<String>) -> ConfigError {
    ConfigError::Invalid {
        setting,
        reason: reason.into(),
    }
}

/// Whether a load balancer's PROXY protocol header starts every connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyProtocol {
    /// Every connection starts with a version 2 header; anything else is closed.
    Required,
    /// None is read; the socket's peer is the client.
    Off,
}

/// How logs are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    /// One JSON object a line, for production.
    Json,
    /// Plain lines, for a terminal.
    Text,
}

/// Where a node listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listen {
    /// Clients and links (TCP 443).
    pub public: SocketAddr,
    /// Other nodes (8443), with a mesh.
    pub mesh: Option<SocketAddr>,
    /// Metrics and health checks, on a private address.
    pub admin: SocketAddr,
}

/// A certificate chain and its key, in PEM files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Certificate {
    /// The chain, leaf first.
    pub chain: PathBuf,
    /// The private key.
    pub key: PathBuf,
}

/// Where trust comes from and where it's kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustSettings {
    /// The one root key this node trusts.
    pub root: PublicKey,
    /// Where the bundle is fetched, over HTTPS; none for a node whose bundle is placed by hand.
    pub url: Option<String>,
    /// Certificate authorities for that URL, in place of the public ones.
    pub ca: Option<PathBuf>,
    /// The file the newest bundle is kept in.
    pub state: PathBuf,
    /// How often the bundle is fetched.
    pub every: Duration,
}

/// Another node of the region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    /// Its name, which its mesh certificate is for.
    pub name: String,
    /// Where it listens for nodes, `host:port`.
    pub address: String,
}

/// The region's private mesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshSettings {
    /// The private certificate authority every node's mesh certificate comes from.
    pub ca: PathBuf,
    /// This node's mesh certificate, for its name.
    pub certificate: Certificate,
    /// The other nodes.
    pub peers: Vec<Peer>,
}

/// Every limit (PROTOCOL.md §8), and the node's own bounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitSettings {
    /// New client connections per home and client address.
    pub client_per_home: Rate,
    /// New client connections per client address, all homes.
    pub client: Rate,
    /// `unrecognized_name` answers per client address; past it, silence.
    pub unrecognized: Rate,
    /// Link attempts per address, before any is authenticated.
    pub link_attempts: Rate,
    /// Open client streams per home's link: at most 255, as the home's 256 concurrent streams include the control
    /// stream.
    pub streams_per_home: usize,
    /// Connections from one client address that may be at once before their ClientHello (or, for a link, its
    /// hello) has been read.
    pub handshakes_per_address: usize,
    /// Bytes a second through a client stream, each way.
    pub stream_bytes_per_second: u64,
    /// How long a client stream may carry nothing either way.
    pub stream_idle: Duration,
    /// From accepting a connection to holding its whole ClientHello (PROXY header included).
    pub client_hello: Duration,
    /// From a link's ClientHello to its welcome.
    pub link_hello: Duration,
    /// Connections open at once on the public port, in every state.
    pub max_connections: usize,
    /// Links held at once; past it, links are refused `busy`.
    pub max_links: usize,
    /// Keys each limiter holds.
    pub limiter_keys: usize,
}

impl Default for LimitSettings {
    fn default() -> Self {
        Self {
            client_per_home: Rate {
                per_minute: 20,
                burst: 10,
            },
            client: Rate {
                per_minute: 120,
                burst: 120,
            },
            unrecognized: Rate {
                per_minute: 30,
                burst: 30,
            },
            link_attempts: Rate {
                per_minute: 30,
                burst: 10,
            },
            streams_per_home: 255,
            handshakes_per_address: 16,
            stream_bytes_per_second: 8_000_000,
            stream_idle: Duration::from_secs(15 * 60),
            client_hello: Duration::from_secs(5),
            link_hello: Duration::from_secs(10),
            max_connections: 50_000,
            max_links: 20_000,
            limiter_keys: 100_000,
        }
    }
}

/// How the node goes away (PROTOCOL.md §3.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrainSettings {
    /// From the signal to stopping: readiness fails, DNS and balancers move on.
    pub grace: Duration,
    /// From stopping to closing whatever is left.
    pub timeout: Duration,
}

/// What logs say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogSettings {
    /// JSON or text.
    pub format: LogFormat,
    /// The least severe level written.
    pub level: tracing::Level,
    /// Whether connection logs carry the client's address (§10: only while needed for abuse handling).
    pub client_addresses: bool,
}

/// The protocol's fixed intervals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timings {
    /// How often each side of a link, or of a peer connection, sends a PING; two without an answer is dead.
    pub ping: Duration,
    /// How long before a pass ends the home is told it's expiring.
    pub expiring: Duration,
    /// The longest a link waits before looking at its pass's window again.
    pub pass_recheck: Duration,
    /// The least time between two renewed passes a link checks.
    pub renewal_spacing: Duration,
    /// How long a home has to answer a client stream, or a peer a forwarded one.
    pub stream_open: Duration,
    /// How long a closing link has to send its last control frame.
    pub close_grace: Duration,
    /// How long a look-up waits for the peers.
    pub lookup: Duration,
    /// How long a look-up's answer is kept.
    pub lookup_cache: Duration,
    /// How long an announcement, or a peer's TLS and HTTP/2 handshake, may take.
    pub peer_request: Duration,
    /// The longest wait between attempts to reach a peer.
    pub peer_backoff: Duration,
    /// How long one fetch of the trust bundle may take.
    pub trust_fetch: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            ping: Duration::from_secs(15),
            expiring: Duration::from_secs(6 * 3600),
            pass_recheck: Duration::from_secs(60),
            renewal_spacing: Duration::from_secs(10),
            stream_open: Duration::from_secs(10),
            close_grace: Duration::from_secs(1),
            lookup: Duration::from_secs(2),
            lookup_cache: Duration::from_secs(10),
            peer_request: Duration::from_secs(5),
            peer_backoff: Duration::from_secs(10),
            trust_fetch: Duration::from_secs(10),
        }
    }
}

/// A node's whole configuration, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// The relay's zone, `althar-relay.net` in production.
    pub domain: String,
    /// This node's region.
    pub region: String,
    /// This node's name, as `welcome` and its peers know it.
    pub node: String,
    /// Where it listens.
    pub listen: Listen,
    /// The public certificate for `link.<region>.<domain>`.
    pub tls: Certificate,
    /// Trust.
    pub trust: TrustSettings,
    /// The region's mesh, for a node with peers.
    pub mesh: Option<MeshSettings>,
    /// Whether a PROXY header starts each connection.
    pub proxy_protocol: ProxyProtocol,
    /// Where PROXY headers are accepted from; empty is anywhere.
    pub proxy_from: Vec<Cidr>,
    /// Limits.
    pub limits: LimitSettings,
    /// Draining.
    pub drain: DrainSettings,
    /// Logs.
    pub log: LogSettings,
    /// The protocol's intervals.
    pub timings: Timings,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    domain: String,
    region: String,
    node: String,
    proxy_protocol: ProxyProtocol,
    #[serde(default)]
    proxy_protocol_from: Vec<String>,
    listen: ListenFile,
    tls: CertificateFile,
    trust: TrustFile,
    mesh: Option<MeshFile>,
    #[serde(default)]
    limits: LimitsFile,
    #[serde(default)]
    drain: DrainFile,
    #[serde(default)]
    log: LogFile,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListenFile {
    public: String,
    mesh: Option<String>,
    admin: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CertificateFile {
    certificate: PathBuf,
    key: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrustFile {
    root: String,
    url: Option<String>,
    ca: Option<PathBuf>,
    state: PathBuf,
    every_seconds: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MeshFile {
    ca: PathBuf,
    certificate: PathBuf,
    key: PathBuf,
    #[serde(default)]
    peers: Vec<PeerFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PeerFile {
    name: String,
    address: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct RateFile {
    per_minute: u32,
    burst: u32,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct LimitsFile {
    client_per_home: Option<RateFile>,
    client: Option<RateFile>,
    unrecognized: Option<RateFile>,
    link_attempts: Option<RateFile>,
    streams_per_home: Option<usize>,
    handshakes_per_address: Option<usize>,
    stream_bytes_per_second: Option<u64>,
    stream_idle_seconds: Option<u64>,
    client_hello_seconds: Option<u64>,
    link_hello_seconds: Option<u64>,
    max_connections: Option<usize>,
    max_links: Option<usize>,
    limiter_keys: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct DrainFile {
    grace_seconds: Option<u64>,
    timeout_seconds: Option<u64>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct LogFile {
    format: Option<LogFormat>,
    level: Option<String>,
    client_addresses: Option<bool>,
}

impl Config {
    /// Reads and checks the file at `path`.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let folder = path.parent().unwrap_or(Path::new("."));
        Self::parse(&text, folder)
    }

    /// Reads and checks a configuration's text, with relative paths from `folder`.
    pub fn parse(text: &str, folder: &Path) -> Result<Self, ConfigError> {
        let file: File =
            toml::from_str(text).map_err(|error| ConfigError::Parse(error.to_string()))?;
        let path = |value: PathBuf| {
            if value.is_absolute() {
                value
            } else {
                folder.join(value)
            }
        };

        if !valid_domain(&file.domain) {
            return Err(invalid(
                "domain",
                "expected a lower-case DNS name of at least two labels, with no trailing dot",
            ));
        }
        if !valid_region(&file.region) {
            return Err(invalid("region", "expected 2 to 8 lower-case letters"));
        }
        if !valid_label(&file.node) {
            return Err(invalid(
                "node",
                "expected one lower-case DNS label (letters, digits and inner hyphens)",
            ));
        }

        let address = |setting, text: &str| {
            text.parse::<SocketAddr>().map_err(|_| {
                invalid(
                    setting,
                    format!("expected an address and port, not {text:?}"),
                )
            })
        };
        let listen = Listen {
            public: address("listen.public", &file.listen.public)?,
            mesh: file
                .listen
                .mesh
                .as_deref()
                .map(|text| address("listen.mesh", text))
                .transpose()?,
            admin: address("listen.admin", &file.listen.admin)?,
        };

        let root = keys::public_key(&file.trust.root).ok_or_else(|| {
            invalid(
                "trust.root",
                "expected the root's Ed25519 public key: 32 bytes in unpadded base64url, a point not of small order",
            )
        })?;
        if let Some(url) = &file.trust.url
            && (!url.starts_with("https://") || url.parse::<http::Uri>().is_err())
        {
            return Err(invalid("trust.url", "expected an https:// URL"));
        }
        let every = Duration::from_secs(file.trust.every_seconds.unwrap_or(30));
        if every.is_zero() {
            return Err(invalid("trust.every_seconds", "expected at least 1"));
        }
        let trust = TrustSettings {
            root,
            url: file.trust.url,
            ca: file.trust.ca.map(path),
            state: path(file.trust.state),
            every,
        };

        let mesh = match file.mesh {
            None => None,
            Some(mesh) => {
                let mut peers: Vec<Peer> = Vec::new();
                for peer in mesh.peers {
                    if !valid_label(&peer.name) {
                        return Err(invalid(
                            "mesh.peers.name",
                            format!("{:?} isn't a node name", peer.name),
                        ));
                    }
                    if peer.name == file.node || peers.iter().any(|known| known.name == peer.name) {
                        return Err(invalid(
                            "mesh.peers.name",
                            format!("{:?} is listed twice", peer.name),
                        ));
                    }
                    if peer
                        .address
                        .rsplit_once(':')
                        .is_none_or(|(host, port)| host.is_empty() || port.parse::<u16>().is_err())
                    {
                        return Err(invalid(
                            "mesh.peers.address",
                            format!("expected host:port, not {:?}", peer.address),
                        ));
                    }
                    peers.push(Peer {
                        name: peer.name,
                        address: peer.address,
                    });
                }
                if listen.mesh.is_none() {
                    return Err(invalid(
                        "listen.mesh",
                        "a node with a mesh listens for its peers",
                    ));
                }
                Some(MeshSettings {
                    ca: path(mesh.ca),
                    certificate: Certificate {
                        chain: path(mesh.certificate),
                        key: path(mesh.key),
                    },
                    peers,
                })
            }
        };

        let proxy_from = file
            .proxy_protocol_from
            .iter()
            .map(|text| {
                Cidr::parse(text).ok_or_else(|| {
                    invalid(
                        "proxy_protocol_from",
                        format!("expected an address range, not {text:?}"),
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if !proxy_from.is_empty() && file.proxy_protocol == ProxyProtocol::Off {
            return Err(invalid(
                "proxy_protocol_from",
                "only applies with proxy_protocol = \"required\"",
            ));
        }
        // Without it, anyone who reaches the node could name any address as the client's, and take a fresh limit
        // with every connection.
        if proxy_from.is_empty() && file.proxy_protocol == ProxyProtocol::Required {
            return Err(invalid(
                "proxy_protocol_from",
                "required with proxy_protocol = \"required\": the load balancer's address ranges",
            ));
        }

        let limits = limits(file.limits)?;
        let drain = DrainSettings {
            grace: Duration::from_secs(file.drain.grace_seconds.unwrap_or(20)),
            timeout: Duration::from_secs(file.drain.timeout_seconds.unwrap_or(60)),
        };
        let level = match file.log.level.as_deref().unwrap_or("info") {
            "error" => tracing::Level::ERROR,
            "warn" => tracing::Level::WARN,
            "info" => tracing::Level::INFO,
            "debug" => tracing::Level::DEBUG,
            "trace" => tracing::Level::TRACE,
            other => {
                return Err(invalid(
                    "log.level",
                    format!("expected error, warn, info, debug or trace, not {other:?}"),
                ));
            }
        };
        Ok(Self {
            domain: file.domain,
            region: file.region,
            node: file.node,
            listen,
            tls: Certificate {
                chain: path(file.tls.certificate),
                key: path(file.tls.key),
            },
            trust,
            mesh,
            proxy_protocol: file.proxy_protocol,
            proxy_from,
            limits,
            drain,
            log: LogSettings {
                format: file.log.format.unwrap_or(LogFormat::Json),
                level,
                client_addresses: file.log.client_addresses.unwrap_or(false),
            },
            timings: Timings::default(),
        })
    }
}

fn limits(file: LimitsFile) -> Result<LimitSettings, ConfigError> {
    let defaults = LimitSettings::default();
    let rate = |setting, value: Option<RateFile>, default: Rate| match value {
        None => Ok(default),
        Some(rate) if rate.per_minute > 0 && rate.burst > 0 => Ok(Rate {
            per_minute: rate.per_minute,
            burst: rate.burst,
        }),
        Some(_) => Err(invalid(
            setting,
            "per_minute and burst must both be at least 1",
        )),
    };
    let positive = |setting, value: Option<u64>, default: u64| match value {
        Some(0) => Err(invalid(setting, "expected at least 1")),
        value => Ok(value.unwrap_or(default)),
    };
    let count = |setting, value: Option<usize>, default: usize| match value {
        Some(0) => Err(invalid(setting, "expected at least 1")),
        value => Ok(value.unwrap_or(default)),
    };
    Ok(LimitSettings {
        client_per_home: rate(
            "limits.client_per_home",
            file.client_per_home,
            defaults.client_per_home,
        )?,
        client: rate("limits.client", file.client, defaults.client)?,
        unrecognized: rate(
            "limits.unrecognized",
            file.unrecognized,
            defaults.unrecognized,
        )?,
        link_attempts: rate(
            "limits.link_attempts",
            file.link_attempts,
            defaults.link_attempts,
        )?,
        streams_per_home: match file.streams_per_home {
            Some(streams) if streams > MAX_STREAMS_PER_LINK => {
                return Err(invalid(
                    "limits.streams_per_home",
                    format!(
                        "at most {MAX_STREAMS_PER_LINK}: a home takes 256 streams, one of them its control stream"
                    ),
                ));
            }
            streams => count(
                "limits.streams_per_home",
                streams,
                defaults.streams_per_home,
            )?,
        },
        handshakes_per_address: count(
            "limits.handshakes_per_address",
            file.handshakes_per_address,
            defaults.handshakes_per_address,
        )?,
        stream_bytes_per_second: positive(
            "limits.stream_bytes_per_second",
            file.stream_bytes_per_second,
            defaults.stream_bytes_per_second,
        )?,
        stream_idle: Duration::from_secs(positive(
            "limits.stream_idle_seconds",
            file.stream_idle_seconds,
            defaults.stream_idle.as_secs(),
        )?),
        client_hello: Duration::from_secs(positive(
            "limits.client_hello_seconds",
            file.client_hello_seconds,
            defaults.client_hello.as_secs(),
        )?),
        link_hello: Duration::from_secs(positive(
            "limits.link_hello_seconds",
            file.link_hello_seconds,
            defaults.link_hello.as_secs(),
        )?),
        max_connections: count(
            "limits.max_connections",
            file.max_connections,
            defaults.max_connections,
        )?,
        max_links: count("limits.max_links", file.max_links, defaults.max_links)?,
        limiter_keys: count(
            "limits.limiter_keys",
            file.limiter_keys,
            defaults.limiter_keys,
        )?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
        domain = "althar-relay.net"
        region = "eu"
        node = "eu-2"
        proxy_protocol = "required"
        proxy_protocol_from = ["10.0.0.0/8"]

        [listen]
        public = "[::]:443"
        admin = "127.0.0.1:9090"

        [tls]
        certificate = "link.pem"
        key = "/etc/althar-relay/link.key"

        [trust]
        root = "eIrodmfGwbCSMKhdzCKJrLBM_uaBR5b9w0NdD-O1iuU"
        url = "https://cloud.althar.ai/v1/relay/trust"
        state = "/var/lib/althar-relay/trust.json"
    "#;

    fn parse(text: &str) -> Result<Config, ConfigError> {
        Config::parse(text, Path::new("/etc/althar-relay"))
    }

    fn reason(text: &str) -> String {
        match parse(text) {
            Ok(_) => String::new(),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn reads_a_minimal_file_with_the_protocols_defaults() {
        let Ok(config) = parse(MINIMAL) else {
            panic!("{}", reason(MINIMAL));
        };
        assert_eq!(
            config.tls.chain,
            PathBuf::from("/etc/althar-relay/link.pem")
        );
        assert_eq!(config.tls.key, PathBuf::from("/etc/althar-relay/link.key"));
        assert_eq!(config.limits, LimitSettings::default());
        assert_eq!(config.trust.every, Duration::from_secs(30));
        assert_eq!(config.drain.grace, Duration::from_secs(20));
        assert_eq!(config.drain.timeout, Duration::from_secs(60));
        assert_eq!(config.log.format, LogFormat::Json);
        assert!(!config.log.client_addresses);
        assert!(config.mesh.is_none());
        assert_eq!(config.timings.ping, Duration::from_secs(15));
    }

    #[test]
    fn reads_a_full_file() {
        let text = format!(
            "{MINIMAL}\n{}",
            r#"
            [mesh]
            ca = "mesh-ca.pem"
            certificate = "mesh.pem"
            key = "mesh.key"
            peers = [{ name = "eu-1", address = "10.0.0.1:8443" }, { name = "eu-3", address = "eu-3.internal:8443" }]
            [limits]
            client_per_home = { per_minute = 40, burst = 20 }
            stream_bytes_per_second = 1000000
            max_links = 10
            [drain]
            grace_seconds = 5
            [log]
            format = "text"
            level = "debug"
            client_addresses = true
            "#
        )
        .replace("admin = \"127.0.0.1:9090\"", "admin = \"127.0.0.1:9090\"\nmesh = \"10.0.0.2:8443\"")
        .replace("[\"10.0.0.0/8\"]", "[\"10.0.0.0/8\", \"fd00::/8\"]");
        let Ok(config) = parse(&text) else {
            panic!("{}", reason(&text));
        };
        let Some(mesh) = config.mesh else {
            panic!("a mesh");
        };
        assert_eq!(mesh.peers.len(), 2);
        assert_eq!(mesh.ca, PathBuf::from("/etc/althar-relay/mesh-ca.pem"));
        assert_eq!(config.proxy_from.len(), 2);
        assert_eq!(
            config.limits.client_per_home,
            Rate {
                per_minute: 40,
                burst: 20
            }
        );
        assert_eq!(config.limits.client, LimitSettings::default().client);
        assert_eq!(config.limits.max_links, 10);
        assert_eq!(config.drain.grace, Duration::from_secs(5));
        assert_eq!(config.log.level, tracing::Level::DEBUG);
        assert!(config.log.client_addresses);
    }

    #[test]
    fn names_the_setting_that_is_wrong() {
        let cases = [
            (
                "domain = \"althar-relay.net\"",
                "domain = \"Althar-Relay.net\"",
                "domain:",
            ),
            ("region = \"eu\"", "region = \"europe-1\"", "region:"),
            ("node = \"eu-2\"", "node = \"eu_2\"", "node:"),
            (
                "public = \"[::]:443\"",
                "public = \"443\"",
                "listen.public:",
            ),
            (
                "eIrodmfGwbCSMKhdzCKJrLBM_uaBR5b9w0NdD-O1iuU",
                "eIrodmfGwbCSMKhdzCKJrLBM",
                "trust.root:",
            ),
            ("https://cloud", "http://cloud", "trust.url:"),
            (
                "proxy_protocol = \"required\"",
                "proxy_protocol = \"maybe\"",
                "proxy_protocol",
            ),
            (
                "[trust]",
                "[trust]\nevery_seconds = 0",
                "trust.every_seconds:",
            ),
            (
                "[tls]",
                "[limits]\nclient = { per_minute = 0, burst = 1 }\n[tls]",
                "limits.client:",
            ),
            (
                "[tls]",
                "[limits]\nmax_links = 0\n[tls]",
                "limits.max_links:",
            ),
            ("[tls]", "[log]\nlevel = \"loud\"\n[tls]", "log.level:"),
            ("[tls]", "[limits]\nstreams = 3\n[tls]", "unknown field"),
            ("\"10.0.0.0/8\"", "\"10.0.0.1/8\"", "proxy_protocol_from:"),
            (
                "proxy_protocol = \"required\"",
                "proxy_protocol = \"off\"",
                "proxy_protocol_from: only applies",
            ),
            (
                "proxy_protocol_from = [\"10.0.0.0/8\"]",
                "",
                "proxy_protocol_from: required with proxy_protocol",
            ),
            (
                "[tls]",
                "[limits]\nstreams_per_home = 256\n[tls]",
                "limits.streams_per_home: at most 255",
            ),
            (
                "[tls]",
                "[limits]\nhandshakes_per_address = 0\n[tls]",
                "limits.handshakes_per_address:",
            ),
            (
                "[tls]",
                "[mesh]\nca = \"a\"\ncertificate = \"b\"\nkey = \"c\"\n[tls]",
                "listen.mesh:",
            ),
            (
                "admin = \"127.0.0.1:9090\"",
                "admin = \"127.0.0.1:9090\"\nmesh = \"0.0.0.0:8443\"\n[mesh]\nca = \"a\"\ncertificate = \"b\"\nkey = \"c\"\npeers = [{ name = \"eu-2\", address = \"x:1\" }]",
                "mesh.peers.name:",
            ),
            (
                "admin = \"127.0.0.1:9090\"",
                "admin = \"127.0.0.1:9090\"\nmesh = \"0.0.0.0:8443\"\n[mesh]\nca = \"a\"\ncertificate = \"b\"\nkey = \"c\"\npeers = [{ name = \"eu-1\", address = \"10.0.0.1\" }]",
                "mesh.peers.address:",
            ),
        ];
        for (from, to, expected) in cases {
            let text = MINIMAL.replacen(from, to, 1);
            assert_ne!(text, MINIMAL, "{from}");
            let said = reason(&text);
            assert!(said.contains(expected), "{to}: {said}");
        }
        let missing = Config::load(Path::new("/nonexistent/relay.toml"));
        assert!(matches!(missing, Err(ConfigError::Read { .. })));
    }
}

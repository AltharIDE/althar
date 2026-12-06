//! A node: its configuration and everything it holds, the tasks it runs, and how a client is routed to its home.
//!
//! [`prepare`] reads every file the configuration names, so a mistake stops the node before it binds anything;
//! [`start`] runs it on listeners already bound, which lets tests bind port 0 and main bind the configured ports.

use std::{fmt, io, net::IpAddr, sync::Arc, time::Duration};

use rustls::ServerConfig;
use thiserror::Error;
use tokio::{net::TcpListener, task::JoinSet, time::Instant};
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

use crate::{
    admin,
    config::{Config, ConfigError},
    drain::{self, Lifecycle},
    fetch::{self, FetchError, Fetcher},
    limits::{Concurrency, Limiter},
    link::LinkHandle,
    listener,
    mesh::{self, Mesh},
    metrics::Metrics,
    names::{HomeId, Names},
    router::{Holder, Known, Router},
    time::Clock,
    tls::{self, TlsError},
    trust::Trust,
};

/// TLS handshakes one address may have under way at once on the mesh port: a peer makes one at a time.
const PEER_HANDSHAKES_PER_ADDRESS: usize = 4;

/// How often limiters forget buckets that have filled again.
const SWEEP_EVERY: Duration = Duration::from_secs(30);

/// Why a node couldn't start.
#[derive(Debug, Error)]
pub enum StartError {
    /// The configuration can't be used.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// TLS material can't be used.
    #[error(transparent)]
    Tls(#[from] TlsError),
    /// The trust URL can't be fetched from.
    #[error(transparent)]
    Fetch(#[from] FetchError),
    /// A port couldn't be bound.
    #[error("couldn't listen on {address}: {source}")]
    Bind {
        /// The address.
        address: std::net::SocketAddr,
        /// What binding said.
        source: io::Error,
    },
}

/// The limiters (PROTOCOL.md §8).
#[derive(Debug)]
pub struct Limits {
    /// New client connections per client address, all homes.
    pub client: Limiter<IpAddr>,
    /// New client connections per home and client address.
    pub client_per_home: Limiter<(HomeId, IpAddr)>,
    /// `unrecognized_name` answers per client address.
    pub unrecognized: Limiter<IpAddr>,
    /// Link attempts per address.
    pub link_attempts: Limiter<IpAddr>,
    /// Connections per client address not yet past their ClientHello, or a link's hello.
    pub handshakes: Arc<Concurrency<IpAddr>>,
    /// Connections per address to the mesh port not yet past TLS.
    pub peer_handshakes: Arc<Concurrency<IpAddr>>,
}

impl Limits {
    fn sweep(&self, now: Instant) {
        self.client.sweep(now);
        self.client_per_home.sweep(now);
        self.unrecognized.sweep(now);
        self.link_attempts.sweep(now);
    }
}

/// Where a client's home is.
#[derive(Debug)]
pub enum Route {
    /// On a link here.
    Here(Arc<LinkHandle>),
    /// On a peer.
    At(Holder),
    /// Nowhere this node knows of.
    Nowhere,
}

/// Everything a node holds.
pub struct Node {
    /// The configuration it runs with.
    pub config: Config,
    /// The names it serves.
    pub names: Names,
    /// The clock passes and bundles are read against.
    pub clock: Arc<dyn Clock>,
    /// The trust bundle.
    pub trust: Trust,
    /// Homes to links.
    pub router: Router,
    /// The limiters.
    pub limits: Limits,
    /// The metrics.
    pub metrics: Metrics,
    /// Its phase.
    pub lifecycle: Lifecycle,
    /// TLS for links.
    pub link_tls: Arc<ServerConfig>,
    /// The mesh, for a node with peers.
    pub mesh: Option<Mesh>,
    /// Fires when the node stops: everything closes.
    pub stop: CancellationToken,
    fetcher: Option<Fetcher>,
}

impl fmt::Debug for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Node")
            .field("node", &self.config.node)
            .field("region", &self.config.region)
            .finish_non_exhaustive()
    }
}

/// A client's address in a log line, or `-` where the configuration keeps addresses out of logs (§10).
#[derive(Debug)]
pub struct Shown(Option<IpAddr>);

impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(address) => write!(f, "{address}"),
            None => f.write_str("-"),
        }
    }
}

impl Node {
    /// Where `home` is: here, on a peer, or (after asking the peers, whose answer is kept 10 seconds) nowhere.
    pub async fn route(&self, home: &HomeId) -> Route {
        match self.router.find(home, Instant::now()) {
            Known::Here(link) => Route::Here(link),
            Known::At(holder) => Route::At(holder),
            Known::Nowhere => Route::Nowhere,
            Known::Unknown => {
                let Some(mesh) = &self.mesh else {
                    return Route::Nowhere;
                };
                let Some(answer) = mesh.lookup(self, home).await else {
                    self.metrics.lookups.get("skipped").inc();
                    return Route::Nowhere;
                };
                let result = if answer.is_some() {
                    "found"
                } else {
                    "not_found"
                };
                self.metrics.lookups.get(result).inc();
                self.router.remember(*home, answer.clone(), Instant::now());
                answer.map_or(Route::Nowhere, Route::At)
            }
        }
    }

    /// `client` as logs may show it.
    pub fn shown(&self, client: IpAddr) -> Shown {
        Shown(self.config.log.client_addresses.then_some(client))
    }

    /// Updates the trust gauges from the bundle held.
    pub fn observe_trust(&self) {
        match self.trust.held() {
            Some(bundle) => {
                self.metrics
                    .trust_seq
                    .set(i64::try_from(bundle.seq).unwrap_or(i64::MAX));
                self.metrics
                    .trust_lapses_at
                    .set(bundle.lapses_at().millis() / 1000);
            }
            None => {
                self.metrics.trust_seq.set(-1);
                self.metrics.trust_lapses_at.set(0);
            }
        }
    }

    /// The metrics, with the sizes of the bounded maps.
    pub fn render_metrics(&self) -> String {
        let mut out = self.metrics.render();
        let (announced, answers) = self.router.sizes();
        let sizes = [
            ("client", self.limits.client.len()),
            ("client_per_home", self.limits.client_per_home.len()),
            ("unrecognized", self.limits.unrecognized.len()),
            ("link_attempts", self.limits.link_attempts.len()),
            ("handshakes", self.limits.handshakes.len()),
            ("announcements", announced),
            ("lookup_answers", answers),
        ];
        out.push_str("# HELP althar_relay_table_entries Entries held in each bounded table.\n");
        out.push_str("# TYPE althar_relay_table_entries gauge\n");
        for (table, size) in sizes {
            out.push_str(&format!(
                "althar_relay_table_entries{{table=\"{table}\"}} {size}\n"
            ));
        }
        out
    }
}

/// Reads every file the configuration names and builds the node, without binding anything.
pub fn prepare(config: Config, clock: Arc<dyn Clock>) -> Result<Node, StartError> {
    let names = Names::new(&config.domain).ok_or_else(|| ConfigError::Invalid {
        setting: "domain",
        reason: "not a zone".into(),
    })?;
    let link_tls = tls::link_server(
        &config.tls.chain,
        &config.tls.key,
        &names.link(&config.region),
    )?;
    let mesh = config
        .mesh
        .as_ref()
        .map(|settings| Mesh::new(settings, &config.node))
        .transpose()?;
    let fetcher = match &config.trust.url {
        Some(url) => {
            let roots = config
                .trust
                .ca
                .as_deref()
                .map(tls::load_roots)
                .transpose()?;
            Some(Fetcher::new(url, tls::https_client(roots)?)?)
        }
        None => None,
    };
    let (trust, problem) = Trust::open(config.trust.root, config.trust.state.clone());
    if let Some(problem) = problem {
        error!(%problem, "starting without the stored trust bundle: new links wait for a fetched one");
    }
    let limits = &config.limits;
    let node = Node {
        names,
        clock,
        trust,
        router: Router::new(&config.node, config.timings.lookup_cache),
        limits: Limits {
            client: Limiter::new(limits.client, limits.limiter_keys),
            client_per_home: Limiter::new(limits.client_per_home, limits.limiter_keys),
            unrecognized: Limiter::new(limits.unrecognized, limits.limiter_keys),
            link_attempts: Limiter::new(limits.link_attempts, limits.limiter_keys),
            handshakes: Concurrency::new(limits.handshakes_per_address),
            peer_handshakes: Concurrency::new(PEER_HANDSHAKES_PER_ADDRESS),
        },
        metrics: Metrics::default(),
        lifecycle: Lifecycle::default(),
        link_tls: Arc::new(link_tls),
        mesh,
        stop: CancellationToken::new(),
        fetcher,
        config,
    };
    node.observe_trust();
    Ok(node)
}

/// The ports a node listens on, bound.
#[derive(Debug)]
pub struct Listeners {
    /// Clients and links.
    pub public: TcpListener,
    /// Peers, with a mesh.
    pub mesh: Option<TcpListener>,
    /// Metrics and health.
    pub admin: TcpListener,
}

impl Listeners {
    /// Binds the configured addresses.
    pub async fn bind(config: &Config) -> Result<Self, StartError> {
        let bind = |address| async move {
            TcpListener::bind(address)
                .await
                .map_err(|source| StartError::Bind { address, source })
        };
        Ok(Self {
            public: bind(config.listen.public).await?,
            mesh: match (config.listen.mesh, &config.mesh) {
                (Some(address), Some(_)) => Some(bind(address).await?),
                _ => None,
            },
            admin: bind(config.listen.admin).await?,
        })
    }
}

/// A running node.
#[derive(Debug)]
pub struct Running {
    node: Arc<Node>,
    tasks: JoinSet<()>,
}

/// Runs a prepared node on bound listeners.
pub fn start(node: Node, listeners: Listeners) -> Running {
    let fetcher = node.fetcher.clone();
    let node = Arc::new(node);
    node.metrics.ready.set(1);
    let mut tasks = JoinSet::new();
    tasks.spawn(listener::listen(node.clone(), listeners.public));
    tasks.spawn(admin::serve(node.clone(), listeners.admin));
    tasks.spawn(drain::run(node.clone()));
    if let Some(mesh_listener) = listeners.mesh {
        tasks.spawn(mesh::listen(node.clone(), mesh_listener));
    }
    mesh::connect_peers(&node);
    if let Some(fetcher) = fetcher {
        tasks.spawn(fetch::run(node.clone(), fetcher));
    }
    tasks.spawn({
        let node = node.clone();
        async move {
            loop {
                tokio::select! {
                    () = tokio::time::sleep(SWEEP_EVERY) => node.limits.sweep(Instant::now()),
                    () = node.stop.cancelled() => return,
                }
            }
        }
    });
    info!(
        node = %node.config.node,
        region = %node.config.region,
        domain = %node.config.domain,
        trust_seq = node.trust.held().map(|bundle| bundle.seq),
        "relay node started",
    );
    Running { node, tasks }
}

impl Running {
    /// The node.
    pub fn node(&self) -> &Arc<Node> {
        &self.node
    }

    /// Starts draining, as `SIGTERM` does.
    pub fn drain(&self) {
        self.node.lifecycle.request_drain();
    }

    /// Stops at once, closing everything.
    pub fn stop(&self) {
        self.node.stop.cancel();
    }

    /// Resolves once the node has stopped and its own tasks have ended.
    pub async fn stopped(mut self) {
        self.node.stop.cancelled().await;
        while self.tasks.join_next().await.is_some() {}
        info!("relay node stopped");
    }
}

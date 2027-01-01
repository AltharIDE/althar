//! The workspace's side of its workers, open (`listenWorkers` and `openWorkers`,
//! packages/runtime/src/api/workerWorkspace/network.ts): its port, its ledger, and, where it is its own authority, what signs a
//! worker's key and makes a one-time code. It opens as the workspace starts where `workers.json` says it takes workers, and as the
//! person first adds one where it says nothing yet.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SharedClock;
use althar_kit::files::{PrivateFileError, TaskRoot, read_alone, write_private};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::addresses::home_addresses;
use crate::authority::{Authority, key_fingerprint, worker_key};
use crate::codes::{Codes, Grant, Made};
use crate::enrolling::Enrolling;
use crate::ledger::{EnrolledWorker, Ledger, LedgerError};
use crate::listener::{Listener, Listens, Serves};
use crate::operator::{Kept, Named, invalid};
use crate::relay::HomeRelay;
use crate::runs::pool::{Connects, Options, Pool};
use crate::{WorkersError, WorkersErrorCode};

/// The port a workspace takes workers on, where it is free; another the system picks where it isn't.
pub const WORKER_PORT: u16 = 6770;
/// The longest `workers.json` is.
const MOST: usize = 16_384;

/// What `workers.json` says.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Configuration {
    /// An operator's own certificates, and where it listens.
    Operator(Named),
    /// Kept by the workspace itself once the person adds a worker: its own authority's certificates, on this port.
    Managed { port: u16 },
}

fn configured(profile: &Path) -> Result<Option<Configuration>, WorkersError> {
    let read = read_alone(&profile.join("workers.json"), MOST).map_err(private)?;
    let Some(read) = read else {
        return Ok(None);
    };
    let read: Value = serde_json::from_slice(&read).map_err(|_| invalid())?;
    if read.is_null() {
        return Ok(None);
    }
    let port = read["port"]
        .as_u64()
        .and_then(|port| u16::try_from(port).ok());
    match (read["version"].as_u64(), port) {
        (Some(1), _) => {
            let named = serde_json::from_value(read).map_err(|_| invalid())?;
            Ok(Some(Configuration::Operator(named)))
        }
        (Some(2), Some(port @ 1..)) => Ok(Some(Configuration::Managed { port })),
        _ => Err(invalid()),
    }
}

/// Why a file the operator named isn't taken: one others may read says so.
pub(crate) fn private(error: PrivateFileError) -> WorkersError {
    match error {
        PrivateFileError::System(_) => invalid(),
        error => WorkersError::new(WorkersErrorCode::UnsafePermissions, error.to_string()),
    }
}

fn unopened(error: LedgerError) -> WorkersError {
    match error {
        LedgerError::Refused(error) => error,
        LedgerError::Private(error) => private(error),
        LedgerError::Sqlite(_) | LedgerError::NotDrawn(_) => invalid(),
    }
}

fn unlistened() -> WorkersError {
    let why = "Could not start the worker listener. Check its certificate files, address and port.";
    WorkersError::new(WorkersErrorCode::HostUnavailable, why)
}

impl From<LedgerError> for WorkersError {
    fn from(error: LedgerError) -> Self {
        match error {
            LedgerError::Refused(error) => error,
            error => Self::new(WorkersErrorCode::StorageUnavailable, error.to_string()),
        }
    }
}

/// What the workspace opens its workers' side with.
#[derive(Clone)]
pub struct Opens {
    pub profile: PathBuf,
    pub worktrees: TaskRoot,
    pub workspace_id: String,
    pub background: Background,
    /// The release it brings its workers to: its own.
    pub release: Option<String>,
    /// Hears of a worker connected, or gone.
    pub connects: Option<Connects>,
}

/// What a workspace that is its own authority signs its workers with.
struct Signs {
    authority: Authority,
    ledger: Ledger,
    workspace_id: String,
    port: u16,
    clock: SharedClock,
}

impl Signs {
    /// Enrolls a worker by its key, named, and signs it: the same key again is the same worker. It writes the ledger.
    fn enroll(
        &self,
        public_key: &[u8],
        name: &str,
        ssh: Option<&str>,
    ) -> Result<Grant, WorkersError> {
        let key = worker_key(public_key)?;
        let worker_id = self
            .ledger
            .enroll_named(&key_fingerprint(&key), name, ssh)?;
        let now = self.clock.now_millis();
        Ok(Grant {
            certificate: self.authority.issue(&key, &worker_id, now)?,
            workspace_id: self.workspace_id.clone(),
            worker_id,
            authority: self.authority.certificate().to_owned(),
            server_name: Grant::server_name(),
            port: self.port,
            addresses: home_addresses(self.port),
            relays: None,
        })
    }
}

/// The workspace its own authority: it enrolls workers itself, rather than by an operator's certificates.
struct Managed {
    signs: Arc<Signs>,
    enrolling: Enrolling,
}

/// The workspace's side of its workers, open until it is closed or let go of.
pub struct Workers {
    listener: Listener,
    pool: Pool,
    ledger: Ledger,
    managed: Option<Managed>,
    scope: Scope,
}

/// What an opening read, before it listens.
struct Read {
    address: IpAddr,
    ca: Vec<u8>,
    certificate: Vec<u8>,
    key: Vec<u8>,
    authority: Option<Authority>,
    relay: Option<HomeRelay>,
    ledger: Ledger,
}

impl Read {
    fn of(on: &Opens, configuration: &Configuration) -> Result<Self, WorkersError> {
        let clock = on.background.clock();
        let ledger =
            || Ledger::open(&on.profile, &on.workspace_id, clock.clone()).map_err(unopened);
        match configuration {
            Configuration::Operator(named) => {
                let worktrees = on.worktrees.now();
                let kept = Kept {
                    profile: &on.profile,
                    worktrees: &worktrees,
                };
                let relay = named.relay(&kept)?;
                let files = named.files(&kept)?;
                Ok(Self {
                    address: files.address,
                    ca: files.ca,
                    certificate: files.certificate,
                    key: files.key,
                    authority: None,
                    relay,
                    ledger: ledger()?,
                })
            }
            Configuration::Managed { .. } => {
                let authority = Authority::of(&on.profile, clock.now_millis())?;
                Ok(Self {
                    address: Ipv6Addr::UNSPECIFIED.into(),
                    ca: authority.certificate().as_bytes().to_vec(),
                    certificate: authority.serves.certificate.as_bytes().to_vec(),
                    key: authority.serves.key.as_bytes().to_vec(),
                    authority: Some(authority),
                    relay: None,
                    ledger: ledger()?,
                })
            }
        }
    }
}

/// Runs what waits on the disk off the threads that answer.
async fn aside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, WorkersError> + Send + 'static,
) -> Result<T, WorkersError> {
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_else(|_| Err(unlistened()))
}

impl Workers {
    /// Opens it as the workspace starts, its work in `scope`: none where it takes no workers.
    pub async fn kept(on: &Opens, scope: &Scope) -> Result<Option<Self>, WorkersError> {
        let profile = on.profile.clone();
        match aside(move || configured(&profile)).await? {
            None => Ok(None),
            Some(configuration) => Self::start(on, configuration, scope).await.map(Some),
        }
    }

    /// Lets a workspace take workers, now, without a restart (the person's Add a worker): it keeps a managed configuration, makes
    /// its own authority, and opens its port, [`WORKER_PORT`] where that is free, else the one the system picks, kept, so a worker
    /// finds it there again.
    pub async fn open(on: &Opens, scope: &Scope) -> Result<Self, WorkersError> {
        if let Some(open) = Self::kept(on, scope).await? {
            return Ok(open);
        }
        let configuration = Configuration::Managed { port: WORKER_PORT };
        let open = Self::start(on, configuration, scope).await?;
        let path = on.profile.join("workers.json");
        let kept = json!({ "version": 2, "port": open.port() }).to_string();
        aside(move || write_private(&path, kept.as_bytes()).map_err(|_| invalid())).await?;
        Ok(open)
    }

    /// One that is its own authority, whose port something else holds, listens on one the system picks for this run rather than
    /// not at all: a worker set up meanwhile is told that one.
    async fn start(
        on: &Opens,
        configuration: Configuration,
        scope: &Scope,
    ) -> Result<Self, WorkersError> {
        let port = match &configuration {
            Configuration::Operator(named) => named.port,
            Configuration::Managed { port } => *port,
        };
        let opens = on.clone();
        let read = aside(move || Read::of(&opens, &configuration)).await?;
        match Self::listen(on, &read, port, scope).await {
            Err(_) if read.authority.is_some() => Self::listen(on, &read, 0, scope).await,
            listening => listening,
        }
    }

    async fn listen(
        on: &Opens,
        read: &Read,
        port: u16,
        scope: &Scope,
    ) -> Result<Self, WorkersError> {
        let scope = scope.child();
        let clock = on.background.clock().clone();
        let workspace_id = on.workspace_id.as_str().into();
        let mut options = Options::new(workspace_id, read.ledger.clone(), on.background.clone());
        options.release = on.release.clone();
        options.connects = on.connects.clone();
        let pool = Pool::new(options, &scope);
        let listens = Listens {
            workspace_id: on.workspace_id.clone(),
            ledger: read.ledger.clone(),
            clock: clock.clone(),
            background: on.background.clone(),
            pool: pool.clone(),
        };
        let serves = Serves {
            authority: &read.ca,
            certificate: &read.certificate,
            key: &read.key,
        };
        let address = SocketAddr::from((read.address, port));
        let listener = Listener::open(listens, address, &serves, &scope).await;
        let listener = listener.map_err(|error| {
            tracing::warn!(%error, "The workers' port couldn't be opened");
            unlistened()
        })?;
        // Its workers hear where it may be reached now with each heartbeat, and keep it for when it moves.
        let port = listener.port();
        pool.home_addresses(move || home_addresses(port));
        if let Some(relay) = &read.relay {
            let relay = relay.clone();
            relay.keep(listener.clone(), &on.background, &scope);
        }
        let managed = match &read.authority {
            None => None,
            Some(authority) => {
                let signs = Arc::new(Signs {
                    authority: authority.clone(),
                    ledger: read.ledger.clone(),
                    workspace_id: on.workspace_id.clone(),
                    port: listener.port(),
                    clock: clock.clone(),
                });
                let enrolls = signs.clone();
                let codes = Codes::new(
                    on.workspace_id.clone(),
                    clock,
                    Arc::new(move |key: &[u8], name: &str| enrolls.enroll(key, name, None)),
                );
                let background = on.background.clone();
                let enrolling =
                    Enrolling::new(codes, authority, listener.port(), background, &scope);
                Some(Managed {
                    signs,
                    enrolling: enrolling.ok_or_else(unlistened)?,
                })
            }
        };
        Ok(Self {
            listener,
            pool,
            ledger: read.ledger.clone(),
            managed,
            scope,
        })
    }

    /// The port its workers connect to.
    pub fn port(&self) -> u16 {
        self.listener.port()
    }

    /// Where a worker may reach the workspace now, `host:port`, best first.
    pub fn addresses(&self) -> Vec<String> {
        home_addresses(self.port())
    }

    /// Whether the workspace is its own authority: it adds workers itself.
    pub fn is_managed(&self) -> bool {
        self.managed.is_some()
    }

    /// What it keeps of its workers.
    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    /// Its workers connected now, and the runs it gives them.
    pub fn pool(&self) -> &Pool {
        &self.pool
    }

    /// Takes a worker out of this workspace: its certificate is no longer accepted, and it gets no more work. Connected now, it hears
    /// so and takes itself off its computer; away, it hears so once it connects again.
    pub fn revoke(&self, worker_id: &str) -> Result<(), WorkersError> {
        self.ledger.revoke(worker_id)?;
        self.pool.remove(worker_id);
        Ok(())
    }

    /// Every worker enrolled, connected or not.
    pub fn workers(&self) -> Result<Vec<EnrolledWorker>, WorkersError> {
        Ok(self.ledger.workers()?)
    }

    fn managed(&self) -> Result<&Managed, WorkersError> {
        self.managed.as_ref().ok_or_else(|| {
            let why = "This workspace takes workers by its operator’s certificates.";
            WorkersError::invalid(why)
        })
    }

    /// Enrolls a worker by its key, SPKI in DER, named: the same key again is the same worker. It writes the ledger.
    pub fn enroll(
        &self,
        public_key: &[u8],
        name: &str,
        ssh: Option<&str>,
    ) -> Result<Grant, WorkersError> {
        self.managed()?.signs.enroll(public_key, name, ssh)
    }

    /// A one-time code, for a worker by this name.
    pub async fn code(&self, name: &str) -> Result<Made, WorkersError> {
        self.managed()?.enrolling.make(name).await
    }

    /// The projects a worker may work on, as the person picked them: those it loses stop their runs there.
    pub fn assign(&self, worker_id: &str, project_ids: &[String]) -> Result<(), WorkersError> {
        self.managed()?;
        Ok(self.ledger.assign(worker_id, project_ids)?)
    }

    /// The ids of the codes a worker joined with, while each is kept.
    pub fn joined_with(&self, worker_id: &str) -> Vec<String> {
        let managed = self.managed.as_ref();
        managed.map_or_else(Vec::new, |managed| managed.enrolling.joined_with(worker_id))
    }

    /// Serves a worker's connection that came some other way: as [`Listener::serves`].
    pub fn serves<S>(
        &self,
        connection: S,
        verified: impl FnOnce() + Send + 'static,
    ) -> impl Future<Output = ()> + Send + 'static
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        self.listener.serves(connection, verified)
    }

    /// Stops it: its ports closed, and every connection to them cut.
    pub async fn close(&self) {
        self.pool.close().await;
        self.scope.close().await;
    }
}

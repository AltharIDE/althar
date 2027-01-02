//! Connections to code hosts and trackers (docs/architecture/06, ADR-011; packages/runtime/src/connections/connections.ts):
//! a person's sign-in to a service, on this device. Signing in is the service's own, where it gives a desktop app a token
//! without a secret (GitHub's device flow, Linear's browser sign-in with PKCE), or a token the person pastes. The token goes
//! to the keychain; the store keeps which product, which instance, which account, and the name the token is kept under.
//!
//! A service refusing the token once isn't taken at its word: Althar looks again, once for however many calls were refused
//! together, and only a token refused again, or gone from the keychain, is no good. A connection made with gh's or glab's
//! sign-in then takes the tool's again, since the tool may have replaced its token; otherwise it needs its person to sign in
//! again, and says so, and why. Althar's own keychain or store failing it is no refusal: the call can be tried again, and
//! the connection stays as it was.

mod adopting;
mod checking;
pub mod connectivity;
mod errors;
pub mod fetches;
mod forks;
mod guarded;
mod guide;
mod issue_reading;
mod issue_search;
mod issues;
mod kept;
mod looks;
mod loopback;
mod offered;
mod places;
mod reaching;
mod rows;
mod saving;
pub mod services;
mod sign_ins;
mod unfurling;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_connectors::credentials::{AdapterOptions, Credential, Credentials};
use althar_connectors::errors::ConnectorFailed;
use althar_connectors::model::{Account, CodeHost, Product, Tracker, Workspace};
use althar_connectors::products::Adapter;
use althar_connectors::service_api::{Client, ServiceApi};
use althar_git::Git;
use althar_kit::background::{AfterOpen, Background, KeyedLock, Scope};
use althar_kit::clock::SharedClock;
use althar_record::{Cause, Ledger, fields};
use althar_rt_store::{Instance, Lane, ReadError, Reads};
use rusqlite::Connection;
use tokio::sync::{OwnedRwLockReadGuard, RwLock};

pub use checking::{Check, PushCause};
pub use errors::{ConnectionError, OtherAccount, WouldLoseReach, service_failed};
pub use guide::{CliSignIn, CommitsAs, Found, Guide, TokenPage};
pub use issue_reading::{IssueRead, Unread};
pub use issue_search::{FoundIssues, Next, Within, container_among};
pub use offered::{
    Apps, Checks, CliTokens, CliTool, CliUnanswered, ClisHere, Connectors, Makes, Offered,
};
pub use places::{Place, page_of};
pub use reaching::{CodeAt, HostOf, Linked, RemotePlace, Resolved, git_target, signed_remote};
pub use rows::{ConnectionInfo, State};
pub use saving::{Pasted, TakenFrom};
pub use sign_ins::{SignInAt, SignInStart, SignInState, Started, WhyEnded};

use crate::secrets::Secrets;
use guarded::Watch;
use kept::SignedInAs;
use rows::Row;

/// What the connections stand on.
#[derive(Clone)]
pub struct Parts {
    /// What they write through.
    pub ledger: Ledger,
    /// What they read on.
    pub reads: Reads,
    /// Which workspace this is.
    pub instance: Arc<Instance>,
    /// Where their tokens are kept.
    pub secrets: Arc<dyn Secrets>,
    /// What there is to connect to.
    pub connectors: Arc<Connectors>,
    /// Git, for where the projects' code is.
    pub git: Git,
    /// Starts background work, by name, and has the time.
    pub background: Background,
    /// Where that work runs.
    pub scope: Arc<Scope>,
    /// What waits for the first screen.
    pub after_open: AfterOpen,
}

/// Whose an act on a connection is, and the command it is made by, where one is being answered.
#[derive(Clone, Debug)]
pub struct By {
    /// Who.
    pub actor_id: String,
    /// The command.
    pub cause: Option<Cause>,
}

/// A connection's adapters, signed in through it, each call of theirs watched for a sign-in that stopped working.
#[derive(Clone, Default)]
pub struct Adapters {
    /// As a code host.
    pub host: Option<Arc<dyn CodeHost>>,
    /// As a tracker.
    pub tracker: Option<Arc<dyn Tracker>>,
    /// Its API past the model.
    pub api: Option<Arc<dyn ServiceApi>>,
}

/// A ready connection's tracker, with the workspace it reaches where it reaches one, for listing someone's issues.
#[derive(Clone)]
pub struct Tracking {
    /// The connection.
    pub connection_id: String,
    /// Its product.
    pub product: Product,
    /// The workspace.
    pub workspace: Option<Workspace>,
    /// The tracker.
    pub tracker: Arc<dyn Tracker>,
}

/// What reads through a connection and acts on it holds a share of it ([`Connections::while_there`]); a removal says so
/// first, then takes the whole, so it waits for those under way, and one taken after sees it and does nothing.
#[derive(Default)]
struct Using {
    shares: Arc<RwLock<()>>,
    /// How many removals of it are under way: shares are refused while any is, and taken again once none is.
    removing: usize,
}

/// What a connection's adapters are made from: where it is, and of what product.
#[derive(Clone, PartialEq, Eq)]
struct MadeFrom {
    product: String,
    api_url: String,
    web_url: String,
}

/// A share of a connection, asked for.
enum Share {
    Taken(OwnedRwLockReadGuard<()>),
    Waits(Arc<RwLock<()>>),
    Removing,
}

struct Shared {
    parts: Parts,
    /// What writes a connection's credential, one at a time a connection: a renewal, so a rotated refresh token is never
    /// used twice; a sign-in, a tool's sign-in taking over, and a removal, so none puts back a token another has just
    /// replaced or removed.
    writing: KeyedLock,
    /// What makes or renews a connection, one at a time an account, so two sign-ins to it at once make one connection.
    accounts: KeyedLock,
    using: Mutex<HashMap<String, Using>>,
    /// Each with what it was made from.
    adapters: Mutex<HashMap<String, (MadeFrom, Adapters)>>,
    looks: Mutex<HashMap<String, looks::Looked>>,
    flows: Mutex<HashMap<String, sign_ins::Flow>>,
    /// What answered on the servers the remotes name, by service and host: asked once a launch.
    servers: Mutex<places::Servers>,
    /// What hosts said of forks, and who can push there.
    forks: forks::Said,
}

/// The connections on this device. Cloning it shares it.
#[derive(Clone)]
pub struct Connections(Arc<Shared>);

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The host an address names; empty for what is no address.
pub fn hostname_of(url: &str) -> String {
    let url = url::Url::parse(url).ok();
    let host = url.as_ref().and_then(|url| url.host_str());
    host.unwrap_or_default().to_lowercase()
}

/// A removal under way, over however it ends: stopped or failed, it keeps the shares, as what holds one still may, and the
/// next removal waits for it.
struct Removing<'a> {
    of: &'a Connections,
    id: &'a str,
    removed: bool,
}

impl<'a> Removing<'a> {
    fn begin(of: &'a Connections, id: &'a str) -> Self {
        held(&of.0.using).entry(id.to_owned()).or_default().removing += 1;
        Self {
            of,
            id,
            removed: false,
        }
    }
}

impl Drop for Removing<'_> {
    fn drop(&mut self) {
        let mut using = held(&self.of.0.using);
        if let Some(of) = using.get_mut(self.id) {
            of.removing = of.removing.saturating_sub(1);
            if self.removed && of.removing == 0 {
                using.remove(self.id);
            }
        }
    }
}

impl Connections {
    /// Those kept, on these parts. Each takes what one removed before it left, as one made again by an Althar before this one
    /// didn't; and once the first screen is shown, each that doesn't know its workspace yet asks it.
    pub async fn begin(parts: Parts) -> Self {
        let this = Self(Arc::new(Shared {
            parts,
            writing: KeyedLock::new(),
            accounts: KeyedLock::new(),
            using: Mutex::default(),
            adapters: Mutex::default(),
            looks: Mutex::default(),
            flows: Mutex::default(),
            servers: Mutex::default(),
            forks: forks::Said::default(),
        }));
        if let Err(error) = this.adopt_all().await {
            tracing::warn!(%error, "Connections made again didn’t take over what they held");
        }
        let (asking, parts) = (this.clone(), &this.0.parts);
        let (scope, gate) = (&parts.scope, parts.after_open.clone());
        let learn = async move { asking.learn_workspaces().await };
        (parts.background).after_open("connection-workspaces", scope, gate, learn);
        this
    }

    fn clock(&self) -> &SharedClock {
        self.0.parts.background.clock()
    }

    fn now(&self) -> i64 {
        self.clock().now_millis()
    }

    /// The products a person can connect, and the way to them.
    pub fn connectors(&self) -> &Connectors {
        &self.0.parts.connectors
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.0.parts.reads.run(Lane::Interactive, read).await
    }

    /// Does what must be finished once it is begun, whatever becomes of the call that asked, Althar quitting among it: work
    /// of its own, which the call waits for. What it can't leave half done it begins only while `stands` allows.
    async fn finishing<T: Send + 'static>(
        &self,
        name: &'static str,
        work: impl Future<Output = Result<T, ConnectionError>> + Send + 'static,
    ) -> Result<T, ConnectionError> {
        let Parts {
            background, scope, ..
        } = &self.0.parts;
        let done = background.finish(name, scope, work).join().await.done();
        done.unwrap_or(Err(ConnectionError::Stopping))
    }

    /// Refuses the step of such work that can't be left half done, once Althar is stopping: what waited its turn until then
    /// leaves everything as it was.
    fn stands(&self) -> Result<(), ConnectionError> {
        match self.0.parts.scope.is_closed() {
            true => Err(ConnectionError::Stopping),
            false => Ok(()),
        }
    }

    /// The connections on this device, oldest first.
    pub async fn list(&self) -> Result<Vec<ConnectionInfo>, ReadError> {
        let connectors = self.connectors();
        let rows = self.rows().await?;
        Ok(rows.iter().map(|row| row.info(connectors)).collect())
    }

    /// What a product's adapter is made from, at an instance of it.
    fn options(
        &self,
        api_url: &str,
        web_url: &str,
        credentials: Arc<dyn Credentials>,
    ) -> AdapterOptions {
        let connectors = self.connectors();
        AdapterOptions {
            fetch: connectors.fetch.clone(),
            api_url: api_url.to_owned(),
            web_url: web_url.to_owned(),
            credentials,
            clock: self.clock().clone(),
            merge: connectors.merge.clone(),
        }
    }

    /// Who a credential signs in as, asked of the service by the cheapest call it has, such as GitHub's `GET /user`: none
    /// where the product has no adapter to ask.
    async fn account_with(
        &self,
        product: Product,
        (api_url, web_url): (&str, &str),
        credential: Credential,
    ) -> Option<Result<Account, ConnectorFailed>> {
        let make = self.connectors().of(product)?.make.as_ref()?;
        let made = make(self.options(api_url, web_url, Arc::new(credential)));
        match made {
            Adapter {
                host: Some(host), ..
            } => Some(host.account().await),
            Adapter {
                tracker: Some(tracker),
                ..
            } => Some(tracker.account().await),
            _ => None,
        }
    }

    fn adapters_of(&self, row: &Row) -> Adapters {
        // Those kept were made from the row as another call read it, which may have changed since, or may have been read
        // before this one was.
        let from = MadeFrom {
            product: row.product.clone(),
            api_url: row.api_url.clone(),
            web_url: row.web_url.clone(),
        };
        if let Some((made_from, known)) = held(&self.0.adapters).get(&row.id)
            && *made_from == from
        {
            return known.clone();
        }
        let Some(product) = row.known() else {
            return Adapters::default();
        };
        let connections = Arc::downgrade(&self.0);
        let options = self.options(
            &row.api_url,
            &row.web_url,
            Arc::new(SignedInAs {
                connections: connections.clone(),
                connection_id: row.id.clone(),
                product,
            }),
        );
        let watch = Watch::new(connections, &row.id);
        let make = self.connectors().of(product);
        let make = make.and_then(|one| one.make.as_ref());
        let made = make.map_or_else(Adapter::default, |make| make(options.clone()));
        let adapters = Adapters {
            host: made.host.map(|host| watch.host(host)),
            tracker: made.tracker.map(|tracker| watch.tracker(tracker)),
            api: Some(watch.api(Arc::new(Client::new(product, options)))),
        };
        held(&self.0.adapters).insert(row.id.clone(), (from, adapters.clone()));
        adapters
    }

    /// Lets go of a connection's adapters, made for what it was before.
    fn forget(&self, connection_id: &str) {
        held(&self.0.adapters).remove(connection_id);
    }

    /// A connection's adapters, signed in through it.
    pub async fn adapters(
        &self,
        connection_id: &str,
    ) -> Result<(ConnectionInfo, Adapters), ReadError> {
        let row = self.row(connection_id).await?;
        Ok((row.info(self.connectors()), self.adapters_of(&row)))
    }

    /// Every ready tracker.
    pub async fn trackers(&self) -> Result<Vec<Tracking>, ReadError> {
        let rows = self.rows().await?;
        let tracking = |row: Row| {
            let ready = row.state == State::Ready;
            let tracker = ready.then(|| self.adapters_of(&row).tracker).flatten()?;
            Some(Tracking {
                product: row.known()?,
                connection_id: row.id,
                workspace: row.workspace,
                tracker,
            })
        };
        Ok(rows.into_iter().filter_map(tracking).collect())
    }

    fn shares_of(&self, connection_id: &str) -> Arc<RwLock<()>> {
        let mut using = held(&self.0.using);
        let using = using.entry(connection_id.to_owned()).or_default();
        using.shares.clone()
    }

    /// A share of a connection, taken in the step that sees nothing is removing it, so one taken inside another never waits
    /// behind a removal that waits for that other. What a share waits for is a removal whose asker has gone, which holds the
    /// whole already.
    fn share_of(&self, connection_id: &str) -> Share {
        let mut using = held(&self.0.using);
        let using = using.entry(connection_id.to_owned()).or_default();
        if using.removing > 0 {
            return Share::Removing;
        }
        match using.shares.clone().try_read_owned() {
            Ok(share) => Share::Taken(share),
            Err(_) => Share::Waits(using.shares.clone()),
        }
    }

    fn is_removing(&self, connection_id: &str) -> bool {
        let using = held(&self.0.using);
        using
            .get(connection_id)
            .is_some_and(|using| using.removing > 0)
    }

    /// Removes the connection once nothing it reads for is under way: what reads through it with `while_there` then ends
    /// first, and none starts after.
    pub async fn remove(&self, connection_id: &str, by: By) -> Result<(), ConnectionError> {
        let mut under_way = Removing::begin(self, connection_id);
        let whole = self.shares_of(connection_id).write_owned().await;
        let (this, id) = (self.clone(), connection_id.to_owned());
        let removing = async move {
            // Its shares are let go only once it is removed: each taken after reads so in its row.
            let _whole = whole;
            this.0.writing.with_lock(&id, this.removed(&id, by)).await
        };
        self.finishing("Connections.remove", removing).await?;
        under_way.removed = true;
        Ok(())
    }

    async fn removed(&self, connection_id: &str, by: By) -> Result<(), ConnectionError> {
        let row = self.row(connection_id).await?;
        self.stands()?;
        let (gone, By { actor_id, cause }) = (row.clone(), by);
        let written = self.0.parts.ledger.write(cause, move |writing| {
            let kind = "connection.removed";
            gone.move_to(writing, State::Removed, kind, &actor_id, fields! {})
        });
        written.await?;
        self.forget(connection_id);
        Ok(self.0.parts.secrets.remove(&row.credential_ref).await?)
    }

    /// Does `work`, which reads through the connection and acts on what it read, unless the connection is removed or being
    /// removed: then nothing, and none. A removal waits for one under way to end, so what it read is acted on whole, before
    /// it, or not at all. One may be inside another for the same connection.
    pub async fn while_there<F: Future>(
        &self,
        connection_id: &str,
        work: F,
    ) -> Result<Option<F::Output>, ReadError> {
        let _share = match self.share_of(connection_id) {
            Share::Removing => return Ok(None),
            Share::Taken(share) => share,
            Share::Waits(shares) => shares.read_owned().await,
        };
        // Taken after its removal began, or after it ended, the share reads nothing: checked once held, so none slips past.
        if self.is_removing(connection_id) {
            return Ok(None);
        }
        match self.row(connection_id).await {
            Err(ReadError::NotFound { .. }) => Ok(None),
            Err(error) => Err(error),
            Ok(_) => Ok(Some(work.await)),
        }
    }
}

//! Phones in through Althar's relay (`serveRelay`, packages/runtime/src/api/clients/relayedDoor.ts; apps/relay/PROTOCOL.md):
//! the pass that says this workspace may ([`pass`]), the link that brings them ([`link`]), and the door they come to
//! ([`door`]). The relay reads nothing of what it carries: a phone's TLS runs to the workspace's own certificate, the one it
//! pinned when it paired. [`here`] is how this computer keeps all of it, as the person switches it; [`reaches`] what a window
//! is told.

pub mod door;
mod going_away;
pub mod here;
pub mod link;
pub mod pass;
pub mod reaches;
mod session;

pub use self::session::RelayStream;

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Queue, Scope};
use althar_relay::names::{Door, HomeId, Names};
use futures_util::future::BoxFuture;
use serde_json::Value;

use crate::certificates::Served;
use crate::network::Listens;
use door::{RelayedDoor, TakesWorkers};
use link::{LinkError, LinkEvent, LinkOptions, Nodes, RelayLink, Reports};
use pass::{RelayKey, read_pass};

/// How often a renewed pass is looked for, beside whenever the link asks for one.
const RENEWAL_LOOK: Duration = Duration::from_secs(10 * 60);

/// The workspace's pass, asked for afresh: none where there is none to have now.
pub type Renews = Arc<dyn Fn() -> BoxFuture<'static, Option<Value>> + Send + Sync>;

/// What the relay is served with.
pub struct RelayOptions {
    /// What the door serves: the certificate and key of the workspace's own listener.
    pub served: Served,
    /// The relay's zone.
    pub domain: String,
    pub key: Arc<RelayKey>,
    /// The signed pass as it came.
    pub pass: Value,
    /// What the workspace runs, for the relay's logs.
    pub software: String,
    pub renews: Option<Renews>,
    /// Hears what happens to the link, in order.
    pub reports: Reports,
    /// The workspace's door for its workers.
    pub workers: Option<Arc<dyn TakesWorkers>>,
    /// Where the relay's nodes are, and what authority theirs is: a test's own.
    pub nodes: Option<Nodes>,
    pub authority: Option<rustls::RootCertStore>,
}

/// The workspace's relay, served until it is closed.
pub struct ServedRelay {
    door: RelayedDoor,
    scope: Scope,
}

/// A workspace's names at the relay, region by region, in its pass's order.
pub fn names_of(workspace_id: &str, regions: &[String], domain: &str) -> Vec<String> {
    let (Some(home), Some(names)) = (HomeId::from_id(workspace_id), Names::new(domain)) else {
        return Vec::new();
    };
    let named = regions.iter();
    named
        .map(|region| names.home(&home, Door::Api, region))
        .collect()
}

impl ServedRelay {
    /// Opens the relayed door and the link that brings phones to it, and keeps its pass current, in `scope`. It fails on a
    /// pass that isn't this workspace's alone: one that has ended waits for its renewal.
    pub async fn open(
        on: &Listens,
        scope: &Scope,
        options: RelayOptions,
    ) -> Result<Self, LinkError> {
        let workspace_id = on.identities.instance().workspace_id.clone();
        let first = read_pass(&options.pass, &workspace_id, options.key.public_key())?;
        let scope = scope.child();
        let names = names_of(&workspace_id, &first.pass.regions, &options.domain);
        let door = RelayedDoor::open(on, &scope, &options.served, names, options.workers)
            .map_err(|_| LinkError::Certificate)?;
        // The link asking for a new pass, as the relay says it is ending or refuses it, has one looked for at once.
        let asked = Queue::sliding(1);
        let (asks, tells) = (asked.clone(), options.reports);
        let reports: Reports = Arc::new(move |event| {
            let needs = matches!(event, LinkEvent::NeedsPass { .. });
            let (asks, told) = (asks.clone(), tells(event));
            Box::pin(async move {
                told.await;
                if needs {
                    asks.offer(());
                }
            })
        });
        let link = LinkOptions {
            workspace_id: workspace_id.clone(),
            domain: options.domain.clone(),
            key: options.key.clone(),
            pass: options.pass,
            software: options.software,
            door: Arc::new(door.clone()),
            reports,
            nodes: options.nodes,
            authority: options.authority,
        };
        let opened = RelayLink::open(&on.background, &scope, link);
        let link = match opened {
            Ok(link) => link,
            Err(error) => {
                scope.close().await;
                return Err(error);
            }
        };
        if let Some(renews) = options.renews {
            let (door, key, domain) = (door.clone(), options.key, options.domain);
            let renewed = move || {
                let (link, door, key) = (link.clone(), door.clone(), key.clone());
                let (domain, workspace_id) = (domain.clone(), workspace_id.clone());
                let read = renews();
                async move {
                    let Some(next) = read.await else { return };
                    let Ok(read) = read_pass(&next, &workspace_id, key.public_key()) else {
                        return;
                    };
                    if read.pass.serial == link.serial() {
                        return;
                    }
                    match link.renew(next) {
                        Ok(()) => door.rename(names_of(&workspace_id, &read.pass.regions, &domain)),
                        Err(error) => {
                            tracing::warn!(%error, "This workspace’s renewed relay pass couldn’t be taken; it keeps the one it has");
                        }
                    }
                }
            };
            on.background
                .run("relayedDoor.renewal", &scope, move |looping| async move {
                    loop {
                        if looping.take_within(&asked, RENEWAL_LOOK).await.is_err() {
                            return;
                        }
                        looping.round(renewed()).await;
                    }
                });
        }
        Ok(Self { door, scope })
    }

    /// Serves phones the relay brings from now on a certificate made again, of the same key alone.
    pub fn use_certificate(&self, served: &Served) -> Result<(), crate::network::NotListening> {
        self.door.use_certificate(served)
    }

    /// Ends it: the link closes, whoever came through it is cut, and no code carries the workspace's relay names.
    pub async fn close(self) {
        self.door.close();
        self.scope.close().await;
    }
}

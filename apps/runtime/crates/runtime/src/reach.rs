//! The runtime as its devices reach it: every connection of a client's served one way, whichever way it came in, and the
//! listener phones come in by, with what of it the environment says.

use std::ffi::OsString;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use althar_kit::background::{Background, Queue, Scope};
use althar_protocol::approval::{Approval, Asking};
use althar_protocol::frames::{Incoming, Outgoing};
use althar_protocol::server::Admitted;
use althar_protocol::{Authority, Behind, Connection, Ended, Workspace, serve_frames};
use althar_rt_api::errors::client_refused;
use althar_rt_api::{Api, Services};
use althar_rt_reach::approvals::attestation::Verifier;
use althar_rt_reach::approvals::attestation::revocations::{Revocations, from_google};
use althar_rt_reach::approvals::challenges::ApprovalChallenges;
use althar_rt_reach::door::{ServesApi, SocketIn, SocketOut};
use althar_rt_reach::identities::ClientIdentities;
use althar_rt_reach::phones::PhonesGiven;
use althar_rt_reach::relay::here::{CloudAnswer, CloudRefused, RelayCloud};
use althar_rt_reach::relay::reaches::Allowed;
use althar_web::Web;
use althar_wire::generated::{ApiError, ClientIdentity};
use futures_util::future::BoxFuture;

use crate::environment::Environment;

/// What serves the API to every client of the runtime's.
pub struct Serving {
    pub api: Arc<Api>,
    launch_id: String,
    behind: Behind,
    /// How many connections it has served, each one's id its count.
    connected: AtomicU64,
}

/// Whether a client may still ask anything, by the devices as they stand, and the call a phone approved.
struct StillMay {
    identities: ClientIdentities,
    approvals: ApprovalChallenges,
}

impl std::fmt::Debug for StillMay {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("StillMay")
    }
}

impl Authority for StillMay {
    fn check<'a>(
        &'a self,
        identity: &'a ClientIdentity,
    ) -> BoxFuture<'a, Result<(), Box<ApiError>>> {
        Box::pin(async move {
            let checked = self.identities.check(identity).await;
            checked.map_err(client_refused)
        })
    }

    fn admit<'a>(&'a self, asking: Asking<'a>) -> BoxFuture<'a, Admitted> {
        Box::pin(async move {
            let Asking {
                identity,
                admin_listener,
                rules,
                said,
                payload,
            } = asking;
            let admitted = (self.approvals)
                .admit(identity, admin_listener, rules, said, payload)
                .await
                .map_err(client_refused)?;
            Ok(admitted.map(|approved| {
                let (approvals, id) = (self.approvals.clone(), approved.challenge_id.clone());
                let take = move || approvals.take(&id).map_err(client_refused);
                Approval::new(
                    approved.identity,
                    approved.approver_id,
                    approved.challenge_id,
                    take,
                )
            }))
        })
    }
}

impl Serving {
    pub fn new(services: Services, launch_id: String) -> Self {
        Self {
            api: Arc::new(Api(Arc::new(services))),
            launch_id,
            behind: Behind::default(),
            connected: AtomicU64::new(0),
        }
    }

    /// The API over a connection, as `identity` may use it, until it closes or its device's leave to come in is taken: then it
    /// is cut, and nothing more of it is said. `admin_listener` is whether it came in where the person's own clients may make
    /// the calls that are theirs alone.
    pub fn serve<I: Incoming, O: Outgoing>(
        &self,
        identity: ClientIdentity,
        incoming: I,
        outgoing: O,
        admin_listener: bool,
    ) -> impl Future<Output = Ended> + use<I, O> {
        // Its own for this launch and no other, for what it says of where it is to go with it.
        let count = self.connected.fetch_add(1, Ordering::Relaxed);
        let id: Arc<str> = format!("{}:{count}", self.launch_id).into();
        let services = &self.api.0;
        let here = services.presence.connected(id.clone());
        let revocation = services.identities.watch(&identity.device_id);
        let instance = services.identities.instance();
        let connection = Connection {
            id,
            identity,
            workspace: Workspace {
                person_id: instance.person_id.clone(),
                device_id: instance.device_id.clone(),
            },
            admin_listener,
            behind: self.behind.clone(),
            authority: Some(Arc::new(StillMay {
                identities: services.identities.clone(),
                approvals: services.approvals.clone(),
            })),
        };
        let served = serve_frames(incoming, outgoing, connection, self.api.clone());
        async move {
            let _here = here;
            tokio::select! {
                biased;
                () = revocation.revoked() => Ended::Closed,
                ended = served => ended,
            }
        }
    }
}

impl ServesApi for Serving {
    fn serve(
        &self,
        identity: ClientIdentity,
        incoming: SocketIn,
        outgoing: SocketOut,
    ) -> BoxFuture<'static, ()> {
        let served = Serving::serve(self, identity, incoming, outgoing, true);
        Box::pin(async move {
            if let Ended::Broken(why) = served.await {
                tracing::warn!(why, "A device's connection broke the protocol");
            }
        })
    }
}

/// Whether the person's Althar account is on, as the app's feature flag says: off, nothing reaches the cloud, nor the relay,
/// which is behind it. Cloning it shares it.
#[derive(Clone, Debug, Default)]
pub struct Accounts(Arc<AtomicBool>);

impl Accounts {
    pub fn turn(&self, on: bool) {
        self.0.store(on, Ordering::Release);
    }

    /// Whether the relay may be switched, asked as a switch's turn comes.
    pub fn allow(&self) -> Allowed {
        let on = self.0.clone();
        Arc::new(move || on.load(Ordering::Acquire))
    }
}

/// Althar Cloud, until the person's account is served here: nobody is signed in, and it is asked nothing.
pub struct NobodySignedIn;

impl RelayCloud for NobodySignedIn {
    fn who(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(std::future::ready(None))
    }

    fn session(&self) -> BoxFuture<'_, u64> {
        Box::pin(std::future::ready(0))
    }

    fn register_key<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, CloudAnswer> {
        Box::pin(std::future::ready(Err(CloudRefused::default())))
    }

    fn pass<'a>(&'a self, _: &'a str) -> BoxFuture<'a, CloudAnswer> {
        Box::pin(std::future::ready(Err(CloudRefused::default())))
    }

    fn changes(&self) -> Queue<()> {
        Queue::sliding(1)
    }
}

/// What checks a phone's approval key as it is enrolled: Althar's app, a development build's only where this one is too, and
/// Google's list of the keys it no longer vouches for read as the rest of the network is. A harness's reads no network, and
/// its phones' chains end in its own root.
pub fn attestations(
    environment: &Environment,
    web: &Web,
    background: &Background,
    scope: &Scope,
) -> Verifier {
    let clock = background.clock().clone();
    if environment.agents.are_real() {
        let list = Revocations::new(from_google(web.clone()), background, scope.child());
        return Verifier::new(clock, environment.development, Some(list));
    }
    let verifier = Verifier::new(clock, false, None);
    match environment.agents.attestation_root() {
        Some(root) => verifier.pinning(root),
        None => verifier,
    }
}

/// Where phones reach this computer, as its environment names it.
pub fn phones_given(variable: impl Fn(&str) -> Option<OsString>) -> PhonesGiven {
    let text = |name: &str| variable(name).and_then(|value| value.into_string().ok());
    let port = text("ALTHAR_PHONE_PORT").and_then(|port| {
        let digits: String = (port.trim_start().chars())
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok().filter(|port| *port != 0)
    });
    PhonesGiven {
        host: text("ALTHAR_PHONE_HOST"),
        port,
    }
}

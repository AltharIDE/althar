//! The runtime as its devices reach it: every connection of a client's served one way, whichever way it came in, and the
//! listener phones come in by, with what of it the environment says.

use std::ffi::OsString;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use althar_kit::background::{Background, Listening, Scope};
use althar_protocol::approval::{Approval, Asking};
use althar_protocol::frames::{Incoming, Outgoing};
use althar_protocol::server::Admitted;
use althar_protocol::{Authority, Behind, Connection, Ended, Workspace, serve_frames};
use althar_rt_api::errors::client_refused;
use althar_rt_api::{Api, Services};
use althar_rt_place::cloud::CloudAccount;
use althar_rt_place::cloud::asking::{Method, NotDone};
use althar_rt_reach::approvals::attestation::Verifier;
use althar_rt_reach::approvals::attestation::revocations::{Revocations, from_google};
use althar_rt_reach::approvals::challenges::ApprovalChallenges;
use althar_rt_reach::door::{ServesApi, SocketIn, SocketOut};
use althar_rt_reach::identities::ClientIdentities;
use althar_rt_reach::local::{LocalIn, LocalOut, ServesLocal};
use althar_rt_reach::network::{Listens, NetworkListener, NetworkOptions, NotListening};
use althar_rt_reach::phones::{Phones, PhonesGiven, PhonesTls};
use althar_rt_reach::relay::here::{
    CloudAnswer, CloudRefused, Parts as RelayParts, RelayCloud, RelayHere,
};
use althar_rt_reach::relay::link::LinkError;
use althar_rt_reach::relay::reaches::RelayReaches;
use althar_rt_reach::relay::{RelayOptions, ServedRelay};
use althar_rt_workers::execution::Execution;
use althar_web::Web;
use althar_wire::generated::{ApiError, ClientIdentity};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::sync::Mutex;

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

    /// The API over the command line's own task's connection, in the program that hosts the runtime: the person's, as a window's
    /// is, and said to be there where an answer is kept.
    pub fn serve_command_line<I: Incoming, O: Outgoing>(
        &self,
        identity: ClientIdentity,
        incoming: I,
        outgoing: O,
    ) -> impl Future<Output = Ended> + use<I, O> {
        self.served((identity, true), incoming, outgoing, true)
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
        self.served((identity, false), incoming, outgoing, admin_listener)
    }

    fn served<I: Incoming, O: Outgoing>(
        &self,
        (identity, command_line): (ClientIdentity, bool),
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
            command_line,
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

impl ServesLocal for Serving {
    fn serve(
        &self,
        identity: ClientIdentity,
        incoming: LocalIn,
        outgoing: LocalOut,
        admin: bool,
    ) -> BoxFuture<'static, ()> {
        let served = Serving::serve(self, identity, incoming, outgoing, admin);
        Box::pin(async move {
            if let Ended::Broken(why) = served.await {
                tracing::warn!(why, "A connection on the private socket broke the protocol");
            }
        })
    }
}

/// The person's Althar account, as the relay asks the cloud through it for its key's registration and its pass
/// (`cloudOf`, apps/desktop/src/runtime/relay.ts).
pub struct Signed(pub CloudAccount);

impl Signed {
    async fn asked(
        &self,
        workspace_id: &str,
        what: &str,
        method: Method,
        body: Option<Value>,
    ) -> CloudAnswer {
        let path = format!("/me/computers/{workspace_id}/{what}");
        let answered = self.0.authorized(&path, method, body).await;
        answered.map_err(|NotDone { reason, status }| CloudRefused { reason, status })
    }
}

impl RelayCloud for Signed {
    fn who(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async {
            let person = self.0.account().await.person?;
            Some(person.id.unwrap_or(person.email))
        })
    }

    fn session(&self) -> BoxFuture<'_, u64> {
        Box::pin(std::future::ready(self.0.session()))
    }

    fn register_key<'a>(
        &'a self,
        workspace_id: &'a str,
        key: &'a str,
    ) -> BoxFuture<'a, CloudAnswer> {
        let body = json!({ "key": key });
        Box::pin(self.asked(workspace_id, "relay-key", Method::PUT, Some(body)))
    }

    fn pass<'a>(&'a self, workspace_id: &'a str) -> BoxFuture<'a, CloudAnswer> {
        Box::pin(self.asked(workspace_id, "relay-pass", Method::POST, None))
    }

    fn changes(&self) -> Listening<()> {
        self.0.changes()
    }
}

/// The listener and the relay a workspace's own service serves its devices by, as its operator set them up: closed before
/// its agents stop, so no device asks anything of it then.
pub struct OwnNetwork {
    on: Listens,
    scope: Scope,
    open: Mutex<(Option<NetworkListener>, Option<ServedRelay>)>,
}

impl OwnNetwork {
    pub fn new(on: Listens, scope: Scope) -> Self {
        Self {
            on,
            scope,
            open: Mutex::default(),
        }
    }

    pub async fn listen(&self, options: NetworkOptions) -> Result<(), NotListening> {
        let listener = NetworkListener::open(&self.on, &self.scope, options).await?;
        self.open.lock().await.0 = Some(listener);
        Ok(())
    }

    pub async fn relay(&self, options: RelayOptions) -> Result<(), LinkError> {
        let relay = ServedRelay::open(&self.on, &self.scope, options).await?;
        self.open.lock().await.1 = Some(relay);
        Ok(())
    }

    /// What was opened first closes last.
    pub async fn close(&self) {
        let (listener, relay) = std::mem::take(&mut *self.open.lock().await);
        if let Some(relay) = relay {
            relay.close().await;
        }
        if let Some(listener) = listener {
            listener.close().await;
        }
    }
}

/// What the person switches from a window of the app's: letting phones in, and reaching this computer from anywhere.
pub async fn switched(
    environment: &Environment,
    on: Listens,
    cloud: Arc<Signed>,
    (workers, reaches): (Execution, RelayReaches),
    scope: &Scope,
) -> (Arc<Phones>, RelayHere) {
    let given = environment.phones.clone();
    let clock = on.background.clock().clone();
    let tls = Arc::new(PhonesTls::new(&environment.profile, given, clock));
    let version = environment.app_version.clone();
    let relayed = RelayParts {
        profile: environment.profile.clone(),
        on: on.clone(),
        cloud,
        tls: tls.clone(),
        software: format!("Althar {version}"),
        workers: Some(Arc::new(workers)),
        reaches,
        over: Default::default(),
        scope: scope.child(),
    };
    let phones = Phones::begin(on, tls, version, scope.child()).await;
    let relay = RelayHere::begin(relayed).await;
    phones.beside(relay.clone());
    phones.keeps_its_certificate();
    (phones, relay)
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

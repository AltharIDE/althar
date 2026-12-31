//! Reach this computer from anywhere, as this computer keeps it (apps/desktop/src/runtime/relay.ts; Settings › Your account).
//! Signing in turns it on, unless the person turned it off. This computer makes its relay key once and keeps it, registers it
//! with the person's account, and links with the pass Althar Cloud signs for it. The relayed door serves the certificate
//! phones pinned pairing, so nothing changes for a phone but its route.
//!
//! What stands in its way is said, never only logged. None of it touches the workspace's own network.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::{Listening, Scope};
use althar_kit::errors::{ErrorCode, RelayRefusedWhy};
use althar_wire::generated::{RelayReachState, RelayStoppedWhy};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::door::TakesWorkers;
use super::link::{LinkEvent, Nodes};
use super::pass::RelayKey;
use super::reaches::{Problem, RelayControl, RelayReaches, Standing};
use super::{RelayOptions, ServedRelay};
use crate::network::Listens;
use crate::phones::{KeptTls, PhonesTls, on_disk, read_json};
use crate::{ReachError, refused};

/// Althar's own relay.
const DOMAIN: &str = "althar-relay.net";
const SETTING: &str = "relay.json";
const KEY: &str = "relay-key.json";
/// How long it waits before asking the cloud again after it couldn't reach it, at first and at most.
const RETRY_FIRST: Duration = Duration::from_secs(5);
const RETRY_MOST: Duration = Duration::from_secs(5 * 60);
/// Paused new keys clear over days: asked again each hour, not each few minutes.
const PAUSED_AGAIN: Duration = Duration::from_secs(60 * 60);

/// What the cloud refused a call for, none where it couldn't be reached; and the status it answered with, where it did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CloudRefused {
    pub reason: Option<String>,
    pub status: Option<u16>,
}

pub type CloudAnswer = Result<Value, CloudRefused>;

/// How this computer asks Althar Cloud for its relay pass, as the person signed in here.
pub trait RelayCloud: Send + Sync + 'static {
    /// Who is signed in here, by their account; none where no one is.
    fn who(&self) -> BoxFuture<'_, Option<String>>;
    /// Which session is kept here: moved by a new sign-in or a sign-out, never a renewal or an edit.
    fn session(&self) -> BoxFuture<'_, u64>;
    /// Registers this computer's relay key with the person's account, or replaces the one it had.
    fn register_key<'a>(
        &'a self,
        workspace_id: &'a str,
        key: &'a str,
    ) -> BoxFuture<'a, CloudAnswer>;
    /// A pass for this computer's current relay key, or its renewal.
    fn pass<'a>(&'a self, workspace_id: &'a str) -> BoxFuture<'a, CloudAnswer>;
    /// A word each time the account here changes, an edit to the person's profile too.
    fn changes(&self) -> Listening<()>;
}

/// What is kept of the relay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Kept {
    /// Whether the person wants it: unsaid, on, as signing in turns it on.
    on: Option<bool>,
    /// Whether it ever linked.
    linked: bool,
    /// The relay key the account has, once registered.
    registered: Option<String>,
}

impl Kept {
    fn read(kept: Option<Value>) -> Self {
        let kept = kept.unwrap_or_default();
        Self {
            on: kept["on"].as_bool(),
            linked: kept["linked"] == true,
            registered: kept["registered"].as_str().map(str::to_owned),
        }
    }

    fn text(&self) -> String {
        let mut kept = json!({});
        if let Some(on) = self.on {
            kept["on"] = on.into();
        }
        if self.linked {
            kept["linked"] = true.into();
        }
        if let Some(registered) = &self.registered {
            kept["registered"] = registered.as_str().into();
        }
        kept.to_string()
    }
}

/// What a refusal from the cloud means for the relay.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Meant {
    /// It can't be reached, fails, or asks to be asked less: asked again, whatever reason it gave.
    Retry,
    /// New keys are paused for everyone a while.
    Paused,
    /// Never linked, or the account lost its key.
    Register,
    /// The key is another computer's.
    Fresh,
    Stands(Standing),
}

fn stopped(problem: Problem) -> Standing {
    Standing {
        problem: Some(problem),
        ..Standing::of(RelayReachState::Stopped)
    }
}

fn signed_out(why: RelayStoppedWhy) -> Standing {
    Standing {
        why: Some(why),
        ..Standing::of(RelayReachState::SignedOut)
    }
}

fn meant(refused: &CloudRefused) -> Meant {
    if refused
        .status
        .is_some_and(|status| status == 429 || status >= 500)
    {
        return Meant::Retry;
    }
    let Some(reason) = refused.reason.as_deref() else {
        return Meant::Retry;
    };
    let failed = reason
        .strip_prefix("status_5")
        .is_some_and(|rest| rest.len() == 2 && rest.bytes().all(|byte| byte.is_ascii_digit()));
    match reason {
        "unreachable" | "status_429" => Meant::Retry,
        _ if failed => Meant::Retry,
        "key_changes_paused" => Meant::Paused,
        "no_relay_key" => Meant::Register,
        "key_used" => Meant::Fresh,
        "unauthenticated" | "signed_out" | "status_401" => {
            Meant::Stands(signed_out(RelayStoppedWhy::Lapsed))
        }
        "home_removed" | "unknown_actor" => Meant::Stands(signed_out(RelayStoppedWhy::Removed)),
        "too_many_computers" => Meant::Stands(stopped(Problem::TooManyComputers)),
        "too_many_key_changes" => Meant::Stands(stopped(Problem::TooManyKeys)),
        "not_found" => Meant::Stands(stopped(Problem::AnotherAccount)),
        _ => Meant::Stands(stopped(Problem::Refused)),
    }
}

/// How a link's event leaves the relay standing, where it changes it.
fn standing_on(event: &LinkEvent) -> Option<Standing> {
    Some(match event {
        LinkEvent::Linked { .. } | LinkEvent::Renewed { .. } => Standing::of(RelayReachState::On),
        LinkEvent::Lost { .. } | LinkEvent::Draining { .. } => {
            Standing::of(RelayReachState::Connecting)
        }
        LinkEvent::Unreachable => Standing {
            problem: Some(Problem::RelayUnreached),
            ..Standing::of(RelayReachState::Connecting)
        },
        LinkEvent::Displaced { .. } => Standing::of(RelayReachState::Copied),
        _ => return None,
    })
}

fn relay_refused(why: RelayRefusedWhy) -> ReachError {
    refused("RelayRefused", ErrorCode::RelayRefused { why })
}

/// What getting a pass came to.
enum Got {
    Pass(Value, Arc<RelayKey>),
    Not(Meant),
}

/// The relay as it is served, and the certificate its door serves.
struct Serving {
    relay: ServedRelay,
    certificate: String,
    /// What it runs in, for as long as it is served.
    _within: Scope,
}

#[derive(Default)]
struct Running {
    /// The link and whatever it runs, while the relay is up: closed as it is turned off, signed out of or given a new key.
    attempt: Option<Scope>,
    signed_as: Option<String>,
    signed_on: u64,
    ended: bool,
}

struct Shared {
    profile: PathBuf,
    on: Listens,
    cloud: Arc<dyn RelayCloud>,
    tls: Arc<PhonesTls>,
    software: String,
    workers: Option<Arc<dyn TakesWorkers>>,
    reaches: RelayReaches,
    over: Over,
    scope: Scope,
    kept: Mutex<Kept>,
    standing: Mutex<Standing>,
    running: tokio::sync::Mutex<Running>,
    /// Which attempt is the one now: what an earlier one hears late changes nothing.
    attempts: AtomicU64,
    serving: tokio::sync::Mutex<Option<Serving>>,
}

/// What runs the relay on this computer. Cloning it shares it.
#[derive(Clone)]
pub struct RelayHere(Arc<Shared>);

/// The relay it links with: Althar's own, unless a test says.
#[derive(Clone)]
pub struct Over {
    pub domain: String,
    pub nodes: Option<Nodes>,
    pub authority: Option<rustls::RootCertStore>,
}

impl Default for Over {
    fn default() -> Self {
        Self {
            domain: DOMAIN.to_owned(),
            nodes: None,
            authority: None,
        }
    }
}

/// What it stands on.
pub struct Parts {
    pub profile: PathBuf,
    pub on: Listens,
    pub cloud: Arc<dyn RelayCloud>,
    pub tls: Arc<PhonesTls>,
    pub software: String,
    pub workers: Option<Arc<dyn TakesWorkers>>,
    pub reaches: RelayReaches,
    pub over: Over,
    pub scope: Scope,
}

impl RelayControl for RelayHere {
    fn set(&self, on: bool) -> BoxFuture<'_, Result<(), ReachError>> {
        Box::pin(async move {
            let kept = Kept {
                on: Some(on),
                ..self.kept().clone()
            };
            self.write(&kept).await?;
            self.kept().on = Some(on);
            self.run(false).await;
            Ok(())
        })
    }

    fn new_key(&self) -> BoxFuture<'_, Result<(), ReachError>> {
        Box::pin(async move {
            self.run(true).await;
            Ok(())
        })
    }
}

impl RelayHere {
    /// Lets a window switch it, and runs it while it is wanted and someone is signed in here.
    pub async fn begin(parts: Parts) -> Self {
        let kept = Kept::read(read_json(parts.profile.join(SETTING)).await);
        let changes = parts.cloud.changes();
        let here = Self(Arc::new(Shared {
            profile: parts.profile,
            on: parts.on,
            cloud: parts.cloud,
            tls: parts.tls,
            software: parts.software,
            workers: parts.workers,
            reaches: parts.reaches,
            over: parts.over,
            scope: parts.scope,
            kept: Mutex::new(kept),
            standing: Mutex::new(Standing::off()),
            running: tokio::sync::Mutex::default(),
            attempts: AtomicU64::new(0),
            serving: tokio::sync::Mutex::default(),
        }));
        here.0.reaches.switchable(Arc::new(here.clone()));
        here.run(false).await;
        let hears = here.clone();
        let background = &here.0.on.background;
        background.run("Relay.account", &here.0.scope, |looping| async move {
            while looping.take(&changes).await.is_ok() {
                looping.round(hears.account_changed()).await;
            }
        });
        here
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        // Each change of it is whole before the lock is let go of.
        self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn write(&self, kept: &Kept) -> Result<(), ReachError> {
        let written = keep(self.0.profile.join(SETTING), kept.text()).await;
        written.map_err(|()| relay_refused(RelayRefusedWhy::Unsaved))
    }

    /// Keeps a change of what is known: where it can't be, it goes on without.
    async fn remember(&self, change: impl FnOnce(&mut Kept)) {
        let kept = {
            let mut kept = self.kept();
            change(&mut kept);
            kept.clone()
        };
        if self.write(&kept).await.is_err() {
            tracing::warn!("The relay’s setting could not be kept");
        }
    }

    fn stand(&self, standing: Standing) {
        let mut stands = self
            .0
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        stands.clone_from(&standing);
        self.0.reaches.stands(standing);
    }

    /// Stands so, unless another attempt has taken this one's place.
    fn stand_in(&self, attempt: u64, standing: Standing) {
        if self.0.attempts.load(Ordering::Acquire) == attempt {
            self.stand(standing);
        }
    }

    /// Signing in turns it on, where wanted; signing out stops it; another account takes it over. An edit to the person's
    /// profile is none of those: the link, and whoever comes through it, stay. Stood signed out by the cloud, or refused, a new
    /// sign-in as the same person is what mends it.
    async fn account_changed(&self) {
        let who = self.0.cloud.who().await;
        let session = self.0.cloud.session().await;
        {
            let mut running = self.0.running.lock().await;
            let mendable = {
                let stands = self
                    .0
                    .standing
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                stands.on
                    && matches!(
                        stands.state,
                        RelayReachState::SignedOut | RelayReachState::Stopped
                    )
            };
            let again = who.is_some() && session != running.signed_on && mendable;
            if who == running.signed_as && !again {
                running.signed_on = session;
                return;
            }
        }
        self.run(false).await;
    }

    /// Closes what is up: nothing it hears late counts from here on.
    async fn close(&self, running: &mut Running) {
        self.0.attempts.fetch_add(1, Ordering::AcqRel);
        if let Some(attempt) = running.attempt.take() {
            attempt.close().await;
        }
        if let Some(serving) = self.0.serving.lock().await.take() {
            serving.relay.close().await;
        }
    }

    /// As it should stand now: off, signed out, or linking, with a new key where `fresh`.
    async fn run(&self, fresh: bool) {
        let mut running = self.0.running.lock().await;
        self.close(&mut running).await;
        if running.ended {
            return;
        }
        running.signed_as = self.0.cloud.who().await;
        running.signed_on = self.0.cloud.session().await;
        let kept = self.kept().clone();
        if kept.on == Some(false) {
            return self.stand(Standing::off());
        }
        if running.signed_as.is_none() {
            return self.stand(if kept.linked {
                signed_out(RelayStoppedWhy::Lapsed)
            } else {
                Standing::of(RelayReachState::SignedOut)
            });
        }
        let scope = self.0.scope.child();
        let attempt = self.0.attempts.load(Ordering::Acquire);
        self.stand(Standing::of(RelayReachState::Connecting));
        let (here, within) = (self.clone(), scope.child());
        self.0
            .on
            .background
            .run("Relay.link", &scope, |_| async move {
                if let Err(standing) = here.link(attempt, fresh, within).await {
                    here.stand_in(attempt, standing);
                }
            });
        running.attempt = Some(scope);
    }

    /// Gets a pass and links, trying again while the cloud can't be reached; how it stands, where it doesn't link.
    async fn link(&self, attempt: u64, fresh: bool, scope: Scope) -> Result<(), Standing> {
        let made = self.key(fresh).await?;
        if fresh {
            self.remember(|kept| kept.registered = None).await;
        }
        let mut wait = RETRY_FIRST;
        let (pass, key) = loop {
            let (problem, waits) = match self.pass_for(made.clone()).await? {
                Got::Pass(pass, key) => break (pass, key),
                Got::Not(Meant::Stands(standing)) => return Err(standing),
                Got::Not(Meant::Paused) => (Problem::KeysPaused, PAUSED_AGAIN),
                Got::Not(_) => (Problem::CloudUnreached, wait),
            };
            let connecting = Standing {
                problem: Some(problem),
                ..Standing::of(RelayReachState::Connecting)
            };
            self.stand_in(attempt, connecting);
            self.0.on.clock.sleep(waits).await;
            wait = (wait * 2).min(RETRY_MOST);
        };
        let tls = self.0.tls.here().await;
        let tls = tls.map_err(|_| stopped(Problem::Certificate))?;
        let Over {
            domain,
            nodes,
            authority,
        } = self.0.over.clone();
        let options = RelayOptions {
            served: tls.served(),
            domain,
            key,
            pass,
            software: self.0.software.clone(),
            renews: Some(self.renewals(attempt)),
            reports: self.reports(attempt),
            workers: self.0.workers.clone(),
            nodes,
            authority,
        };
        let relay = ServedRelay::open(&self.0.on, &scope, options).await;
        let relay = relay.map_err(|error| stopped(Problem::Said(error.to_string())))?;
        *self.0.serving.lock().await = Some(Serving {
            relay,
            certificate: tls.own.certificate,
            _within: scope,
        });
        Ok(())
    }

    /// This computer's relay key: made once and kept, or made anew where `fresh`.
    async fn key(&self, fresh: bool) -> Result<Arc<RelayKey>, Standing> {
        let path = self.0.profile.join(KEY);
        if !fresh && let Some(kept) = read_json(path.clone()).await {
            let seed = kept["seed"]
                .as_str()
                .and_then(|seed| URL_SAFE_NO_PAD.decode(seed).ok());
            if let Some(key) = seed.and_then(|seed| RelayKey::of(&seed)) {
                return Ok(Arc::new(key));
            }
        }
        let unkept = || stopped(Problem::Key);
        let mut seed = [0_u8; 32];
        getrandom::fill(&mut seed).map_err(|_| unkept())?;
        let key = RelayKey::of(&seed).ok_or_else(unkept)?;
        let kept = json!({ "seed": URL_SAFE_NO_PAD.encode(seed) });
        let written = keep(path, kept.to_string()).await;
        written.map_err(|()| unkept())?;
        Ok(Arc::new(key))
    }

    /// Registers the key with the account, a fresh one once where the cloud says it is another computer's.
    async fn register(
        &self,
        mut key: Arc<RelayKey>,
    ) -> Result<Result<Arc<RelayKey>, Meant>, Standing> {
        let workspace_id = &self.0.on.identities.instance().workspace_id;
        for first in [true, false] {
            let answer = self
                .0
                .cloud
                .register_key(workspace_id, key.public_key())
                .await;
            let Err(refused) = answer else {
                let registered = key.public_key().to_owned();
                self.remember(|kept| kept.registered = Some(registered))
                    .await;
                return Ok(Ok(key));
            };
            match meant(&refused) {
                Meant::Fresh if first => key = self.key(true).await?,
                Meant::Fresh | Meant::Register => break,
                other => return Ok(Err(other)),
            }
        }
        Ok(Err(Meant::Stands(stopped(Problem::Refused))))
    }

    /// The pass from the cloud, and the key it is for: registered first where the account doesn't have it yet, again where it
    /// lost it, and a fresh one where the cloud says this one is another computer's. Each once.
    async fn pass_for(&self, mut key: Arc<RelayKey>) -> Result<Got, Standing> {
        let workspace_id = &self.0.on.identities.instance().workspace_id;
        let registered = self.kept().registered.as_deref() == Some(key.public_key());
        if !registered {
            match self.register(key).await? {
                Ok(registered) => key = registered,
                Err(meant) => return Ok(Got::Not(meant)),
            }
        }
        for first in [true, false] {
            let refused = match self.0.cloud.pass(workspace_id).await {
                Ok(pass) => return Ok(Got::Pass(pass, key)),
                Err(refused) => refused,
            };
            let meant = meant(&refused);
            match meant {
                Meant::Register | Meant::Fresh if first => {
                    if meant == Meant::Fresh {
                        key = self.key(true).await?;
                    }
                    self.remember(|kept| kept.registered = None).await;
                    match self.register(key).await? {
                        Ok(registered) => key = registered,
                        Err(meant) => return Ok(Got::Not(meant)),
                    }
                }
                Meant::Register | Meant::Fresh => break,
                other => return Ok(Got::Not(other)),
            }
        }
        Ok(Got::Not(Meant::Stands(stopped(Problem::Refused))))
    }

    /// Each renewal the link asks for, from the cloud; where it is refused, the relay stands as that says.
    fn renewals(&self, attempt: u64) -> super::Renews {
        let here = self.clone();
        Arc::new(move || {
            let here = here.clone();
            Box::pin(async move {
                let workspace_id = &here.0.on.identities.instance().workspace_id;
                match here.0.cloud.pass(workspace_id).await {
                    Ok(pass) => Some(pass),
                    Err(refused) => {
                        if let Meant::Stands(standing) = meant(&refused) {
                            here.stand_in(attempt, standing);
                        }
                        tracing::warn!(
                            "This workspace’s relay pass couldn’t be renewed; it keeps the one it has"
                        );
                        None
                    }
                }
            })
        })
    }

    fn reports(&self, attempt: u64) -> super::link::Reports {
        let here = self.clone();
        Arc::new(move |event| {
            let here = here.clone();
            Box::pin(async move {
                tracing::info!(event = kind(&event), "Relay");
                let Some(standing) = standing_on(&event) else {
                    return;
                };
                let on = standing.state == RelayReachState::On;
                if on && !here.kept().linked {
                    here.remember(|kept| kept.linked = true).await;
                }
                let copied = standing.state == RelayReachState::Copied;
                here.stand_in(attempt, standing);
                if copied {
                    // Another computer holds this key: linking again would only displace it back and forth. It waits for a new
                    // key. Closed from outside what it closes.
                    let closes = here.clone();
                    let closing = async move {
                        let mut running = closes.0.running.lock().await;
                        if closes.0.attempts.load(Ordering::Acquire) == attempt {
                            closes.close(&mut running).await;
                        }
                    };
                    let background = &here.0.on.background;
                    background.fork("Relay.close", &here.0.scope, closing);
                }
            })
        })
    }

    /// Serves phones the relay brings the certificate made again. One it missed, or failed to take, it takes as this is asked
    /// next.
    pub async fn serves(&self, current: &KeptTls) {
        let mut serving = self.0.serving.lock().await;
        let Some(serving) = serving
            .as_mut()
            .filter(|serving| serving.certificate != current.own.certificate)
        else {
            return;
        };
        match serving.relay.use_certificate(&current.served()) {
            Ok(()) => serving.certificate.clone_from(&current.own.certificate),
            Err(error) => {
                tracing::warn!(%error, "The relay is not served the certificate made again");
            }
        }
    }

    /// Closes it as the runtime ends, what is wanted kept as it is.
    pub async fn end(&self) {
        let mut running = self.0.running.lock().await;
        running.ended = true;
        self.close(&mut running).await;
    }
}

/// An event by its name, for the log.
fn kind(event: &LinkEvent) -> &'static str {
    match event {
        LinkEvent::Linked { .. } => "linked",
        LinkEvent::Lost { .. } => "lost",
        LinkEvent::Unreachable => "unreachable",
        LinkEvent::Refused { .. } => "refused",
        LinkEvent::Expiring { .. } => "expiring",
        LinkEvent::Draining { .. } => "draining",
        LinkEvent::Displaced { .. } => "displaced",
        LinkEvent::NeedsPass { .. } => "needs-pass",
        LinkEvent::Waiting { .. } => "waiting",
        LinkEvent::Renewed { .. } => "renewed",
    }
}

async fn keep(path: impl AsRef<Path>, text: String) -> Result<(), ()> {
    let path = path.as_ref().to_owned();
    let written = on_disk(move || althar_kit::files::write_private(&path, text.as_bytes())).await;
    match written {
        Some(Ok(())) => Ok(()),
        Some(Err(error)) => {
            tracing::warn!(%error, "What is kept for the relay couldn't be written");
            Err(())
        }
        None => Err(()),
    }
}

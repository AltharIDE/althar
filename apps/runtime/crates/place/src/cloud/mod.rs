//! This computer's Althar account, in Althar Cloud (packages/runtime/src/connections/cloudAccount.ts). The app leads: it asks
//! the cloud for a short code on this computer's device key, shows it, and opens the code's page in the person's browser, where
//! they sign in and only confirm the same code; the app polls until they have, each poll signed by the key, and is given a
//! session bound to it (RFC 8628's device grant, signed). Nothing of a project is sent, and no account is needed.
//!
//! The device key never leaves this computer: its private half is a secret, as the session's tokens are, and who is signed in is
//! kept beside them, so the window reads the account at once, with no call to the cloud. One sign-in at a time: starting another
//! stops the one before.
//!
//! Each call is made with the session's access token, which lasts ten minutes: one about to end is renewed first by its refresh
//! token, signed by the device key, and the refresh token the cloud gives back is kept in its place. A refresh token works once,
//! so renewing is one at a time. While signed in, who they are is read again every quarter of an hour and as the runtime starts,
//! which finds out when the sign-in ended elsewhere or ran out: this computer is then signed out, says why, and keeps who it was,
//! until the person signs in again or signs out themselves.
//!
//! A call is bound to the session it was made on: a sign-in that replaced it meanwhile is never renewed, signed out or written to
//! on its behalf, and what can't be taken back is done only for the account the person asked it of. Signing out forgets the
//! session here first, reached or not, and then ends it there.
//!
//! All of it is behind a feature flag ([`Accounts`]), off until accounts ship. Off, nothing here reaches the cloud or touches
//! what is kept, so turning it on again finds it as it was.

mod account;
pub mod asking;
mod key;
mod said;
mod session;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_agents::sign_in::OpenPage;
use althar_kit::background::{Background, First, Listeners, Listening, Scope, Work};
use althar_kit::errors::CloudRefusedWhy as Why;
use althar_rt_store::live::{Live, LiveEvent};
use althar_web::Secret;
use althar_wire::generated::CloudSignInState;

use self::asking::{Answer, Asks, Body, NotDone, Sent, answer_of};
use self::key::DeviceKey;
use self::said::{Ended, EndedWhy, Me, Session, read_kept};
use crate::secrets::{Secrets, SecretsUnavailable};

/// Where the account is, unless the host says otherwise.
const CLOUD_ORIGIN: &str = "https://althar.ai";
const DEVICE_KEY: &str = "cloud-device-key";
const SESSION: &str = "cloud-session";
/// Signed out without choosing to: why, and who it was.
const ENDED: &str = "cloud-ended";
/// How often who is signed in is read again while signed in.
const REFRESH: Duration = Duration::from_secs(15 * 60);

/// Why the cloud didn't do what was asked of the person's account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudRefusal {
    pub why: Why,
    /// The handle that was taken, as the cloud reads it: trimmed and in lowercase.
    pub handle: Option<String>,
}

impl From<Why> for CloudRefusal {
    fn from(why: Why) -> Self {
        Self { why, handle: None }
    }
}

type Done<T> = Result<T, CloudRefusal>;

/// Whether the person's Althar account is on, as the app's feature flag says: off, nothing reaches the cloud, nor the relay,
/// which is behind it. Cloning it shares it.
#[derive(Clone, Debug, Default)]
pub struct Accounts(Arc<AtomicBool>);

impl Accounts {
    /// Whether they are on now.
    pub fn are_on(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    /// Turns them on or off, before there is an account to say it to ([`CloudAccount::turn`]): whether that changed.
    pub fn turn(&self, on: bool) -> bool {
        self.0.swap(on, Ordering::AcqRel) != on
    }
}

/// What the account stands on.
pub struct Parts {
    pub accounts: Accounts,
    pub asks: Asks,
    /// Where the cloud is, where the host says it: `https://althar.ai` otherwise.
    pub origin: Option<String>,
    /// This computer's name, as the person's places name it.
    pub device_name: String,
    pub secrets: Arc<dyn Secrets>,
    pub live: Live,
    /// Opens a page in the person's browser, where it can.
    pub open_page: Option<OpenPage>,
    pub background: Background,
    pub scope: Scope,
}

/// The account. Cloning it shares it.
#[derive(Clone)]
pub struct CloudAccount(Arc<Shared>);

struct Shared {
    parts: Parts,
    origin: String,
    standing: Mutex<Standing>,
    changed: Listeners<()>,
    /// The session is renewed one at a time, across the cloud's answer: a refresh token used twice ends the session.
    renewing: tokio::sync::Mutex<()>,
    /// What is kept is read and written one at a time, never across a call to the cloud, so signing out never waits on one.
    keeping: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct Standing {
    /// Which session is kept: one more each time a sign-in keeps one, or it is forgotten. Moved while `keeping` is held.
    era: u64,
    /// How often who is signed in was written: a read of them begun before a write is older than it, and isn't kept.
    changes: u64,
    /// The person's picture, by its id at the cloud, as a `data:` URL: the current one only.
    picture: Option<(String, String)>,
    /// How many sign-ins were begun.
    made: u64,
    flows: BTreeMap<String, Flow>,
}

struct Flow {
    state: CloudSignInState,
    work: Option<Work<()>>,
}

/// A session as a call holds it: as kept, and which one it is, each sign-in keeping a new one.
#[derive(Clone)]
struct Held {
    session: Session,
    era: u64,
}

impl CloudAccount {
    /// The account as it is kept, read again from the cloud now and every quarter of an hour while anyone is signed in.
    pub fn begin(parts: Parts) -> Self {
        let origin = parts.origin.as_deref().unwrap_or(CLOUD_ORIGIN);
        let own = Self(Arc::new(Shared {
            origin: origin.trim_end_matches('/').to_owned(),
            standing: Mutex::default(),
            changed: Listeners::new(),
            renewing: Default::default(),
            keeping: Default::default(),
            parts,
        }));
        let (
            Parts {
                background, scope, ..
            },
            reads,
        ) = (&own.0.parts, own.clone());
        background.every(
            "CloudAccount.refresh",
            scope,
            REFRESH,
            First::Now,
            move || {
                let own = reads.clone();
                async move { own.refresh().await }
            },
        );
        own
    }

    fn standing(&self) -> MutexGuard<'_, Standing> {
        // Each change of it is whole before the lock is let go of.
        self.0
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> i64 {
        self.0.parts.background.clock().now_millis()
    }

    /// Whether accounts are on: off, nothing here reaches the cloud.
    pub fn is_on(&self) -> bool {
        self.0.parts.accounts.are_on()
    }

    /// Turns accounts on or off, as the host's flag says, and tells the window and the relay as a change of the account. Off, a
    /// sign-in under way stops before it keeps anything, and what is kept stays; on, who is signed in is read again at once.
    pub fn turn(&self, on: bool) {
        if !self.0.parts.accounts.turn(on) {
            return;
        }
        if !on {
            let left = std::mem::take(&mut self.standing().flows);
            for work in left.into_values().filter_map(|flow| flow.work) {
                work.interrupt();
            }
        }
        self.tell();
        if on {
            let own = self.clone();
            let Parts {
                background, scope, ..
            } = &self.0.parts;
            background.fork(
                "CloudAccount.woken",
                scope,
                async move { own.refresh().await },
            );
        }
    }

    /// Once each time the account changed: signed in, signed out, ended elsewhere, or who it is changed. Nothing of the account
    /// is in it.
    pub fn changes(&self) -> Listening<()> {
        self.0.changed.listen()
    }

    /// Which session is kept here, as a number that moves each time a sign-in keeps one, or it is forgotten: not as its tokens
    /// are renewed, nor by an edit to who it is.
    pub fn session(&self) -> u64 {
        self.standing().era
    }

    /// The window hears the account changed, and reads it again: nothing of it goes on the feed, which every client hears.
    fn tell(&self) {
        self.0.parts.live.tell(LiveEvent::CloudAccount);
        self.0.changed.tell(());
    }

    /// A call to the cloud's API: none while accounts are off, checked as it would go, so work begun before they were turned off
    /// reaches nothing after.
    async fn ask(&self, path: &str, call: Call, token: Option<&str>) -> Answer {
        if !self.is_on() {
            return Err(NotDone::default());
        }
        let sent = Sent {
            method: call.method,
            url: format!("{}/api{path}", self.0.origin),
            accepts: "application/json",
            body: call.body,
            token: token.map(Secret::new),
        };
        answer_of((self.0.parts.asks)(sent).await)
    }

    /// This computer's device key; none where there is none, or it can't be read.
    async fn kept_key(&self) -> Option<DeviceKey> {
        let kept = self.0.parts.secrets.get(DEVICE_KEY).await;
        DeviceKey::read(kept.ok()??.told())
    }

    async fn kept(&self) -> Option<Session> {
        let kept = self.0.parts.secrets.get(SESSION).await;
        read_kept(kept.ok()??.told())
    }

    async fn kept_ended(&self) -> Option<Ended> {
        let kept = self.0.parts.secrets.get(ENDED).await;
        read_kept(kept.ok()??.told())
    }

    async fn keep<T: serde::Serialize>(
        &self,
        name: &str,
        what: &T,
    ) -> Result<(), SecretsUnavailable> {
        // Texts, numbers and flags: it always writes.
        let written = serde_json::to_string(what).unwrap_or_default();
        self.0.parts.secrets.set(name, Secret::new(written)).await
    }

    async fn forget(&self, name: &str) -> Result<(), SecretsUnavailable> {
        self.0.parts.secrets.remove(name).await
    }

    /// Signed out without choosing to: the session and the device key forgotten (the cloud may have removed this computer, whose
    /// key then signs in nothing), who it was kept, and the window told. While `keeping` is held. Not while accounts are off: what
    /// is kept stays as it was, and turning them on finds out again.
    async fn end_here(&self, why: EndedWhy, person: Me) {
        if !self.is_on() {
            return;
        }
        let at = althar_kit::clock::iso_of_millis(self.now());
        self.moved();
        let ended = Ended {
            why,
            person,
            at,
            aside: false,
        };
        let forgotten = async {
            self.keep(ENDED, &ended).await?;
            self.forget(SESSION).await?;
            self.forget(DEVICE_KEY).await
        };
        // One that couldn't be is found out again as the session is next used.
        drop(forgotten.await);
        if self.is_on() {
            self.tell();
        }
    }

    /// Another session is kept, or none, from here on.
    fn moved(&self) {
        let mut standing = self.standing();
        standing.era += 1;
        standing.changes += 1;
    }
}

/// A call to the cloud: its method, and what it carries.
#[derive(Clone)]
struct Call {
    method: reqwest::Method,
    body: Body,
}

impl Call {
    fn of(method: reqwest::Method) -> Self {
        Self {
            method,
            body: Body::None,
        }
    }

    fn json(method: reqwest::Method, body: serde_json::Value) -> Self {
        Self {
            method,
            body: Body::Json(body),
        }
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "a test's own callers")]
mod tests;

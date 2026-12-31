//! Pairing a device with the workspace (`DevicePairings`, packages/runtime/src/api/clients/devicePairings.ts): a code, a
//! bearer for five minutes, that one device uses once, by a key of its own which it proves it has. Only a code's hash is
//! kept here, and none outlives the runtime; the devices they paired do.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::clock::SharedClock;
use althar_kit::errors::{DeviceRefusedWhy, ErrorCode, ForbiddenWhy, PairingRefusedWhy};
use althar_kit::js;
use althar_wire::API_VERSION;
use althar_wire::generated::{
    IssueDevicePairingSuccess, PairingCodeMade, PairingStatus, PairingStatusExpired,
    PairingStatusPaired, PairingStatusWaiting, PhoneAccess, RegisteredClient, RegisteredClientRole,
};
use futures_util::future::BoxFuture;
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use crate::encoded::{base64url, exactly, hex, is_hex, is_id, unguessable};
use crate::identities::{ClientIdentities, Registration, signed};
use crate::{ReachError, refused};

const LIFETIME: i64 = 5 * 60_000;
const MAX_INVITATIONS: usize = 32;
/// How long past a code's five minutes the workspace still says which device used it.
const FOLLOW_UP: i64 = 10 * 60_000;
/// Where a pairing link points: a page that opens Althar on the phone.
const PAIRING_PAGE: &str = "https://althar.ai/pair";

fn pairing(reason: &'static str, why: PairingRefusedWhy) -> ReachError {
    refused(reason, ErrorCode::PairingRefused { why })
}

/// A code that won't do, whatever of it is wrong.
fn no_such_code() -> ReachError {
    pairing("PairingRefused", PairingRefusedWhy::Code)
}

fn unreachable_yet() -> ReachError {
    pairing("PhonesCantReach", PairingRefusedWhy::Unreachable)
}

/// The workspace lets no window do this: who reaches it is set on its computer.
pub(crate) fn set_on_the_host() -> ReachError {
    let why = ForbiddenWhy::Network;
    refused("Forbidden", ErrorCode::Forbidden { why })
}

/// What a device sends to pair (`PairingRegistration`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    pub workspace_id: String,
    pub token: String,
    pub name: String,
    pub public_key: String,
    pub signature: String,
}

impl Claim {
    /// Reads one as a device sends it; none where it isn't one, or says any of it another way than the one there is.
    pub fn read(sent: &Value) -> Option<Self> {
        let text = |name: &str| sent[name].as_str().map(str::to_owned);
        let named = |name: &String| {
            (1..=120).contains(&js::length(name))
                && js::trim(name) == name
                && !name.chars().any(|one| one < ' ' || one == '\u{7f}')
        };
        Some(Self {
            workspace_id: text("homeId").filter(|id| is_id(id, "home"))?,
            token: text("token").filter(|token| exactly::<32>(token).is_some())?,
            name: text("name").filter(named)?,
            public_key: text("publicKey").filter(|key| exactly::<32>(key).is_some())?,
            signature: text("signature").filter(|said| exactly::<64>(said).is_some())?,
        })
    }

    /// The text its device signs (`pairingRegistrationMessage`).
    pub fn message(&self) -> String {
        json!([
            "althar.device.pairing",
            1,
            self.workspace_id,
            self.token,
            self.name,
            self.public_key,
        ])
        .to_string()
    }
}

/// Where phones reach the workspace, once its HTTPS listener is up: what a pairing code carries beside its token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneReach {
    pub origin: String,
    pub trust: Trust,
}

/// How a pairing code has clients trust what the workspace serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trust {
    /// SHA-256 of its key, in hexadecimal.
    pub key_pin: String,
    /// The certificate it serves, DER.
    pub certificate: Vec<u8>,
    /// The certificate of the workspace's own authority that signed it, DER, where one did.
    pub authority: Option<Vec<u8>>,
}

/// Turns this computer's listener for phones on or off, where the workspace can. The listener says where it answers itself.
pub type PhoneSwitch =
    Arc<dyn Fn(bool) -> BoxFuture<'static, Result<(), ReachError>> + Send + Sync>;

/// Hears the workspace's names at the relay as they change.
pub type HearsRelays = Arc<dyn Fn(&[String]) + Send + Sync>;

/// A code not used yet, or used within its five minutes.
struct Pending {
    expires_at: i64,
    /// The key that claimed it: no other can.
    public_key: Option<String>,
    /// The device it paired, once it did.
    device_id: Option<String>,
}

#[derive(Default)]
struct Kept {
    /// By a code's hash.
    invitations: HashMap<String, Pending>,
    /// The devices that used one, kept past its five minutes, so a window still asking hears it paired.
    used: HashMap<String, (String, i64)>,
    reach: Option<PhoneReach>,
    relays: Vec<String>,
    /// What turns phones in and out, and whether they are let in.
    switch: Option<(PhoneSwitch, bool)>,
}

struct Shared {
    identities: ClientIdentities,
    clock: SharedClock,
    kept: Mutex<Kept>,
    /// One claim or switch at a time.
    one: tokio::sync::Mutex<()>,
    hears_relays: Option<HearsRelays>,
}

/// The codes that pair a device. Cloning it shares it.
#[derive(Clone)]
pub struct DevicePairings(Arc<Shared>);

impl DevicePairings {
    pub fn new(
        identities: ClientIdentities,
        clock: SharedClock,
        hears_relays: Option<HearsRelays>,
    ) -> Self {
        Self(Arc::new(Shared {
            identities,
            clock,
            kept: Mutex::default(),
            one: tokio::sync::Mutex::default(),
            hears_relays,
        }))
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        // Each change of it is whole before the lock is let go of.
        self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn workspace_id(&self) -> &str {
        &self.0.identities.instance().workspace_id
    }

    /// Takes a code by its hash, for five minutes; one taken already goes on as it is.
    pub fn issue(&self, token_hash: &str) -> Result<IssueDevicePairingSuccess, ReachError> {
        if !is_hex(token_hash, 64) {
            return Err(no_such_code());
        }
        let now = self.0.clock.now_millis();
        let mut kept = self.kept();
        kept.invitations
            .retain(|_, pending| pending.expires_at > now);
        let made = |expires_at| IssueDevicePairingSuccess {
            home_id: self.workspace_id().to_owned(),
            expires_at,
            extra: Default::default(),
        };
        if let Some(pending) = kept.invitations.get(token_hash) {
            return Ok(made(pending.expires_at));
        }
        if kept.invitations.len() >= MAX_INVITATIONS {
            return Err(pairing("PairingLimit", PairingRefusedWhy::TooMany));
        }
        let expires_at = now + LIFETIME;
        let pending = Pending {
            expires_at,
            public_key: None,
            device_id: None,
        };
        kept.invitations.insert(token_hash.to_owned(), pending);
        Ok(made(expires_at))
    }

    /// Whether a claim's code is there for its key, now.
    fn claimable(&self, hash: &str, claim: &Claim) -> bool {
        let now = self.0.clock.now_millis();
        self.kept().invitations.get(hash).is_some_and(|pending| {
            let its = pending.public_key.as_ref();
            pending.expires_at > now && its.is_none_or(|key| *key == claim.public_key)
        })
    }

    /// Pairs the device that sent a claim, as a connection of the person's.
    pub async fn complete(&self, claim: Claim) -> Result<RegisteredClient, ReachError> {
        let _one = self.0.one.lock().await;
        if claim.workspace_id != self.workspace_id() {
            return Err(no_such_code());
        }
        let hash = hex(digest(&SHA256, claim.token.as_bytes()).as_ref());
        if !self.claimable(&hash, &claim)
            || !signed(&claim.public_key, &claim.message(), &claim.signature)
        {
            return Err(no_such_code());
        }
        // Its own from before anything is written: the same key may ask again where the answer was lost, and no other may use the
        // code, a write cut short included.
        match self.kept().invitations.get_mut(&hash) {
            Some(pending) => pending.public_key = Some(claim.public_key.clone()),
            None => return Err(no_such_code()),
        }
        let given = Registration {
            name: claim.name,
            public_key: claim.public_key,
            role: RegisteredClientRole::Socket,
        };
        let device = self.0.identities.register(&given).await?;
        let now = self.0.clock.now_millis();
        let mut kept = self.kept();
        if let Some(pending) = kept.invitations.get_mut(&hash) {
            pending.device_id = Some(device.device_id.clone());
        }
        kept.used.retain(|_, (_, until)| *until > now);
        let until = now + LIFETIME + FOLLOW_UP;
        kept.used.insert(hash, (device.device_id.clone(), until));
        Ok(device)
    }

    /// Takes a connection device's leave to come in; never another kind's.
    pub async fn revoke_connection(&self, device_id: &str) -> Result<(), ReachError> {
        let client = self.0.identities.lookup(device_id).await?;
        if client.is_none_or(|client| client.role != RegisteredClientRole::Socket) {
            let why = DeviceRefusedWhy::NotAConnection;
            return Err(refused("ClientNotFound", ErrorCode::DeviceRefused { why }));
        }
        self.0.identities.revoke(device_id).await
    }

    /// A whole pairing code for a phone, its token made here: only its hash is kept.
    pub fn create(&self) -> Result<PairingCodeMade, ReachError> {
        let (reach, relays) = {
            let kept = self.kept();
            (kept.reach.clone(), kept.relays.clone())
        };
        let reach = reach.ok_or_else(unreachable_yet)?;
        let token = unguessable().map_err(|error| {
            tracing::error!(%error, "This computer gave no random bytes");
            no_such_code()
        })?;
        let token_hash = hex(digest(&SHA256, token.as_bytes()).as_ref());
        let invitation = self.issue(&token_hash)?;
        let mut code = json!({
            "protocol": 1,
            "homeId": invitation.home_id,
            "apiVersion": API_VERSION,
            "origin": reach.origin,
            "tlsKeyPin": reach.trust.key_pin,
            "tlsCertificate": base64url(&reach.trust.certificate),
            "token": token,
            "expiresAt": invitation.expires_at,
        });
        if let Some(authority) = &reach.trust.authority {
            code["tlsAuthority"] = base64url(authority).into();
        }
        if !relays.is_empty() {
            code["relays"] = relays.into();
        }
        let body = base64url(code.to_string().as_bytes());
        Ok(PairingCodeMade {
            code: format!("althar-pairing1.{body}"),
            // After the #, so the page's server never sees it.
            link: format!("{PAIRING_PAGE}#1.{body}"),
            token_hash,
            expires_at: invitation.expires_at,
            left: (invitation.expires_at - self.0.clock.now_millis()).max(0),
            extra: Default::default(),
        })
    }

    /// Whether a code made here still waits, ran out, or paired a device, and which.
    pub async fn status(&self, token_hash: &str) -> Result<PairingStatus, ReachError> {
        if !is_hex(token_hash, 64) {
            return Err(no_such_code());
        }
        let now = self.0.clock.now_millis();
        let (waits_until, device_id) = {
            let kept = self.kept();
            let pending = kept.invitations.get(token_hash);
            let used = kept.used.get(token_hash).filter(|(_, until)| *until > now);
            let paired = pending.and_then(|pending| pending.device_id.as_ref());
            let device_id = paired.or(used.map(|(device_id, _)| device_id)).cloned();
            (pending.map(|pending| pending.expires_at), device_id)
        };
        if let Some(device_id) = device_id {
            let device = self.0.identities.lookup(&device_id).await?;
            if let Some(device) = device.filter(|device| device.revoked_at.is_none()) {
                return Ok(PairingStatus::Paired(PairingStatusPaired {
                    device,
                    state: Default::default(),
                    extra: Default::default(),
                }));
            }
        }
        let now = self.0.clock.now_millis();
        Ok(match waits_until.filter(|until| *until > now) {
            None => PairingStatus::Expired(PairingStatusExpired::default()),
            Some(expires_at) => PairingStatus::Waiting(PairingStatusWaiting {
                expires_at,
                ..PairingStatusWaiting::default()
            }),
        })
    }

    /// Where phones reach the workspace, and whether a window can switch that.
    pub fn access(&self) -> PhoneAccess {
        let kept = self.kept();
        PhoneAccess {
            origin: kept.reach.as_ref().map(|reach| reach.origin.clone()),
            switchable: kept.switch.is_some(),
            on: match &kept.switch {
                Some((_, on)) => *on,
                None => kept.reach.is_some(),
            },
            extra: Default::default(),
        }
    }

    /// Lets phones in or shuts them out, where a window may: shut out, no code made for them is good any more.
    pub async fn set_access(&self, on: bool) -> Result<PhoneAccess, ReachError> {
        let _one = self.0.one.lock().await;
        let switch = self
            .kept()
            .switch
            .as_ref()
            .map(|(switch, _)| switch.clone());
        let switch = switch.ok_or_else(set_on_the_host)?;
        switch(on).await?;
        {
            let mut kept = self.kept();
            if let Some((_, was)) = &mut kept.switch {
                *was = on;
            }
            if !on {
                kept.invitations.clear();
            }
        }
        Ok(self.access())
    }

    /// The HTTPS listener says where it answers as it starts, and nowhere as it stops.
    pub fn reachable(&self, reach: Option<PhoneReach>) {
        self.kept().reach = reach;
    }

    /// The relayed door gives the workspace's relay names, in order, as it opens, and none as it closes.
    pub fn relayed(&self, names: Vec<String>) {
        self.kept().relays.clone_from(&names);
        if let Some(hears) = &self.0.hears_relays {
            hears(&names);
        }
    }

    /// The workspace's relay names, which pairing codes and connection info carry: none without a relay.
    pub fn relays(&self) -> Vec<String> {
        self.kept().relays.clone()
    }

    /// A window may let phones in and shut them out here, by `switch`; `on`, whether they are now.
    pub fn switchable(&self, switch: PhoneSwitch, on: bool) {
        self.kept().switch = Some((switch, on));
    }
}

//! Decisions confirmed with a security key (packages/runtime/src/api/clients/{networkPermissionApprovals,permissionApprovals,
//! approvalKeyEnrollment}.ts): a device paired with the workspace may ask to answer a permission, and answers it only once its
//! owner confirms that one decision with a key the server's administrator installed for it ([`installed`]), on a page the
//! workspace serves ([`page`]). The device's own key lets it ask for that ceremony, and no more. A key is offered for
//! installing the same way, which gives it nothing until the administrator does.
//!
//! What is asked is held in memory alone, each by a code no one can guess: a restart lets go of all of it, and nothing is
//! answered. Whatever is refused is refused alike, saying nothing of why.

pub mod installed;
mod page;
mod proofs;
mod serving;

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use althar_wire::generated::{ClientIdentity, ClientRole};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use url::{Host, Url};

pub use serving::ConfirmedBy;
pub(crate) use serving::{Confirming, Served};

use crate::encoded::{bytes, is_id, unguessable};
use proofs::{
    ALGORITHMS, Expected, Key, Registered, confirmed, credential_id, letters, registered,
};

/// How long a decision waits to be confirmed, and a new key to be registered, in milliseconds.
const CONFIRMED_WITHIN: i64 = 90_000;
const REGISTERED_WITHIN: i64 = 5 * 60_000;
/// How many decisions wait at once, of all devices and of one, and how many keys.
const WAITING: usize = 64;
const WAITING_EACH: usize = 4;
const REGISTERING: usize = 32;
/// How many keys may be installed.
const INSTALLED: usize = 100;

/// A security key installed for a device: its id and its public key as COSE has it, each as base64url.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    pub device_id: String,
    pub credential_id: String,
    pub public_key: String,
}

impl Credential {
    /// The keys a list of them says, where each reads.
    pub fn read_all(given: &Value) -> Option<Vec<Self>> {
        let given = given.as_array().filter(|given| given.len() <= INSTALLED)?;
        let read = |one: &Value| {
            let device_id = one
                .get("deviceId")?
                .as_str()
                .filter(|id| is_id(id, "dev"))?;
            Some(Self {
                device_id: device_id.to_owned(),
                credential_id: credential_id(one.get("credentialId"))?.to_owned(),
                public_key: letters(one.get("publicKey"), 2048)?.to_owned(),
            })
        };
        given.iter().map(read).collect()
    }
}

/// A person's answer to one permission, as their device asks to give it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub command_id: String,
    pub attention_id: String,
    pub allow: bool,
    pub reason: Option<String>,
    /// What it is always the answer to, where it is to be kept.
    pub always: Option<Always>,
}

/// What a decision that is kept is kept for (`AlwaysScope`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Always {
    Exact,
    Prefix,
    Kind,
}

impl Always {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Prefix => "prefix",
            Self::Kind => "kind",
        }
    }

    pub fn read(said: &str) -> Option<Self> {
        let all = [Self::Exact, Self::Prefix, Self::Kind];
        all.into_iter().find(|one| one.as_str() == said)
    }
}

impl Action {
    /// `allow` or `reject`.
    pub fn decision(&self) -> &'static str {
        if self.allow { "allow" } else { "reject" }
    }

    fn read(given: &Value) -> Option<Self> {
        let length = |text: &str| text.encode_utf16().count();
        let text = |name: &str| given.get(name).and_then(Value::as_str);
        let optional = |name: &str| match given.get(name) {
            None => Some(None),
            Some(value) => value.as_str().map(Some),
        };
        let reason = optional("reason")?;
        if reason.is_some_and(|reason| length(reason) > 1000) {
            return None;
        }
        Some(Self {
            command_id: text("commandId").filter(|id| is_id(id, "cmd"))?.to_owned(),
            attention_id: text("attentionId")
                .filter(|id| (1..=128).contains(&length(id)))?
                .to_owned(),
            allow: match text("decision")? {
                "allow" => true,
                "reject" => false,
                _ => return None,
            },
            reason: reason.map(str::to_owned),
            always: match optional("always")? {
                None => None,
                Some(always) => Some(Always::read(always)?),
            },
        })
    }
}

/// What the person is shown of the decision they confirm, as the workspace has it, never as the device says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub title: String,
    pub command: Option<String>,
    /// What a decision that is kept will be kept as.
    pub remembered: Option<String>,
    /// Whether it refuses every host under the one it names too.
    pub under: bool,
}

/// How a decision that was confirmed came out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Accepted,
    Refused,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Refused => "refused",
        }
    }
}

/// Where the decisions confirmed go: the workspace's permissions, and their receipts.
pub trait Answers: Send + Sync + 'static {
    /// What the permission asks, where it is open, its device's person's to answer, and may be answered so; none otherwise.
    fn shown<'a>(
        &'a self,
        identity: &'a ClientIdentity,
        action: &'a Action,
    ) -> BoxFuture<'a, Option<Shown>>;

    /// Answers it as the device's, once however often it is asked, where it isn't `expires_at` yet: whether it was answered.
    fn answer(
        &self,
        identity: ClientIdentity,
        action: Action,
        expires_at: i64,
    ) -> BoxFuture<'_, bool>;

    /// How its answer came out; none where that can't be read.
    fn outcome<'a>(
        &'a self,
        identity: &'a ClientIdentity,
        action: &'a Action,
    ) -> BoxFuture<'a, Option<Outcome>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Open,
    /// Proved, its answer on its way.
    Confirmed,
    Refused,
}

/// A decision waiting to be confirmed.
#[derive(Clone)]
struct Waiting {
    identity: ClientIdentity,
    action: Action,
    shown: Shown,
    challenge: String,
    expires_at: i64,
    state: State,
}

/// A new key waiting to be registered.
#[derive(Clone)]
struct Registering {
    identity: ClientIdentity,
    name: String,
    challenge: String,
    expires_at: i64,
}

/// A key as it is used: by its device, its count as it last said it.
struct Installed {
    id: String,
    public_key: Vec<u8>,
    counter: u32,
}

#[derive(Default)]
struct Held {
    keys: HashMap<String, Installed>,
    waiting: HashMap<String, Waiting>,
    registering: HashMap<String, Registering>,
}

/// The keys installed for this workspace's devices, and what waits for one.
pub struct SecurityKeys {
    workspace_id: String,
    origin: String,
    /// The address's name alone, which is what a key is registered for.
    name: String,
    credentials: Vec<Credential>,
    held: Mutex<Held>,
}

/// Characters that turn text around, written out, so nothing shown reads otherwise than it is.
fn visible(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for one in text.chars() {
        match one {
            '\u{61c}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}' => {
                shown.push_str(&format!("\\u{{{:x}}}", u32::from(one)));
            }
            one => shown.push(one),
        }
    }
    shown
}

impl SecurityKeys {
    /// The keys of a workspace at `origin`; none where that isn't an HTTPS address by a name, or two of them are one device's
    /// or one key, or one doesn't read.
    pub fn new(workspace_id: &str, origin: &Url, credentials: Vec<Credential>) -> Option<Self> {
        let Some(Host::Domain(name)) = origin.host() else {
            return None;
        };
        if origin.scheme() != "https" || credentials.len() > INSTALLED {
            return None;
        }
        let mut keys: HashMap<String, Installed> = HashMap::new();
        for one in &credentials {
            bytes(&one.credential_id)?;
            let key = Installed {
                id: one.credential_id.clone(),
                public_key: bytes(&one.public_key)?,
                counter: 0,
            };
            let twice = keys.values().any(|there| there.id == key.id);
            if twice || keys.insert(one.device_id.clone(), key).is_some() {
                return None;
            }
        }
        Some(Self {
            workspace_id: workspace_id.to_owned(),
            origin: origin.origin().ascii_serialization(),
            name: name.to_owned(),
            credentials,
            held: Mutex::new(Held {
                keys,
                ..Held::default()
            }),
        })
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn expected<'a>(&'a self, challenge: &'a str) -> Expected<'a> {
        Expected {
            challenge,
            origin: &self.origin,
            name: &self.name,
        }
    }

    /// Holds a decision until it is confirmed: the code it is known by. None where its device has no key here, or too much
    /// waits.
    fn asks(
        &self,
        identity: &ClientIdentity,
        action: Action,
        shown: Shown,
        now: i64,
    ) -> Option<String> {
        let mut held = self.held();
        held.waiting.retain(|_, one| one.expires_at > now);
        let its = |one: &&Waiting| one.identity.device_id == identity.device_id;
        let may = identity.role == ClientRole::Socket
            && identity.workspace_id == self.workspace_id
            && held.keys.contains_key(&identity.device_id)
            && held.waiting.len() < WAITING
            && held.waiting.values().filter(its).count() < WAITING_EACH;
        if !may {
            return None;
        }
        let (code, challenge) = (unguessable().ok()?, unguessable().ok()?);
        let waiting = Waiting {
            identity: identity.clone(),
            action,
            shown,
            challenge,
            expires_at: now + CONFIRMED_WITHIN,
            state: State::Open,
        };
        held.waiting.insert(code.clone(), waiting);
        Some(code)
    }

    fn waiting(&self, code: &str, now: i64) -> Option<Waiting> {
        let held = self.held();
        let found = held.waiting.get(code);
        found.filter(|one| one.expires_at > now).cloned()
    }

    /// What its page shows of a decision, and what the browser asks a key; whose it is beside it.
    fn viewed(&self, code: &str, now: i64) -> Option<(ClientIdentity, Value)> {
        let one = self.waiting(code, now)?;
        if one.state != State::Open {
            return None;
        }
        let Waiting { action, shown, .. } = &one;
        let id = {
            let held = self.held();
            held.keys.get(&one.identity.device_id)?.id.clone()
        };
        let view = json!({
            "title": visible(&shown.title),
            "command": shown.command.as_deref().map(visible),
            "decision": action.decision(),
            "reason": action.reason.as_deref().map(visible),
            "scope": action.always.map(Always::as_str),
            "remembered": shown.remembered.as_deref().map(visible),
            "under": shown.under,
            "publicKey": {
                "rpId": self.name,
                "challenge": one.challenge,
                "allowCredentials": [{ "id": id, "type": "public-key" }],
                "userVerification": "required",
                "timeout": one.expires_at - now,
            },
        });
        Some((one.identity, view))
    }

    /// Takes a proof of a decision: what was confirmed, and until when it may be answered. One proof each: whatever comes of
    /// it, the decision isn't confirmed again.
    fn proved(&self, code: &str, proof: &Value, now: i64) -> Option<(ClientIdentity, Action, i64)> {
        let mut held = self.held();
        let Held { keys, waiting, .. } = &mut *held;
        let one = waiting.get_mut(code).filter(|one| one.expires_at > now)?;
        if one.state != State::Open {
            return None;
        }
        one.state = State::Refused;
        let key = keys.get_mut(&one.identity.device_id)?;
        let with = Key {
            id: &key.id,
            public_key: &key.public_key,
            counter: key.counter,
        };
        let counter = confirmed(proof, with, self.expected(&one.challenge))?;
        key.counter = counter;
        one.state = State::Confirmed;
        Some((one.identity.clone(), one.action.clone(), one.expires_at))
    }

    /// Holds a new key until it is registered, in place of the device's last: the code it is known by.
    fn registers(&self, identity: &ClientIdentity, name: &str, now: i64) -> Option<String> {
        let mut held = self.held();
        held.registering.retain(|_, one| one.expires_at > now);
        if held.registering.len() >= REGISTERING || identity.role != ClientRole::Socket {
            return None;
        }
        held.registering
            .retain(|_, one| one.identity.device_id != identity.device_id);
        let (code, challenge) = (unguessable().ok()?, unguessable().ok()?);
        let one = Registering {
            identity: identity.clone(),
            name: name.to_owned(),
            challenge,
            expires_at: now + REGISTERED_WITHIN,
        };
        held.registering.insert(code.clone(), one);
        Some(code)
    }

    /// What the browser asks a new key.
    fn offered(&self, code: &str, now: i64) -> Option<(ClientIdentity, Value)> {
        let one = {
            let held = self.held();
            let found = held.registering.get(code);
            found.filter(|one| one.expires_at > now)?.clone()
        };
        let device_id = &one.identity.device_id;
        let algorithms = ALGORITHMS.map(|one| json!({ "alg": one, "type": "public-key" }));
        let options = json!({
            "challenge": one.challenge,
            "rp": { "name": "Althar", "id": self.name },
            "user": {
                "id": URL_SAFE_NO_PAD.encode(device_id),
                "name": device_id,
                "displayName": one.name,
            },
            "pubKeyCredParams": algorithms,
            "timeout": REGISTERED_WITHIN,
            "attestation": "none",
            "excludeCredentials": [],
            "authenticatorSelection": {
                "authenticatorAttachment": "cross-platform",
                "residentKey": "discouraged",
                "userVerification": "required",
                "requireResidentKey": false,
            },
            "extensions": { "credProps": true },
            "hints": ["security-key"],
        });
        Some((one.identity, options))
    }

    /// Takes a new key, once: the file the administrator installs it by, its workspace's id under the name every release reads.
    /// One installed for another device already is refused.
    fn finished(&self, code: &str, proof: &Value, now: i64) -> Option<(ClientIdentity, Value)> {
        let one = {
            let mut held = self.held();
            let there = held.registering.get(code)?;
            if there.expires_at <= now {
                return None;
            }
            held.registering.remove(code)?
        };
        let Registered { id, public_key } = registered(proof, self.expected(&one.challenge))?;
        let device_id = one.identity.device_id.as_str();
        let anothers = |key: &Credential| key.credential_id == id && key.device_id != device_id;
        if self.credentials.iter().any(anothers) {
            return None;
        }
        let manifest = json!({
            "version": 1,
            "homeId": one.identity.workspace_id,
            "origin": self.origin,
            "credentials": [{ "deviceId": device_id, "credentialId": id, "publicKey": public_key }],
        });
        Some((one.identity, manifest))
    }
}

/// A code, as one is written: 32 bytes as base64url.
fn code_of(given: &Value) -> Option<&str> {
    letters(given.get("code"), 43).filter(|code| code.len() == 43)
}

#[cfg(test)]
mod tests;

//! A one-time code a worker joins by (packages/runtime/src/api/workerWorkspace/codes.ts), where no SSH sets it up: the machine
//! asks the workspace itself, once, to sign its key.
//!
//! A code is `althar-worker1.` and base64url JSON: the workspace's id, where it may be reached, the port it enrolls on, the
//! certificate of its own authority (so the worker trusts the workspace it reached before it sends anything), a random token and
//! when it expires. The workspace keeps only the token's SHA-256, in memory: a code ends after ten minutes or as the workspace
//! restarts, and takes one worker. The worker that used it may ask again with the same key, for a reply it lost; another key
//! can't. The port it enrolls on is open only while a code waits.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::clock::SharedClock;
use althar_kit::js;
use althar_rt_reach::encoded::{base64url, bytes, hex, unguessable};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::authority::{SERVER_NAME, key_fingerprint, worker_key};
use crate::{WorkersError, no_random};

const PREFIX: &str = "althar-worker1.";
/// How long a code waits for its worker, in milliseconds.
const LIFETIME: i64 = 10 * 60_000;
/// How much longer one used is kept, for the window that made it to learn which worker joined.
const AFTER: i64 = 10 * 60_000;
/// How many wait at once.
const MOST_CODES: usize = 16;
/// How many times one address may ask in a minute.
const PER_MINUTE: u32 = 30;
const MINUTE: i64 = 60_000;
/// How many addresses' tries are counted at once: past them, one not counted yet waits.
const MOST_ADDRESSES: usize = 4096;

/// What a worker is given once it is enrolled: what it needs to reach the workspace and prove who it is.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    /// Under the key every release wrote it by: a host of an older one takes nothing else.
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub worker_id: String,
    /// The workspace's authority's certificate, PEM: the only one the worker trusts.
    pub authority: String,
    /// The worker's own certificate, PEM, signed for its own key.
    pub certificate: String,
    /// The name the workspace's certificate carries, whatever address it is reached at.
    pub server_name: String,
    /// The workspace's worker port.
    pub port: u16,
    /// Where the worker may reach the workspace, `host:port`, best first.
    pub addresses: Vec<String>,
    /// The workspace's names for its workers at Althar's relay, where its relay is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relays: Option<Vec<String>>,
}

impl Grant {
    /// The name every workspace's worker certificate carries.
    pub fn server_name() -> String {
        SERVER_NAME.to_owned()
    }
}

/// A code, as a worker reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Code {
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub addresses: Vec<String>,
    pub port: u16,
    /// The authority's certificate, DER in base64url.
    pub authority: String,
    pub token: String,
    pub expires_at: i64,
}

impl Code {
    /// What a code says, as a worker reads it; none where it isn't one.
    pub fn read(text: &str) -> Option<Self> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Said {
            workspace_id: Option<String>,
            home_id: Option<String>,
            addresses: Vec<String>,
            port: f64,
            authority: String,
            token: String,
            expires_at: f64,
        }
        let encoded = js::trim(text).strip_prefix(PREFIX)?;
        let said: Said = serde_json::from_slice(&bytes(encoded)?).ok()?;
        Some(Self {
            workspace_id: said.workspace_id.or(said.home_id)?,
            addresses: said.addresses,
            port: said.port as u16,
            authority: said.authority,
            token: said.token,
            expires_at: said.expires_at as i64,
        })
    }

    /// As the workspace hands it out.
    pub fn text(&self) -> String {
        // Texts and numbers: it always writes.
        let written = serde_json::to_vec(self).unwrap_or_default();
        format!("{PREFIX}{}", base64url(&written))
    }
}

/// A code made, as the window that asked for it shows it, and what it knows the code by: never its token, but in the line shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub code: String,
    pub expires_at: i64,
    pub id: String,
}

/// Enrolls a worker by the key it asks with and its name: what it is given.
pub type Enrolls = Arc<dyn Fn(&[u8], &str) -> Result<Grant, WorkersError> + Send + Sync>;

struct Pending {
    id: String,
    name: String,
    expires_at: i64,
    /// The key that used it, and what it was given.
    claimed: Option<(String, Grant)>,
}

impl Pending {
    /// When it is let go of.
    fn over_at(&self) -> i64 {
        let after = if self.claimed.is_some() { AFTER } else { 0 };
        self.expires_at + after
    }
}

#[derive(Default)]
struct Standing {
    /// By their tokens' SHA-256.
    pending: HashMap<String, Pending>,
    /// When each address began asking, and how often since.
    asked: HashMap<String, (i64, u32)>,
}

/// The workspace's one-time codes. Cloning it shares them.
#[derive(Clone)]
pub struct Codes(Arc<Shared>);

struct Shared {
    workspace_id: String,
    clock: SharedClock,
    enrolls: Enrolls,
    standing: Mutex<Standing>,
}

/// What a request to enroll is answered: a status, and JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub body: Value,
}

fn refused(status: u16, message: impl Into<String>) -> Answer {
    let message: String = message.into();
    Answer {
        status,
        body: json!({ "message": message }),
    }
}

fn granted(grant: &Grant) -> Answer {
    // Texts and numbers: it always writes.
    let body = serde_json::to_value(grant).unwrap_or_default();
    Answer { status: 200, body }
}

fn token_hash(token: &str) -> String {
    hex(digest(&SHA256, token.as_bytes()).as_ref())
}

impl Codes {
    /// None made yet.
    pub fn new(workspace_id: String, clock: SharedClock, enrolls: Enrolls) -> Self {
        Self(Arc::new(Shared {
            workspace_id,
            clock,
            enrolls,
            standing: Mutex::default(),
        }))
    }

    fn standing(&self) -> MutexGuard<'_, Standing> {
        // Each change of it is whole before the lock is let go of.
        self.0
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets go of those that are over: whether any still waits, or may be asked of again.
    pub fn sweep(&self) -> bool {
        let at = self.0.clock.now_millis();
        let mut standing = self.standing();
        standing.sweep(at);
        !standing.pending.is_empty()
    }

    /// When the last of them is over, as they stand: none where none is kept.
    pub fn over_at(&self) -> Option<i64> {
        let standing = self.standing();
        standing.pending.values().map(Pending::over_at).max()
    }

    /// Whether another may be made now.
    pub fn may_make(&self) -> Result<(), WorkersError> {
        self.sweep();
        if self.standing().pending.len() < MOST_CODES {
            return Ok(());
        }
        let why = "Too many codes are waiting. Use one, or wait for them to expire.";
        Err(WorkersError::invalid(why))
    }

    /// A new one-time code for a worker by this name, which enrolls on `port`, at these addresses, of this authority (DER).
    pub fn make(
        &self,
        name: &str,
        port: u16,
        addresses: Vec<String>,
        authority: &[u8],
    ) -> Result<Made, WorkersError> {
        self.may_make()?;
        let token = unguessable().map_err(|_| no_random())?;
        let mut id = [0_u8; 12];
        getrandom::fill(&mut id).map_err(|_| no_random())?;
        let id = hex(&id);
        let expires_at = self.0.clock.now_millis() + LIFETIME;
        let name = match js::slice_to(js::trim(name), 80) {
            name if name.is_empty() => "Worker".to_owned(),
            name => name,
        };
        let pending = Pending {
            id: id.clone(),
            name,
            expires_at,
            claimed: None,
        };
        self.standing().pending.insert(token_hash(&token), pending);
        let code = Code {
            workspace_id: self.0.workspace_id.clone(),
            addresses,
            port,
            authority: base64url(authority),
            token,
            expires_at,
        };
        Ok(Made {
            code: code.text(),
            expires_at,
            id,
        })
    }

    /// The ids of the codes a worker joined with, while each is kept: every one, as the same worker may join with a second while its
    /// first is kept, and the window that made either knows it by that one.
    pub fn joined_with(&self, worker_id: &str) -> Vec<String> {
        let standing = self.standing();
        let its = |code: &&Pending| {
            let claimed = code.claimed.as_ref();
            claimed.is_some_and(|(_, grant)| grant.worker_id == worker_id)
        };
        let codes = standing.pending.values().filter(its);
        codes.map(|code| code.id.clone()).collect()
    }

    /// What a request to enroll from an address is answered.
    pub fn answer(&self, from: &str, raw: &[u8]) -> Answer {
        let at = self.0.clock.now_millis();
        let mut standing = self.standing();
        if !standing.may_ask(from, at) {
            return refused(429, "Too many tries. Wait a minute.");
        }
        let request: Value = serde_json::from_slice(raw).unwrap_or_default();
        let text = |name: &str| request[name].as_str();
        let (Some(token), Some(public_key)) = (text("token"), text("publicKey")) else {
            return refused(400, "That isn’t an enrollment request.");
        };
        standing.sweep(at);
        let code = standing.pending.get_mut(&token_hash(token));
        let Some(code) = code.filter(|code| code.expires_at > at) else {
            let why = "This code expired or was used. Make a new one in Settings › Computers.";
            return refused(403, why);
        };
        let public_key = althar_rt_store::artifacts::handed::decoded(public_key);
        let key = match worker_key(&public_key) {
            Ok(key) => key_fingerprint(&key),
            // Said to whoever used the code alone: any other learns only that it was used.
            Err(_) if code.claimed.is_some() => return used(),
            Err(error) => return refused(400, error.message),
        };
        if let Some((claimed_by, grant)) = &code.claimed {
            return match *claimed_by == key {
                true => granted(grant),
                false => used(),
            };
        }
        let name = text("name").map(js::trim).filter(|name| !name.is_empty());
        // Enrolled before the lock is let go of, so a code takes one worker however close two ask.
        match (self.0.enrolls)(&public_key, name.unwrap_or(&code.name)) {
            Ok(grant) => {
                let answer = granted(&grant);
                code.claimed = Some((key, grant));
                answer
            }
            Err(error) => refused(400, error.message),
        }
    }
}

fn used() -> Answer {
    refused(403, "This code was used by another worker.")
}

impl Standing {
    fn sweep(&mut self, at: i64) {
        self.pending.retain(|_, code| code.over_at() > at);
    }

    fn may_ask(&mut self, from: &str, at: i64) -> bool {
        if !self.asked.contains_key(from) && self.asked.len() >= MOST_ADDRESSES {
            self.asked.retain(|_, (since, _)| at - *since <= MINUTE);
            if self.asked.len() >= MOST_ADDRESSES {
                return false;
            }
        }
        let (since, count) = self.asked.entry(from.to_owned()).or_insert((at, 0));
        if at - *since > MINUTE {
            (*since, *count) = (at, 0);
        }
        *count = count.saturating_add(1);
        *count <= PER_MINUTE
    }
}

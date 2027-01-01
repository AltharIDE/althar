//! The devices that may reach the workspace (`ClientIdentities`, packages/runtime/src/api/clients/identities.ts): each
//! registered by an Ed25519 key only it has. One comes in by signing a challenge made for it, once and within half a minute,
//! and is looked up again before each call it makes; one revoked loses its connections, its challenges and its approvers at
//! once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_domain::{AggregateType, kinds};
use althar_kit::clock::SharedClock;
use althar_kit::errors::{DeviceRefusedWhy, ErrorCode};
use althar_kit::js;
use althar_record::{Change, Lane, Ledger, Writing, set, sql};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, ReadError, Reads};
use althar_wire::API_VERSION;
use althar_wire::generated::{ClientIdentity, ClientRole, RegisteredClient, RegisteredClientRole};
use ring::signature::{ED25519, UnparsedPublicKey};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::encoded::{exactly, is_id, unguessable, whole};
use crate::{ReachError, refused};

const AUTHENTICATION_WINDOW: Duration = Duration::from_secs(30);
const MAX_CHALLENGES: usize = 512;
const MAX_CHALLENGES_PER_DEVICE: usize = 8;
const MAX_CLIENTS: i64 = 100;
/// The longest a device's name may be, in UTF-16 units as the contract counts it.
const LONGEST_NAME: usize = 120;

fn device(reason: &'static str, why: DeviceRefusedWhy) -> ReachError {
    refused(reason, ErrorCode::DeviceRefused { why })
}

/// A device that didn't prove its key, whatever of it was wrong.
pub(crate) fn unauthenticated() -> ReachError {
    device("AuthenticationFailed", DeviceRefusedWhy::Unauthenticated)
}

/// What the store wouldn't read or write of the devices: what failed is in the log, and the device hears only that it did.
pub(crate) fn unreadable(error: ReachError) -> ReachError {
    let ReachError::Act(error) = error else {
        return error;
    };
    tracing::warn!(%error, "The devices couldn't be read");
    device("IdentityUnavailable", DeviceRefusedWhy::Unreadable)
}

/// What a device signs to come in: for this workspace, this device and this version, once and for a while
/// (`ClientChallenge`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Challenge {
    pub workspace_id: String,
    pub device_id: String,
    pub api_version: i64,
    pub nonce: String,
    pub expires_at: i64,
}

impl Challenge {
    /// Reads one as a device sends it back; none where it isn't one. What else is beside it is passed over.
    pub fn read(sent: &Value) -> Option<Self> {
        let text = |name: &str| sent[name].as_str().map(str::to_owned);
        let read = Self {
            workspace_id: text("homeId").filter(|id| is_id(id, "home"))?,
            device_id: text("deviceId").filter(|id| is_id(id, "dev"))?,
            api_version: whole(&sent["apiVersion"]).filter(|version| *version >= 1)?,
            nonce: text("nonce").filter(|nonce| is_nonce(nonce))?,
            expires_at: whole(&sent["expiresAt"]).filter(|at| *at >= 0)?,
        };
        (whole(&sent["protocol"]) == Some(1)).then_some(read)
    }

    /// As it goes to the device: the workspace's id by the name a device of another release reads.
    pub fn sent(&self) -> Value {
        json!({
            "protocol": 1,
            "homeId": self.workspace_id,
            "deviceId": self.device_id,
            "apiVersion": self.api_version,
            "nonce": self.nonce,
            "expiresAt": self.expires_at,
        })
    }

    /// The text its device signs (`clientChallengeMessage`).
    pub fn message(&self) -> String {
        json!([
            "althar.client.authentication",
            1,
            self.workspace_id,
            self.device_id,
            self.api_version,
            self.nonce,
            self.expires_at,
        ])
        .to_string()
    }
}

/// 43 characters of base64url, whatever their last bits.
fn is_nonce(text: &str) -> bool {
    text.len() == 43
        && (text.bytes()).all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// A device to register.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registration {
    pub name: String,
    /// Raw, as unpadded base64url.
    pub public_key: String,
    pub role: RegisteredClientRole,
}

/// A device as the record has it, and whose it is.
#[derive(Clone, Debug)]
struct Registered {
    client: RegisteredClient,
    actor_id: String,
}

const REGISTERED: &str = "SELECT c.device_id, d.name, c.public_key, c.role, c.revision, c.created_at, c.revoked_at, c.actor_id
      FROM client_devices c JOIN devices d ON d.id = c.device_id WHERE c.device_id = ?1";

fn find(connection: &Connection, device_id: &str) -> Result<Option<Registered>, ReadError> {
    first(connection, REGISTERED, [device_id], |row| {
        let role: String = row.get(3)?;
        Ok(Registered {
            client: RegisteredClient {
                device_id: row.get(0)?,
                name: row.get(1)?,
                public_key: row.get(2)?,
                // The table takes no other.
                role: if role == "socket" {
                    RegisteredClientRole::Socket
                } else {
                    RegisteredClientRole::PairedDevice
                },
                revision: row.get(4)?,
                created_at: row.get(5)?,
                revoked_at: row.get(6)?,
                extra: Default::default(),
            },
            actor_id: row.get(7)?,
        })
    })
}

/// A device's role as a connection of it has it.
fn connected_as(role: &RegisteredClientRole) -> ClientRole {
    match role {
        RegisteredClientRole::Socket => ClientRole::Socket,
        _ => ClientRole::PairedDevice,
    }
}

fn role_text(role: &RegisteredClientRole) -> &'static str {
    match role {
        RegisteredClientRole::Socket => "socket",
        _ => "paired_device",
    }
}

/// A device's name and key as given, checked: a key said the one way it can be, and the name without what is around it.
pub(crate) fn checked(given: &Registration) -> Result<Registration, ReachError> {
    let name = js::trim(&given.name);
    let length = js::length(name);
    let whole = (1..=LONGEST_NAME).contains(&length) && exactly::<32>(&given.public_key).is_some();
    if !whole {
        return Err(unauthenticated());
    }
    Ok(Registration {
        name: name.to_owned(),
        ..given.clone()
    })
}

/// Whether `signature` is `public_key`'s of `message`, each as a device sends it.
pub(crate) fn signed(public_key: &str, message: &str, signature: &str) -> bool {
    let (Some(key), Some(signature)) = (exactly::<32>(public_key), exactly::<64>(signature)) else {
        return false;
    };
    UnparsedPublicKey::new(&ED25519, key)
        .verify(message.as_bytes(), &signature)
        .is_ok()
}

/// What is known of the devices beside the record: gone with the runtime, so a challenge it made is none of the next one's.
#[derive(Default)]
struct Kept {
    /// The challenges made and not answered yet, by their nonce, each with the revision its device was at.
    challenges: HashMap<String, (Challenge, i64)>,
    /// Who hears that a device is revoked, by the device.
    watchers: HashMap<String, Vec<(u64, CancellationToken)>>,
    watched: u64,
}

struct Shared {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    clock: SharedClock,
    kept: Mutex<Kept>,
}

impl Shared {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        // Each change of it is whole before the lock is let go of.
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The devices registered with the workspace. Cloning it shares it.
#[derive(Clone)]
pub struct ClientIdentities(Arc<Shared>);

/// A connection's ear for its device's being revoked, until it is dropped.
pub struct Revocation {
    of: Arc<Shared>,
    device_id: String,
    number: u64,
    token: CancellationToken,
}

impl Revocation {
    /// Over once the device is revoked.
    pub async fn revoked(&self) {
        self.token.cancelled().await;
    }
}

impl Drop for Revocation {
    fn drop(&mut self) {
        let mut kept = self.of.kept();
        if let Some(watchers) = kept.watchers.get_mut(&self.device_id) {
            watchers.retain(|(number, _)| *number != self.number);
            if watchers.is_empty() {
                kept.watchers.remove(&self.device_id);
            }
        }
    }
}

impl ClientIdentities {
    pub fn new(ledger: Ledger, reads: Reads, instance: Instance, clock: SharedClock) -> Self {
        Self(Arc::new(Shared {
            ledger,
            reads,
            instance,
            clock,
            kept: Mutex::default(),
        }))
    }

    /// The workspace its devices are of.
    pub fn instance(&self) -> &Instance {
        &self.0.instance
    }

    async fn read(&self, device_id: &str) -> Result<Option<Registered>, ReachError> {
        let id = device_id.to_owned();
        let found = self
            .0
            .reads
            .run(Lane::Interactive, move |connection| find(connection, &id));
        found.await.map_err(|error| unreadable(error.into()))
    }

    /// A device registered here, revoked or not.
    pub async fn lookup(&self, device_id: &str) -> Result<Option<RegisteredClient>, ReachError> {
        Ok(self.read(device_id).await?.map(|found| found.client))
    }

    /// Registers a device as the person's, or gives the one its key is, where that has the same role. A key of another role, or
    /// of a device revoked, is never taken again.
    pub async fn register(&self, given: &Registration) -> Result<RegisteredClient, ReachError> {
        let checked = checked(given)?;
        let person_id = self.0.instance.person_id.clone();
        let registered = self.0.ledger.write(None, move |writing| {
            let key = checked.public_key.as_str();
            let existing = writing.read(|connection| {
                let sql = "SELECT device_id FROM client_devices WHERE public_key = ?1";
                let id: Option<String> = first(connection, sql, [key], |row| row.get(0))?;
                id.map_or(Ok(None), |id| find(connection, &id))
                    .map_err(ActError::from)
            })?;
            if let Some(Registered { client, .. }) = existing {
                if client.revoked_at.is_none() && client.role == checked.role {
                    return Ok(client);
                }
                return Err(device(
                    "ClientAlreadyRegistered",
                    DeviceRefusedWhy::KeyTaken,
                ));
            }
            let many: i64 = writing.read(|connection| {
                let sql = "SELECT count(*) FROM client_devices WHERE revoked_at IS NULL";
                Ok::<_, ActError>(connection.query_row(sql, [], |row| row.get(0))?)
            })?;
            if many >= MAX_CLIENTS {
                return Err(device("ClientLimit", DeviceRefusedWhy::TooMany));
            }
            added(writing, &person_id, checked)
        });
        registered.await.map_err(unreadable)
    }

    /// Takes a device's leave to come in from it: committed first, then its connections close, and what it was asked to sign
    /// is worth nothing. Its approvers go with it (ADR-119).
    pub async fn revoke(&self, device_id: &str) -> Result<(), ReachError> {
        let id = device_id.to_owned();
        let revoked = self.0.ledger.write(None, move |writing| {
            if writing.read(|connection| find(connection, &id).map_err(ActError::from))?.is_none() {
                return Err(device("ClientNotFound", DeviceRefusedWhy::NotFound));
            }
            let at = writing.timestamp()?;
            let taken: Option<i64> = writing.read(|connection| {
                let sql = "SELECT revision + 1 FROM client_devices WHERE device_id = ?1 AND revoked_at IS NULL";
                let revision = connection.query_row(sql, [&id], |row| row.get(0));
                Ok::<_, ActError>(revision.optional()?)
            })?;
            writing.run(
                sql!(
                    "UPDATE client_devices SET revoked_at = ?1, revision = revision + 1
              WHERE device_id = ?2 AND revoked_at IS NULL"
                ),
                (&at, &id),
            )?;
            writing.run(
                sql!(
                    "UPDATE approvers SET revoked_at = ?1, revision = revision + 1 WHERE device_id = ?2 AND revoked_at IS NULL"
                ),
                (&at, &id),
            )?;
            if let Some(revision) = taken {
                writing.notify(&changed(&id, revision))?;
            }
            Ok(())
        });
        revoked.await.map_err(unreadable)?;
        let mut kept = self.0.kept();
        kept.challenges
            .retain(|_, (challenge, _)| challenge.device_id != device_id);
        for (_, watcher) in kept.watchers.get(device_id).into_iter().flatten() {
            watcher.cancel();
        }
        Ok(())
    }

    /// Hears from here on that a device is revoked, to close its connection.
    pub fn watch(&self, device_id: &str) -> Revocation {
        let token = CancellationToken::new();
        let mut kept = self.0.kept();
        kept.watched += 1;
        let number = kept.watched;
        let watchers = kept.watchers.entry(device_id.to_owned()).or_default();
        watchers.push((number, token.clone()));
        Revocation {
            of: self.0.clone(),
            device_id: device_id.to_owned(),
            number,
            token,
        }
    }

    /// What a device is to sign to come in. Refused alike for one not registered, one revoked and one asked too many.
    pub async fn challenge(&self, device_id: &str) -> Result<Challenge, ReachError> {
        let now = self.0.clock.now_millis();
        let found = self.read(device_id).await?;
        let known = found.filter(|found| found.client.revoked_at.is_none());
        let known = known.ok_or_else(unauthenticated)?;
        let nonce = unguessable().map_err(|error| {
            tracing::error!(%error, "This computer gave no random bytes");
            unauthenticated()
        })?;
        let mut kept = self.0.kept();
        kept.challenges
            .retain(|_, (challenge, _)| challenge.expires_at > now);
        // Several windows may come in at once, with a bound for each device as well as for the whole workspace.
        let its =
            (kept.challenges.values()).filter(|(challenge, _)| challenge.device_id == device_id);
        if kept.challenges.len() >= MAX_CHALLENGES || its.count() >= MAX_CHALLENGES_PER_DEVICE {
            return Err(unauthenticated());
        }
        let made = Challenge {
            workspace_id: self.0.instance.workspace_id.clone(),
            device_id: device_id.to_owned(),
            api_version: API_VERSION,
            nonce,
            expires_at: now + AUTHENTICATION_WINDOW.as_millis() as i64,
        };
        kept.challenges
            .insert(made.nonce.clone(), (made.clone(), known.client.revision));
        Ok(made)
    }

    /// Who signed a challenge made here. The challenge is spent by the asking, whatever came of it.
    pub async fn authenticate(
        &self,
        challenge: &Challenge,
        signature: &str,
    ) -> Result<ClientIdentity, ReachError> {
        let spent = self.0.kept().challenges.remove(&challenge.nonce);
        let (_, revision) = spent
            .filter(|(made, _)| made == challenge)
            .filter(|(made, _)| made.expires_at > self.0.clock.now_millis())
            .ok_or_else(unauthenticated)?;
        let found = self.read(&challenge.device_id).await?;
        let known = found
            .filter(|found| found.client.revoked_at.is_none() && found.client.revision == revision)
            .ok_or_else(unauthenticated)?;
        if !signed(&known.client.public_key, &challenge.message(), signature) {
            return Err(unauthenticated());
        }
        Ok(ClientIdentity {
            workspace_id: self.0.instance.workspace_id.clone(),
            role: connected_as(&known.client.role),
            actor_id: known.actor_id,
            device_id: known.client.device_id,
            extra: Default::default(),
        })
    }

    /// Whether a connection's client may still ask anything, before each call it makes: read from what is committed, so one
    /// revoked is refused from the moment `revoke` answers.
    pub async fn check(&self, identity: &ClientIdentity) -> Result<(), ReachError> {
        let instance = &self.0.instance;
        if identity.workspace_id != instance.workspace_id {
            return Err(unauthenticated());
        }
        let here = match identity.role {
            ClientRole::Window | ClientRole::Internal => true,
            ClientRole::Socket => identity.device_id == instance.device_id,
            ClientRole::PairedDevice => false,
        };
        if here {
            let own =
                identity.actor_id == instance.person_id && identity.device_id == instance.device_id;
            return own.then_some(()).ok_or_else(unauthenticated);
        }
        let found = self.read(&identity.device_id).await?;
        let may = found.is_some_and(|found| {
            found.client.revoked_at.is_none()
                && found.actor_id == identity.actor_id
                && connected_as(&found.client.role) == identity.role
        });
        may.then_some(())
            .ok_or_else(|| device("ClientRevoked", DeviceRefusedWhy::Revoked))
    }
}

/// A device paired or revoked, as the workspace's own log says it.
pub(crate) fn changed(device_id: &str, revision: i64) -> Change<'_> {
    Change {
        project_id: None,
        aggregate_type: AggregateType::ClientDevice,
        aggregate_id: device_id,
        revision,
    }
}

/// A device the person's, written and said in the transaction its caller holds.
pub(crate) fn added(
    writing: &Writing<'_>,
    actor_id: &str,
    given: Registration,
) -> Result<RegisteredClient, ReachError> {
    let device_id = writing.id::<kinds::Device>()?;
    let created_at = writing.timestamp()?;
    writing.insert(&set!("devices";
        "id" => device_id.clone(),
        "name" => given.name.clone(),
        "created_at" => created_at.clone(),
    ))?;
    writing.insert(&set!("client_devices";
        "device_id" => device_id.clone(),
        "actor_id" => actor_id.to_owned(),
        "public_key" => given.public_key.clone(),
        "role" => role_text(&given.role).to_owned(),
        "revision" => 1,
        "created_at" => created_at.clone(),
    ))?;
    writing.notify(&changed(&device_id, 1))?;
    Ok(RegisteredClient {
        device_id,
        name: given.name,
        public_key: given.public_key,
        role: given.role,
        revision: 1,
        created_at,
        revoked_at: None,
        extra: Default::default(),
    })
}

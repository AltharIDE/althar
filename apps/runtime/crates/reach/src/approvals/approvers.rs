//! A phone's approvers (packages/runtime/src/api/clients/approvers.ts; ADR-119): its approval key, enrolled by the workspace's
//! owner and let approve once they confirm it. The owner's window makes a one-use enrollment for one paired device; the phone
//! answers it with its new key's public half, its attestation, and a signature with the key, on its own connection. A device
//! has one approver at a time: a new one takes the place of the last. Revoking a device revokes its approvers
//! ([`crate::identities::ClientIdentities::revoke`]).
//!
//! Each change to an approver, and an enrollment made for a device, is said on the workspace's own log as a change to its
//! device, at the approver's revision, or the device's for an enrollment, in the transaction that writes it: what lists a
//! workspace's devices, and a device's own approver and enrollment, reads them again as it does for a device paired or revoked.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_domain::kinds;
use althar_kit::clock::SharedClock;
use althar_kit::errors::{ApproverRefusedWhy as Why, ErrorCode};
use althar_record::json::sha256_hex_of;
use althar_record::{Lane, Ledger, Writing, fields, set, sql};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, ReadError, Reads};
use althar_wire::generated::{
    Approver, ApproverEnrollment, ApproverPlatform2, ApproverProtection, ApproverUnlock,
    ClientIdentity,
};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use rusqlite::{Connection, OptionalExtension, Row};

use super::attestation::{Given, Platform, PublicKey, Unlock, Verifier, exact, lenient};
use crate::encoded::{hex, unguessable};
use crate::identities::{changed, unreadable};
use crate::{ReachError, refused};

const MAX_ENROLLMENTS: usize = 32;
/// How long an enrollment is good for.
const ENROLLMENT_LIFETIME: i64 = 5 * 60_000;
/// What an enrolling phone signs with its new approval key: this, then the enrollment it answers in canonical JSON.
const ENROLLMENT_DOMAIN: &str = "althar-approver-enrollment-v1\n";

fn approver_refused(why: Why) -> ReachError {
    refused("ApproverRefused", ErrorCode::ApproverRefused { why })
}

/// An approval key's public half: P-256, SubjectPublicKeyInfo in DER, said in base64url the one way it can be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalKey(Vec<u8>);

impl ApprovalKey {
    pub fn read(public_key: &str) -> Option<Self> {
        let der = exact(public_key)?;
        match PublicKey::read(&der)? {
            PublicKey::P256(point) => Some(Self(point.to_vec())),
            _ => None,
        }
    }

    /// Whether an ES256 signature, DER-encoded as both phones' keystores make it, is the key's over a message.
    pub fn signed(&self, message: &str, signature: &str) -> bool {
        let key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, &self.0);
        lenient(signature).is_some_and(|given| key.verify(message.as_bytes(), &given).is_ok())
    }
}

const COLUMNS: &str = "id, device_id, public_key, platform, protection, unlock, enrolled_at, confirmed_at, revoked_at";

/// An approver as a client lists it: its key by its fingerprint, the SHA-256 of its SubjectPublicKeyInfo.
fn listed(row: &Row<'_>) -> rusqlite::Result<Approver> {
    let text = |at: usize| row.get::<_, String>(at);
    let public_key = lenient(&text(2)?).unwrap_or_default();
    Ok(Approver {
        approver_id: text(0)?,
        device_id: text(1)?,
        fingerprint: sha256_hex_of(&public_key),
        platform: match text(3)?.as_str() {
            "ios" => ApproverPlatform2::Ios,
            _ => ApproverPlatform2::Android,
        },
        protection: match text(4)?.as_str() {
            "strongbox" => ApproverProtection::Strongbox,
            "tee" => ApproverProtection::Tee,
            "secure_enclave" => ApproverProtection::SecureEnclave,
            _ => ApproverProtection::Software,
        },
        unlock: match text(5)?.as_str() {
            "biometric" => ApproverUnlock::Biometric,
            _ => ApproverUnlock::Passcode,
        },
        enrolled_at: text(6)?,
        confirmed_at: row.get(7)?,
        revoked_at: row.get(8)?,
        extra: Default::default(),
    })
}

fn find(connection: &Connection, approver_id: &str) -> Result<Option<Approver>, ReadError> {
    let sql = format!("SELECT {COLUMNS} FROM approvers WHERE id = ?1");
    first(connection, &sql, [approver_id], listed)
}

/// Whether a device is paired with the workspace now: a client device of the person's, not revoked.
fn is_paired(connection: &Connection, device_id: &str, person_id: &str) -> Result<bool, ReadError> {
    let sql = "SELECT 1 FROM client_devices WHERE device_id = ?1 AND revoked_at IS NULL AND actor_id = ?2";
    Ok(first(connection, sql, [device_id, person_id], |_| Ok(()))?.is_some())
}

/// What a phone sends to enroll its approval key.
#[derive(Clone, Debug)]
pub struct Enrolling {
    pub enrollment_id: String,
    pub public_key: String,
    pub platform: Platform,
    pub attestation: Vec<String>,
    pub signature: String,
    /// What the phone says unlocks its key: kept for an iPhone's, where nothing attests it.
    pub unlock: Option<Unlock>,
}

/// An approver that may approve now: confirmed, not revoked, and its device still paired.
#[derive(Clone, Debug)]
pub struct CurrentApprover {
    pub approver_id: String,
    pub key: ApprovalKey,
}

/// An enrollment waiting for its phone, and the device of whoever made it.
struct Held {
    enrollment: ApproverEnrollment,
    by: String,
}

struct Shared {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    clock: SharedClock,
    verifier: Verifier,
    /// The enrollments made and not answered, in the order they were: gone with the runtime.
    enrollments: Mutex<Vec<Held>>,
}

/// The phones that may approve. Cloning it shares it.
#[derive(Clone)]
pub struct Approvers(Arc<Shared>);

impl Approvers {
    pub fn new(
        ledger: Ledger,
        reads: Reads,
        instance: Instance,
        clock: SharedClock,
        verifier: Verifier,
    ) -> Self {
        Self(Arc::new(Shared {
            ledger,
            reads,
            instance,
            clock,
            verifier,
            enrollments: Mutex::default(),
        }))
    }

    /// The workspace they are of.
    pub fn instance(&self) -> &Instance {
        &self.0.instance
    }

    fn enrollments(&self) -> MutexGuard<'_, Vec<Held>> {
        // Each change of it is whole before the lock is let go of.
        self.0
            .enrollments
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReachError> {
        let read = self.0.reads.run(Lane::Interactive, read);
        read.await.map_err(|error| unreadable(error.into()))
    }

    /// A device paired now, by its revision; refused where it isn't.
    async fn paired(&self, device_id: &str) -> Result<i64, ReachError> {
        let (id, person) = (device_id.to_owned(), self.0.instance.person_id.clone());
        let paired = self.read(move |connection| {
            let sql = "SELECT revision FROM client_devices
            WHERE device_id = ?1 AND revoked_at IS NULL AND actor_id = ?2";
            first(connection, sql, [&id, &person], |row| row.get(0))
        });
        paired.await?.ok_or_else(|| approver_refused(Why::Device))
    }

    /// Makes an enrollment for one paired device, its last one gone with it.
    pub async fn create_enrollment(
        &self,
        by: &ClientIdentity,
        device_id: &str,
    ) -> Result<ApproverEnrollment, ReachError> {
        let revision = self.paired(device_id).await?;
        let random = |error| {
            tracing::error!(%error, "This computer gave no random bytes");
            approver_refused(Why::Enrollment)
        };
        let mut id = [0_u8; 16];
        getrandom::fill(&mut id).map_err(random)?;
        let nonce = unguessable().map_err(random)?;
        let enrollment = {
            let now = self.0.clock.now_millis();
            let mut held = self.enrollments();
            held.retain(|held| {
                held.enrollment.expires_at > now && held.enrollment.device_id != device_id
            });
            if held.len() >= MAX_ENROLLMENTS {
                return Err(approver_refused(Why::Enrollment));
            }
            let enrollment = ApproverEnrollment {
                enrollment_id: format!("ape_{}", hex(&id)),
                workspace_id: self.0.instance.workspace_id.clone(),
                device_id: device_id.to_owned(),
                nonce,
                expires_at: now + ENROLLMENT_LIFETIME,
                extra: Default::default(),
            };
            held.push(Held {
                enrollment: enrollment.clone(),
                by: by.device_id.clone(),
            });
            enrollment
        };
        // Said as a change to the device, at its own revision, so the phone hears it has one waiting.
        self.told(device_id, revision).await?;
        // The phone answers in moments: what the verifier reads from the network is read again meanwhile, where it is old.
        self.0.verifier.freshen();
        Ok(enrollment)
    }

    async fn told(&self, device_id: &str, revision: i64) -> Result<(), ReachError> {
        let id = device_id.to_owned();
        let told = self.0.ledger.write(None, move |writing| {
            writing.notify(&changed(&id, revision))?;
            Ok::<_, ReachError>(())
        });
        told.await.map_err(unreadable)
    }

    /// Spends the enrollment a phone answers. Another device can't use it up: it stays the one it was made for, until it is
    /// used or expires.
    fn spend(&self, enrollment_id: &str, device_id: &str) -> Result<Held, ReachError> {
        let now = self.0.clock.now_millis();
        let mut held = self.enrollments();
        let is_it = |held: &Held| held.enrollment.enrollment_id == enrollment_id;
        let at = held.iter().position(is_it);
        let at = at.ok_or_else(|| approver_refused(Why::Enrollment))?;
        if held[at].enrollment.expires_at <= now {
            held.remove(at);
            return Err(approver_refused(Why::Enrollment));
        }
        if held[at].enrollment.device_id != device_id {
            return Err(approver_refused(Why::OtherDevice));
        }
        Ok(held.remove(at))
    }

    /// Enrolls a phone's approval key, on its own connection: it approves nothing until the owner confirms it.
    pub async fn enroll(
        &self,
        identity: &ClientIdentity,
        given: Enrolling,
    ) -> Result<Approver, ReachError> {
        let Held { enrollment, by } = self.spend(&given.enrollment_id, &identity.device_id)?;
        self.paired(&identity.device_id).await?;
        let key = ApprovalKey::read(&given.public_key);
        let key = key.ok_or_else(|| approver_refused(Why::Proof))?;
        if !key.signed(&enrollment_message(&enrollment, &given), &given.signature) {
            return Err(approver_refused(Why::Proof));
        }
        let attested = self.0.verifier.verify(&Given {
            platform: given.platform,
            attestation: &given.attestation,
            public_key: &given.public_key,
            nonce: &enrollment.nonce,
            unlock: given.unlock,
        });
        let attested = attested.map_err(|_| approver_refused(Why::Attestation))?;
        let device_id = identity.device_id.clone();
        let written = self.0.ledger.write(None, move |writing| {
            let taken = writing.read(|connection| {
                let sql = "SELECT 1 FROM approvers WHERE public_key = ?1";
                first(connection, sql, [&given.public_key], |_| Ok(())).map_err(ActError::from)
            })?;
            if taken.is_some() {
                return Err(approver_refused(Why::KeyTaken));
            }
            let enrolled_at = writing.timestamp()?;
            writing.run(
                sql!(
                    "UPDATE approvers SET revoked_at = ?1, revision = revision + 1
              WHERE device_id = ?2 AND revoked_at IS NULL"
                ),
                (&enrolled_at, &device_id),
            )?;
            let id = writing.id::<kinds::Approver>()?;
            writing.insert(&set!("approvers";
                "id" => id.clone(),
                "device_id" => device_id.clone(),
                "public_key" => given.public_key,
                "algorithm" => "ES256".to_owned(),
                "platform" => given.platform.as_str().to_owned(),
                "protection" => attested.protection.as_str().to_owned(),
                "unlock" => attested.unlock.as_str().to_owned(),
                "attestation" => attested.summary.text(),
                "enrolled_at" => enrolled_at,
                "enrolled_by" => by,
                "revision" => 1,
            ))?;
            writing.notify(&changed(&device_id, 1))?;
            found(writing, &id)
        });
        let approver = written.await.map_err(unreadable)?;
        tracing::info!(
            approver_id = approver.approver_id,
            device_id = approver.device_id,
            protection = approver.protection.as_str(),
            "An approval key was enrolled"
        );
        Ok(approver)
    }

    /// Lets an approver approve: the owner's word that the key's fingerprint is the phone's.
    pub async fn confirm(&self, approver_id: &str) -> Result<Approver, ReachError> {
        let (id, person_id) = (approver_id.to_owned(), self.0.instance.person_id.clone());
        let confirmed = self.0.ledger.write(None, move |writing| {
            let approver = found(writing, &id)?;
            if approver.revoked_at.is_some() {
                return Err(approver_refused(Why::Revoked));
            }
            let device_id = &approver.device_id;
            let paired = writing.read(|connection| {
                is_paired(connection, device_id, &person_id).map_err(ActError::from)
            })?;
            if !paired {
                return Err(approver_refused(Why::Device));
            }
            if approver.confirmed_at.is_some() {
                return Ok(approver);
            }
            writing.run(
                sql!(
                    "UPDATE approvers SET confirmed_at = ?1, revision = revision + 1
              WHERE id = ?2 AND confirmed_at IS NULL"
                ),
                (writing.timestamp()?, &id),
            )?;
            writing.notify(&changed(device_id, revision_of(writing, &id)?))?;
            found(writing, &id)
        });
        let approver = confirmed.await.map_err(unreadable)?;
        tracing::info!(
            approver_id,
            device_id = approver.device_id,
            "An approver was let approve"
        );
        Ok(approver)
    }

    /// Takes an approver's leave to approve from it.
    pub async fn revoke(&self, approver_id: &str) -> Result<(), ReachError> {
        let id = approver_id.to_owned();
        let revoked = self.0.ledger.write(None, move |writing| {
            let approver = found(writing, &id)?;
            if approver.revoked_at.is_none() {
                taken(writing, &approver)?;
            }
            Ok::<_, ReachError>(approver.device_id)
        });
        let device_id = revoked.await.map_err(unreadable)?;
        tracing::info!(approver_id, device_id, "An approver was revoked");
        Ok(())
    }

    /// A device turns its own approvals off.
    pub async fn revoke_own(&self, device_id: &str) -> Result<(), ReachError> {
        let id = device_id.to_owned();
        let revoked = self.0.ledger.write(None, move |writing| {
            let own = writing.read(|connection| own(connection, &id).map_err(ActError::from))?;
            if let Some(approver) = own {
                taken(writing, &approver)?;
            }
            Ok::<_, ReachError>(())
        });
        revoked.await.map_err(unreadable)?;
        tracing::info!(device_id, "A device turned its approvals off");
        Ok(())
    }

    /// Every approver not revoked, let approve or not.
    pub async fn list(&self) -> Result<Vec<Approver>, ReachError> {
        let listed = self.read(|connection| {
            let sql = format!(
                "SELECT {COLUMNS} FROM approvers WHERE revoked_at IS NULL ORDER BY enrolled_at, id LIMIT 200"
            );
            rows(connection, &sql, [], listed)
        });
        listed.await
    }

    /// A device's own approver.
    pub async fn own(&self, device_id: &str) -> Result<Option<Approver>, ReachError> {
        let id = device_id.to_owned();
        self.read(move |connection| own(connection, &id)).await
    }

    /// The enrollment the owner made for a device, waiting and unexpired: what the device itself sets up approvals from.
    pub fn own_enrollment(&self, device_id: &str) -> Option<ApproverEnrollment> {
        let now = self.0.clock.now_millis();
        let held = self.enrollments();
        let its = held.iter().map(|held| &held.enrollment);
        let mut its = its.filter(|one| one.device_id == device_id && one.expires_at > now);
        its.next().cloned()
    }

    /// The device's approver that may approve now, as committed: what every approved call is checked by.
    pub async fn current(&self, device_id: &str) -> Result<Option<CurrentApprover>, ReachError> {
        let (id, person_id) = (device_id.to_owned(), self.0.instance.person_id.clone());
        let current = self.read(move |connection| {
            let sql = "SELECT a.id, a.public_key FROM approvers a
            JOIN client_devices c ON c.device_id = a.device_id
            WHERE a.device_id = ?1 AND a.revoked_at IS NULL AND a.confirmed_at IS NOT NULL
              AND c.revoked_at IS NULL AND c.actor_id = ?2";
            first(connection, sql, [&id, &person_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
        });
        Ok(current.await?.and_then(|(approver_id, public_key)| {
            let key = ApprovalKey::read(&public_key)?;
            Some(CurrentApprover { approver_id, key })
        }))
    }
}

/// What a phone proves it holds its new key by: what it signs with it (`approverEnrollmentMessage`).
fn enrollment_message(enrollment: &ApproverEnrollment, given: &Enrolling) -> String {
    let said = fields! {
        "enrollmentId" => enrollment.enrollment_id.as_str(),
        "workspaceId" => enrollment.workspace_id.as_str(),
        "deviceId" => enrollment.device_id.as_str(),
        "nonce" => enrollment.nonce.as_str(),
        "publicKey" => given.public_key.as_str(),
        "platform" => given.platform.as_str(),
    };
    format!("{ENROLLMENT_DOMAIN}{}", said.canonical())
}

fn own(connection: &Connection, device_id: &str) -> Result<Option<Approver>, ReadError> {
    let sql =
        format!("SELECT {COLUMNS} FROM approvers WHERE device_id = ?1 AND revoked_at IS NULL");
    first(connection, &sql, [device_id], listed)
}

/// An approver in the transaction its caller holds; refused where there is none.
fn found(writing: &Writing<'_>, approver_id: &str) -> Result<Approver, ReachError> {
    let found = writing.read(|connection| find(connection, approver_id).map_err(ActError::from))?;
    found.ok_or_else(|| approver_refused(Why::NotFound))
}

fn revision_of(writing: &Writing<'_>, approver_id: &str) -> Result<i64, ReachError> {
    let revision = writing.read(|connection| {
        let sql = "SELECT revision FROM approvers WHERE id = ?1";
        let revision = connection.query_row(sql, [approver_id], |row| row.get(0));
        Ok::<_, ActError>(revision.optional()?.unwrap_or(1))
    });
    Ok(revision?)
}

/// Takes an approver's leave in the transaction its caller holds, and says so.
fn taken(writing: &Writing<'_>, approver: &Approver) -> Result<(), ReachError> {
    let id = &approver.approver_id;
    writing.run(
        sql!(
            "UPDATE approvers SET revoked_at = ?1, revision = revision + 1
              WHERE id = ?2 AND revoked_at IS NULL"
        ),
        (writing.timestamp()?, id),
    )?;
    writing.notify(&changed(&approver.device_id, revision_of(writing, id)?))?;
    Ok(())
}

//! A phone's approvals of one call each (packages/runtime/src/api/clients/approvalChallenges.ts; ADR-119, "The challenge" and
//! "How the workspace checks it"). A phone with an approver asks for a challenge for the call it is about to make, its payload
//! and what it acts on bound in it; it signs the challenge once the person unlocks its key, and sends the call with the
//! signature in its headers. It is checked before any handler runs, and the call is made as the person's own window would.
//!
//! Challenges are kept in memory, a few a device, for a minute: used once, and gone with a restart. An approval lifts only
//! what refuses a socket: a call a socket may not make, and one only the person's own clients may. What is the workspace's
//! computer's own stays a window's there.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::clock::SharedClock;
use althar_kit::errors::{ApprovalRefusedWhy as Why, ErrorCode};
use althar_kit::js;
use althar_protocol::rules::{Refusal, Workspace, refused_by};
use althar_record::json::{Json, sha256_hex};
use althar_record::{Lane, fields};
use althar_rt_store::Reads;
use althar_wire::generated::{ApprovalChallenge, ClientIdentity, ClientRole, areas};
use althar_wire::rpc::{CallKind, CallRules, rules};
use serde_json::Value;

use super::approvers::Approvers;
use super::revisions::{Bound, bound};
use crate::encoded::{hex, is_id, unguessable};
use crate::{ReachError, refused};

const MAX_CHALLENGES: usize = 256;
const MAX_PER_DEVICE: usize = 4;
/// The most of a payload a challenge binds, in canonical JSON as JavaScript counts it.
const MAX_PAYLOAD: usize = 256 * 1024;
/// How long a challenge is good for.
const APPROVAL_LIFETIME: i64 = 60_000;
/// What an approval key signs: this, then the challenge in canonical JSON.
const APPROVAL_DOMAIN: &str = "althar-approval-v1\n";
/// The longest a signature is, in base64url.
const LONGEST_SIGNATURE: usize = 128;

fn approval_refused(why: Why) -> ReachError {
    refused("ApprovalRefused", ErrorCode::ApprovalRefused { why })
}

fn expired() -> ReachError {
    refused("ApprovalExpired", ErrorCode::ApprovalExpired)
}

fn not_enrolled() -> ReachError {
    refused("ApprovalNotEnrolled", ErrorCode::ApprovalNotEnrolled)
}

/// The person, as an approved call from a paired device is made: a paired device, for that call alone.
fn as_person(identity: &ClientIdentity) -> ClientIdentity {
    ClientIdentity {
        role: ClientRole::PairedDevice,
        ..identity.clone()
    }
}

/// A call's payload as a challenge binds it: its canonical JSON, and its command id, empty for a call that isn't a command.
struct BoundPayload {
    text: String,
    command_id: String,
}

impl BoundPayload {
    fn of(rules: &CallRules, payload: &Value) -> Self {
        let command_id = payload["commandId"].as_str();
        let command_id = command_id.filter(|_| rules.kind == CallKind::Command);
        Self {
            text: Json::from(payload.clone()).canonical(),
            command_id: command_id.unwrap_or_default().to_owned(),
        }
    }

    fn digest(&self) -> String {
        sha256_hex(&self.text)
    }
}

/// The bytes an approval key signs for a challenge: its fields of this version alone (`approvalMessage`).
fn approval_message(challenge: &ApprovalChallenge) -> Option<String> {
    let said = fields! {
        "challengeId" => challenge.challenge_id.as_str(),
        "workspaceId" => challenge.workspace_id.as_str(),
        "deviceId" => challenge.device_id.as_str(),
        "approverId" => challenge.approver_id.as_str(),
        "call" => challenge.call.as_str(),
        "commandId" => challenge.command_id.as_str(),
        "payloadDigest" => challenge.payload_digest.as_str(),
        "subject" => serde_json::to_value(&challenge.subject).ok()?,
        "revision" => challenge.revision.as_str(),
        "facts" => Value::Object(challenge.facts.clone()),
        "nonce" => challenge.nonce.as_str(),
        "issuedAt" => challenge.issued_at,
        "expiresAt" => challenge.expires_at,
    };
    Some(format!("{APPROVAL_DOMAIN}{}", said.canonical()))
}

/// The challenge a call's approval answers, and the signature over it, as its header says them; none where it doesn't read.
fn proof(said: &str) -> Option<(&str, &str)> {
    let (challenge_id, signature) = said.split_once('.')?;
    let is_signature = (1..=LONGEST_SIGNATURE).contains(&signature.len())
        && (signature.bytes())
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    (is_id(challenge_id, "apc") && is_signature).then_some((challenge_id, signature))
}

/// An approved call, ready to run: the person it is made as, and whose approval it was. Its challenge is spent as the call is
/// admitted ([`ApprovalChallenges::take`]).
#[derive(Clone, Debug)]
pub struct Approved {
    pub identity: ClientIdentity,
    pub approver_id: String,
    pub challenge_id: String,
}

struct Shared {
    approvers: Approvers,
    reads: Reads,
    clock: SharedClock,
    /// Those made and not used, in the order they were.
    challenges: Mutex<Vec<ApprovalChallenge>>,
}

/// The challenges phones approve calls by. Cloning it shares it.
#[derive(Clone)]
pub struct ApprovalChallenges(Arc<Shared>);

impl ApprovalChallenges {
    pub fn new(approvers: Approvers, reads: Reads, clock: SharedClock) -> Self {
        Self(Arc::new(Shared {
            approvers,
            reads,
            clock,
            challenges: Mutex::default(),
        }))
    }

    fn challenges(&self) -> MutexGuard<'_, Vec<ApprovalChallenge>> {
        // Each change of it is whole before the lock is let go of.
        self.0
            .challenges
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether an approval would let a call through: one refused a socket, and none that stays a window's on this computer,
    /// which is refused as it was.
    fn lifts(
        &self,
        rules: &CallRules,
        identity: &ClientIdentity,
        listener: bool,
    ) -> Result<bool, ReachError> {
        let instance = self.0.approvers.instance();
        let workspace = Workspace {
            person_id: instance.person_id.clone(),
            device_id: instance.device_id.clone(),
        };
        if refused_by(rules, identity, &workspace, listener).is_none() {
            return Ok(false);
        }
        match refused_by(rules, &as_person(identity), &workspace, listener) {
            None => Ok(true),
            Some(Refusal::Here) => Err(ReachError::Ruled(Refusal::Here, rules.tag.to_owned())),
            Some(_) => Err(ReachError::Ruled(Refusal::Admin, rules.tag.to_owned())),
        }
    }

    /// What a call acts on now; that the request failed, where it couldn't be read.
    async fn bound(&self, call: &'static str, payload: &Value) -> Result<Bound, ReachError> {
        let payload = payload.clone();
        let read = self.0.reads.run(Lane::Interactive, move |connection| {
            bound(connection, call, &payload)
        });
        read.await.map_err(|error| {
            tracing::warn!(call, %error, "What an approval acts on couldn't be read");
            ReachError::Failed
        })
    }

    /// A challenge for one call a phone is about to make.
    pub async fn begin(
        &self,
        identity: &ClientIdentity,
        listener: bool,
        call: &str,
        payload: &Value,
    ) -> Result<ApprovalChallenge, ReachError> {
        let rules = rules(call).ok_or_else(|| ReachError::Lacks(call.to_owned()))?;
        if identity.role != ClientRole::Socket || !self.lifts(rules, identity, listener)? {
            return Err(approval_refused(Why::NotNeeded));
        }
        let approver = self.0.approvers.current(&identity.device_id).await?;
        let approver = approver.ok_or_else(not_enrolled)?;
        if !matches!(areas::check(call, payload.clone()), Some(Ok(()))) {
            return Err(approval_refused(Why::Mismatch));
        }
        let its = BoundPayload::of(rules, payload);
        if js::length(&its.text) > MAX_PAYLOAD {
            return Err(approval_refused(Why::Mismatch));
        }
        let Bound {
            subject,
            revision,
            mut facts,
        } = self.bound(rules.tag, payload).await?;
        facts.insert("payload".to_owned(), payload.clone());
        let unavailable = |error| {
            tracing::error!(%error, "This computer gave no random bytes");
            approval_refused(Why::Unavailable)
        };
        let mut id = [0_u8; 16];
        getrandom::fill(&mut id).map_err(unavailable)?;
        let nonce = unguessable().map_err(unavailable)?;
        let now = self.0.clock.now_millis();
        let mut challenges = self.challenges();
        challenges.retain(|held| held.expires_at > now);
        // A device's newest few: an older one it asked for and never sent goes first.
        let is_its = |held: &ApprovalChallenge| held.device_id == identity.device_id;
        let many = challenges.iter().filter(|held| is_its(held)).count();
        let mut over = (many + 1).saturating_sub(MAX_PER_DEVICE);
        challenges.retain(|held| {
            let goes = over > 0 && is_its(held);
            over -= usize::from(goes);
            !goes
        });
        if challenges.len() >= MAX_CHALLENGES {
            return Err(approval_refused(Why::Unavailable));
        }
        let challenge = ApprovalChallenge {
            challenge_id: format!("apc_{}", hex(&id)),
            workspace_id: self.0.approvers.instance().workspace_id.clone(),
            device_id: identity.device_id.clone(),
            approver_id: approver.approver_id,
            call: rules.tag.to_owned(),
            payload_digest: its.digest(),
            command_id: its.command_id,
            subject,
            revision,
            facts,
            nonce,
            issued_at: now,
            expires_at: now + APPROVAL_LIFETIME,
            extra: Default::default(),
        };
        challenges.push(challenge.clone());
        Ok(challenge)
    }

    /// The approval a call carries, checked, by what its header says: none where nothing refuses the call, or its client isn't
    /// a socket, and it is refused as it was. Refused where its challenge, its signature or what it acts on doesn't hold.
    pub async fn admit(
        &self,
        identity: &ClientIdentity,
        listener: bool,
        rules: &'static CallRules,
        said: &str,
        payload: &Value,
    ) -> Result<Option<Approved>, ReachError> {
        if identity.role != ClientRole::Socket {
            return Ok(None);
        }
        let (challenge_id, signature) =
            proof(said).ok_or_else(|| refused("ApprovalRequired", ErrorCode::ApprovalRequired))?;
        // What stays a window's on this computer is refused as it was, whatever approved it, and uses nothing up.
        if !self.lifts(rules, identity, listener)? {
            return Ok(None);
        }
        let held = {
            let now = self.0.clock.now_millis();
            let mut challenges = self.challenges();
            let is_it = |held: &&ApprovalChallenge| held.challenge_id == challenge_id;
            let held = challenges.iter().find(is_it).cloned();
            let held = held.filter(|held| held.expires_at > now);
            if held.is_none() {
                challenges.retain(|held| held.challenge_id != challenge_id);
            }
            held.ok_or_else(expired)?
        };
        // Another device's challenge: refused, and left for its own device, as a guess at an id is.
        let workspace_id = &self.0.approvers.instance().workspace_id;
        if held.device_id != identity.device_id || held.workspace_id != *workspace_id {
            return Err(approval_refused(Why::Mismatch));
        }
        // From here, one try: a challenge that fails once is gone, so a signature can't be tried again on it.
        let checked = self.checked(&held, rules, signature, payload).await;
        if checked.is_err() {
            self.forget(challenge_id);
        }
        checked?;
        Ok(Some(Approved {
            identity: as_person(identity),
            approver_id: held.approver_id,
            challenge_id: held.challenge_id,
        }))
    }

    async fn checked(
        &self,
        held: &ApprovalChallenge,
        rules: &'static CallRules,
        signature: &str,
        payload: &Value,
    ) -> Result<(), ReachError> {
        let approver = self.0.approvers.current(&held.device_id).await?;
        let approver = approver
            .filter(|approver| approver.approver_id == held.approver_id)
            .ok_or_else(not_enrolled)?;
        let its = BoundPayload::of(rules, payload);
        if held.call != rules.tag
            || held.command_id != its.command_id
            || held.payload_digest != its.digest()
        {
            return Err(approval_refused(Why::Mismatch));
        }
        let message = approval_message(held);
        if !message.is_some_and(|message| approver.key.signed(&message, signature)) {
            return Err(approval_refused(Why::Unverified));
        }
        let Bound { revision, .. } = self.bound(rules.tag, payload).await?;
        if revision != held.revision {
            let code = ErrorCode::ApprovalStale { revision };
            return Err(refused("ApprovalStale", code));
        }
        Ok(())
    }

    fn forget(&self, challenge_id: &str) {
        self.challenges()
            .retain(|held| held.challenge_id != challenge_id);
    }

    /// Uses a challenge up, as its call is admitted: refused where another call used it first, or it expired since.
    pub fn take(&self, challenge_id: &str) -> Result<(), ReachError> {
        let now = self.0.clock.now_millis();
        let taken = {
            let mut challenges = self.challenges();
            let is_it = |held: &ApprovalChallenge| {
                held.challenge_id == challenge_id && held.expires_at > now
            };
            let at = challenges.iter().position(is_it).ok_or_else(expired)?;
            challenges.remove(at)
        };
        tracing::info!(
            call = taken.call,
            device_id = taken.device_id,
            approver_id = taken.approver_id,
            challenge_id,
            "A call was approved from a phone"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_says_its_challenge_and_signature_one_way() {
        let id = format!("apc_{}", "0a".repeat(16));
        assert_eq!(proof(&format!("{id}.a-_Z")), Some((id.as_str(), "a-_Z")));
        let long = "a".repeat(129);
        for not in [
            "",
            &id,
            &format!("{id}."),
            &format!("{id}.{long}"),
            &format!("{id}.a.b"),
            "apc_0a.a",
        ] {
            assert_eq!(proof(not), None, "{not}");
        }
    }
}

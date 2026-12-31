//! What holds a phone's approvals to one use and to so many at once, which two runtimes played side by side don't show; what
//! each call answers is the scenarios' (packages/runtime-conformance/scenarios/approvals.ts), and what an attestation proves
//! its vectors'.

#[path = "support/home.rs"]
mod support;

use althar_kit::errors::{ApprovalRefusedWhy, ApproverRefusedWhy, ErrorCode};
use althar_record::json::Json;
use althar_record::{fields, set};
use althar_rt_reach::ReachError;
use althar_rt_reach::approvals::approvers::Approvers;
use althar_rt_reach::approvals::attestation::Verifier;
use althar_rt_reach::approvals::challenges::ApprovalChallenges;
use althar_rt_reach::identities::Registration;
use althar_wire::generated::{ApprovalChallenge, ClientIdentity, ClientRole, RegisteredClientRole};
use althar_wire::rpc::rules;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use serde_json::json;
use support::{Home, home_of};

const AT: &str = "2026-12-01T09:00:00.000Z";
/// A P-256 key's SubjectPublicKeyInfo, up to its point.
const SPKI: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

struct Workspace {
    home: Home,
    approvers: Approvers,
    approvals: ApprovalChallenges,
}

/// A paired phone, and the approval key it holds.
struct Phone {
    identity: ClientIdentity,
    key: EcdsaKeyPair,
}

async fn workspace() -> Workspace {
    let home = home_of(&format!("home_{:032}", 7)).await;
    let clock = home.clock.shared();
    let instance = home.identities.instance().clone();
    let verifier = Verifier::new(clock.clone(), false, None);
    let (ledger, reads) = (home.ledger.clone(), home.reads.clone());
    let approvers = Approvers::new(ledger, reads.clone(), instance, clock.clone(), verifier);
    let approvals = ApprovalChallenges::new(approvers.clone(), reads, clock);
    Workspace {
        home,
        approvers,
        approvals,
    }
}

impl Workspace {
    /// A phone paired, its `n`th, and let approve.
    async fn phone(&self, n: u8) -> Phone {
        let paired = Registration {
            name: format!("Phone {n}"),
            public_key: URL_SAFE_NO_PAD.encode([n; 32]),
            role: RegisteredClientRole::Socket,
        };
        let device_id = self
            .home
            .identities
            .register(&paired)
            .await
            .unwrap()
            .device_id;
        let random = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_ASN1_SIGNING;
        let made = EcdsaKeyPair::generate_pkcs8(algorithm, &random).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(algorithm, made.as_ref(), &random).unwrap();
        let spki = [&SPKI[..], key.public_key().as_ref()].concat();
        let row = set!("approvers";
            "id" => format!("apr_{n:032x}"),
            "device_id" => device_id.clone(),
            "public_key" => URL_SAFE_NO_PAD.encode(spki),
            "algorithm" => "ES256".to_owned(),
            "platform" => "android".to_owned(),
            "protection" => "tee".to_owned(),
            "unlock" => "passcode".to_owned(),
            "enrolled_at" => AT.to_owned(),
            "enrolled_by" => self.home.identities.instance().device_id.clone(),
            "confirmed_at" => AT.to_owned(),
            "revision" => 2,
        );
        let enrolled = self
            .home
            .ledger
            .write(None, move |writing| writing.insert(&row));
        enrolled.await.unwrap();
        let instance = self.home.identities.instance();
        Phone {
            identity: ClientIdentity {
                workspace_id: instance.workspace_id.clone(),
                actor_id: instance.person_id.clone(),
                device_id,
                role: ClientRole::Socket,
                extra: Default::default(),
            },
            key,
        }
    }

    async fn begins(&self, phone: &Phone) -> Result<ApprovalChallenge, ReachError> {
        let payload = json!({});
        let begun = self
            .approvals
            .begin(&phone.identity, true, "ListApprovers", &payload);
        begun.await
    }
}

impl Phone {
    /// The header of a call it approves.
    fn signs(&self, challenge: &ApprovalChallenge) -> String {
        let said = fields! {
            "challengeId" => challenge.challenge_id.as_str(),
            "workspaceId" => challenge.workspace_id.as_str(),
            "deviceId" => challenge.device_id.as_str(),
            "approverId" => challenge.approver_id.as_str(),
            "call" => challenge.call.as_str(),
            "commandId" => challenge.command_id.as_str(),
            "payloadDigest" => challenge.payload_digest.as_str(),
            "subject" => Json::Fields(Vec::new()),
            "revision" => challenge.revision.as_str(),
            "facts" => serde_json::to_value(&challenge.facts).unwrap(),
            "nonce" => challenge.nonce.as_str(),
            "issuedAt" => challenge.issued_at,
            "expiresAt" => challenge.expires_at,
        };
        let message = format!("althar-approval-v1\n{}", said.canonical());
        let signature = self
            .key
            .sign(&SystemRandom::new(), message.as_bytes())
            .unwrap();
        format!(
            "{}.{}",
            challenge.challenge_id,
            URL_SAFE_NO_PAD.encode(signature)
        )
    }
}

fn code<T: std::fmt::Debug>(refused: Result<T, ReachError>) -> ErrorCode {
    match refused {
        Err(ReachError::Refused { code, .. }) => *code,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn one_approval_lets_one_call_through_however_many_carry_it_at_once() {
    let workspace = workspace().await;
    let phone = workspace.phone(1).await;
    let challenge = workspace.begins(&phone).await.unwrap();
    let (said, payload) = (phone.signs(&challenge), json!({}));
    let admits = || {
        let rules = rules("ListApprovers").unwrap();
        (workspace.approvals).admit(&phone.identity, true, rules, &said, &payload)
    };
    // Each is checked before either is let in.
    let (one, other) = tokio::join!(admits(), admits());
    let (one, other) = (one.unwrap().unwrap(), other.unwrap().unwrap());
    assert_eq!(one.identity.role, ClientRole::PairedDevice);
    workspace.approvals.take(&one.challenge_id).unwrap();
    let again = workspace.approvals.take(&other.challenge_id);
    assert_eq!(code(again), ErrorCode::ApprovalExpired);
    assert_eq!(code(admits().await), ErrorCode::ApprovalExpired);
}

#[tokio::test]
async fn so_many_challenges_wait_at_once_and_a_phones_newest_few() {
    let workspace = workspace().await;
    let mut phones = Vec::new();
    for n in 1..=65 {
        phones.push(workspace.phone(n).await);
    }
    for phone in &phones[..64] {
        for _ in 0..5 {
            workspace.begins(phone).await.unwrap();
        }
    }
    let full = ErrorCode::ApprovalRefused {
        why: ApprovalRefusedWhy::Unavailable,
    };
    assert_eq!(code(workspace.begins(&phones[64]).await), full);
    // One of a phone's own takes the place of its oldest, and a minute on every one is gone.
    workspace.begins(&phones[0]).await.unwrap();
    workspace
        .home
        .clock
        .advance(std::time::Duration::from_secs(60))
        .await;
    workspace.begins(&phones[64]).await.unwrap();
}

#[tokio::test]
async fn so_many_enrollments_wait_at_once_one_for_a_phone() {
    let workspace = workspace().await;
    let mut phones = Vec::new();
    for n in 1..=33 {
        phones.push(workspace.phone(n).await);
    }
    let (owner, approvers) = (&phones[0].identity, &workspace.approvers);
    let enrolls = |phone: &Phone| {
        let device_id = phone.identity.device_id.clone();
        async move { approvers.create_enrollment(owner, &device_id).await }
    };
    for phone in &phones[..32] {
        enrolls(phone).await.unwrap();
    }
    let first = approvers.own_enrollment(&owner.device_id);
    let full = ErrorCode::ApproverRefused {
        why: ApproverRefusedWhy::Enrollment,
    };
    assert_eq!(code(enrolls(&phones[32]).await), full);
    // A phone's next takes the place of its last.
    let next = enrolls(&phones[0]).await.unwrap();
    assert_ne!(Some(next), first);
}

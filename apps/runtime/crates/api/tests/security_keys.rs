//! A permission answered from a device away from the workspace, confirmed with a security key: a real listener, a paired
//! device's own proofs, a request an agent really waits on, and real signatures (packages/runtime/tests/api/clients/
//! permissionApprovals.test.ts, "answers a real permission over verified HTTPS").
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "an ask waits in a task of its own, as an agent's connection holds it"
)]

#[path = "../../place/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::time::Duration;

use althar_agents::connection::{Decided, PermissionDecision};
use althar_kit::clock::Clock as _;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_api::commands::ApiCommands;
use althar_rt_api::confirmed::Confirmed;
use althar_rt_place::policy::permissions::Role;
use althar_rt_place::policy::permissions::judge::NobodyJudges;
use althar_rt_reach::approvals::security_keys::{ConfirmedBy, Credential};
use althar_rt_reach::certificates::{Served, self_signed};
use althar_rt_reach::door::{ServesApi, SocketIn, SocketOut};
use althar_rt_reach::identities::{Challenge, ClientIdentities, Registration};
use althar_rt_reach::network::{Listens, NetworkListener, NetworkOptions, NotListening};
use althar_rt_reach::pairings::DevicePairings;
use althar_rt_store::live::LiveEvent;
use althar_rt_store::{Instance, Live, Reads};
use althar_rules::context::RuleContext;
use althar_wire::generated::{ClientIdentity, RegisteredClientRole};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::BoxFuture;
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};

use common::support::home::{Home, PERSON, list};
use common::{asking, change_of, instance, lead, permission_request, read_as, revise};

const NAME: &str = "my-home.example";
const AT: &str = "2026-11-02T08:59:00.000Z";
const WORKSPACE: &str = "home_00000000000000000000000000000001";

fn said(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Nobody comes in to the API here.
struct NoApi;

impl ServesApi for NoApi {
    fn serve(&self, _: ClientIdentity, _: SocketIn, _: SocketOut) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

/// A security key, of ES256.
struct SecurityKey {
    pair: EcdsaKeyPair,
    id: Vec<u8>,
}

impl SecurityKey {
    fn new(id: &str) -> Self {
        let (by, random) = (&ECDSA_P256_SHA256_ASN1_SIGNING, SystemRandom::new());
        let made = EcdsaKeyPair::generate_pkcs8(by, &random).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(by, made.as_ref(), &random).unwrap();
        Self {
            pair,
            id: id.as_bytes().to_vec(),
        }
    }

    /// Its public key as COSE has it: `{1: EC2, 3: ES256, -1: P-256, -2: x, -3: y}`.
    fn public_key(&self) -> Vec<u8> {
        let (x, y) = self.pair.public_key().as_ref()[1..].split_at(32);
        let head = [0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 0x20];
        [&head, x, &[0x22, 0x58, 0x20], y].concat()
    }

    fn header(flags: u8, counter: u32) -> Vec<u8> {
        let name = digest(&SHA256, NAME.as_bytes());
        [name.as_ref(), &[flags], &counter.to_be_bytes()].concat()
    }

    fn client(ceremony: &str, challenge: &Value, origin: &str) -> Vec<u8> {
        let said = json!({ "type": ceremony, "challenge": challenge, "origin": origin, "crossOrigin": false });
        said.to_string().into_bytes()
    }

    fn proof(&self, response: Value) -> Value {
        let id = said(&self.id);
        json!({ "id": id, "rawId": id, "type": "public-key", "response": response })
    }

    fn confirms(&self, challenge: &Value, origin: &str, counter: u32) -> Value {
        let data = Self::header(5, counter);
        let client = Self::client("webauthn.get", challenge, origin);
        let over = [data.as_slice(), digest(&SHA256, &client).as_ref()].concat();
        let signature = self.pair.sign(&SystemRandom::new(), &over).unwrap();
        self.proof(json!({
            "clientDataJSON": said(&client),
            "authenticatorData": said(&data),
            "signature": said(signature.as_ref()),
        }))
    }

    fn registers(&self, challenge: &Value, origin: &str) -> Value {
        let id = [
            &[0; 16],
            &(self.id.len() as u16).to_be_bytes()[..],
            &self.id,
        ]
        .concat();
        let data = [Self::header(0x45, 0), id, self.public_key()].concat();
        let head = b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58";
        let object = [&head[..], &[u8::try_from(data.len()).unwrap()], &data].concat();
        let client = Self::client("webauthn.create", challenge, origin);
        let response =
            json!({ "clientDataJSON": said(&client), "attestationObject": said(&object) });
        self.proof(response)
    }
}

/// A workspace whose listener takes one device's security key.
struct Listening {
    home: Home,
    identities: ClientIdentities,
    listener: NetworkListener,
    device: Ed25519KeyPair,
    device_id: String,
    key: SecurityKey,
    client: reqwest::Client,
    origin: String,
}

/// An agent's request that waits on the person: its id, and what it is told once answered.
struct Waits {
    attention_id: String,
    told: tokio::task::JoinHandle<PermissionDecision>,
}

async fn listening() -> (Listening, Waits) {
    let kept = Json::parse(include_str!("../../place/tests/vectors/permissions.json")).unwrap();
    let first = &list(Some(&kept))[0];
    let seed = first.get("input").and_then(|input| input.get("seed"));
    let seed = seed.unwrap().clone();
    let home = Home::of(&fields! { "seed" => seed });
    // What a command's receipt stands on, which the vectors' store does without.
    let launch = "rt_00000000000000000000000000000001".to_owned();
    let begun = format!(
        "INSERT INTO runtime_workspaces (singleton, id, device_id, person_id, created_at)
            VALUES (1, '{WORKSPACE}', '{device}', '{PERSON}', '{AT}');
         INSERT OR IGNORE INTO runtime_instances (id, device_id, pid, app_version, started_at)
            VALUES ('{launch}', '{device}', 1, 'test', '{AT}');",
        device = instance().device_id,
    );
    home.beside.execute_batch(&begun).unwrap();
    let rules = fields! { "permissions" => "ask", "allowEverything" => false, "alwaysAsk" => Json::List(Vec::new()) };
    revise(&home.ledger, change_of(&rules)).await.unwrap();
    let live = Live::new();
    let heard = live.listen();
    let (permissions, _) = asking(&home, live, Arc::new(NobodyJudges), Arc::default());
    let works = Role::Task(Box::new(read_as::<RuleContext>(&fields! {
        "worktree" => "/althar/none/checkout",
        "defaultBranch" => "main",
        "taskBranch" => "althar/fix",
    })));
    let option = |id: &str, kind: &str| fields! { "optionId" => id, "name" => id, "kind" => kind };
    let asks = permission_request(&fields! {
        "sessionId" => "provider-session",
        "toolCallId" => "call-1",
        "title" => "make deploy",
        "kind" => "execute",
        "rawInput" => fields! { "command" => "make deploy" },
        "options" => Json::List(vec![option("allow_once", "allow_once"), option("decline", "reject_once")]),
    });
    let told = tokio::spawn(permissions.decides(lead(works))(asks));
    let Ok(LiveEvent::AttentionNeeded(call)) = heard.take().await else {
        panic!("the person is asked")
    };

    let clock = home.clock.shared();
    let reads = Reads::new(home.ledger.store().clone());
    let instance = Instance {
        workspace_id: WORKSPACE.to_owned(),
        ..instance()
    };
    let identities =
        ClientIdentities::new(home.ledger.clone(), reads.clone(), instance, clock.clone());
    let device = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let registration = Registration {
        name: "Desktop".to_owned(),
        public_key: said(device.public_key().as_ref()),
        role: RegisteredClientRole::Socket,
    };
    let device_id = identities.register(&registration).await.unwrap().device_id;
    let commands = ApiCommands::begin(
        home.ledger.clone(),
        home.background.clone(),
        home.scope.child(),
        launch,
    );
    let answers = Confirmed {
        permissions,
        commands: Arc::new(commands.await.unwrap()),
        identities: identities.clone(),
        reads,
        clock: clock.clone(),
    };
    let key = SecurityKey::new("the key they keep with them");
    let listens = Listens {
        identities: identities.clone(),
        pairings: DevicePairings::new(identities.clone(), clock.clone(), None),
        serves: Arc::new(NoApi),
        clock,
        background: home.background.clone(),
    };
    let made = self_signed(NAME, &[NAME.to_owned()], home.clock.now_millis(), None).unwrap();
    let options = |origin: &str, credential_id: String| NetworkOptions {
        origin: origin.to_owned(),
        address: ([127, 0, 0, 1], 0).into(),
        served: Served {
            certificate: made.certificate.clone().into_bytes(),
            key: made.key.clone().into_bytes(),
            authority: None,
        },
        version: "test".to_owned(),
        confirmed_by: Some(ConfirmedBy {
            credentials: vec![Credential {
                device_id: device_id.clone(),
                credential_id,
                public_key: said(&key.public_key()),
            }],
            answers: Arc::new(answers.clone()),
        }),
    };
    // Keys that can't be this address's open nothing.
    let nowhere = options("https://127.0.0.1:0", said(&key.id));
    let nowhere = NetworkListener::open(&listens, &home.scope, nowhere).await;
    assert!(matches!(nowhere, Err(NotListening::Keys)));
    let options = options(&format!("https://{NAME}:0"), said(&key.id));
    let listener = NetworkListener::open(&listens, &home.scope, options).await;
    let listener = listener.unwrap();
    let port = listener.port();
    // Another test of this program's may have said it already.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .no_proxy()
        .danger_accept_invalid_certs(true)
        .resolve(NAME, ([127, 0, 0, 1], port).into())
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap();
    let listening = Listening {
        home,
        identities,
        listener,
        device,
        device_id,
        key,
        client,
        origin: format!("https://{NAME}:{port}"),
    };
    let waits = Waits {
        attention_id: call.attention_id.clone(),
        told,
    };
    (listening, waits)
}

impl Listening {
    /// Sends JSON as the device does, proving itself, or as a page at `from` does.
    async fn posts(&self, path: &str, given: &Value, from: Option<&str>) -> (u16, Value) {
        let mut asked = self.client.post(format!("{}{path}", self.origin));
        asked = asked.header("content-type", "application/json");
        if let Some(from) = from {
            asked = asked.header("origin", from);
        } else {
            let challenge = self.identities.challenge(&self.device_id).await.unwrap();
            asked = asked.header("authorization", self.proves(&challenge));
        }
        let answer = asked.body(given.to_string()).send().await.unwrap();
        let status = answer.status().as_u16();
        let body = answer.text().await.unwrap();
        (status, serde_json::from_str(&body).unwrap())
    }

    fn proves(&self, challenge: &Challenge) -> String {
        let signature = self.device.sign(challenge.message().as_bytes());
        let proof = json!({ "challenge": challenge.sent(), "signature": said(signature.as_ref()) });
        format!("Althar-Device {}", said(proof.to_string().as_bytes()))
    }

    /// As the workspace's own page does.
    async fn page(&self, path: &str, given: &Value) -> (u16, Value) {
        self.posts(path, given, Some(&self.origin)).await
    }

    /// Asks to have an answer confirmed: the code its page is opened with.
    async fn asks(&self, action: &Value) -> Option<String> {
        let (status, body) = self.posts("/v1/permission-approvals", action, None).await;
        if status != 200 {
            assert_eq!((status, &body), (403, &refused()));
            return None;
        }
        let path = body["path"].as_str().unwrap();
        Some(
            path.strip_prefix("/approve-permission#")
                .unwrap()
                .to_owned(),
        )
    }

    async fn result(&self, code: &str) -> (u16, Value) {
        let given = json!({ "code": code });
        self.posts("/v1/permission-approvals/result", &given, None)
            .await
    }

    async fn confirms(&self, code: &str, counter: u32) -> (u16, Value) {
        let (status, view) =
            (self.page("/v1/permission-approvals/view", &json!({ "code": code }))).await;
        assert_eq!(status, 200, "{view}");
        let proof = (self.key).confirms(&view["publicKey"]["challenge"], &self.origin, counter);
        let given = json!({ "code": code, "proof": proof });
        self.page("/v1/permission-approvals/answer", &given).await
    }
}

fn refused() -> Value {
    json!({ "error": "ConnectionRefused" })
}

fn state(state: &str) -> (u16, Value) {
    (200, json!({ "state": state }))
}

fn command(number: u32) -> String {
    format!("cmd_{number:032x}")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_permission_is_answered_once_the_key_confirms_it() {
    let (on, waits) = listening().await;
    let action = |number: u32, decision: &str| json!({ "commandId": command(number), "attentionId": waits.attention_id, "decision": decision });
    let code = on.asks(&action(1, "allow")).await.unwrap();
    let opposite = on.asks(&action(1, "reject")).await.unwrap();
    let own = "/v1/permission-approvals";
    // What isn't a code, isn't asked from the page, or proves nothing says nothing.
    for (path, given, from) in [
        ("view", json!({ "code": "invalid" }), on.origin.as_str()),
        ("result", json!({ "code": "a".repeat(43) }), &on.origin),
        ("view", json!({ "code": code }), "https://foreign.test"),
    ] {
        let answered = on.posts(&format!("{own}/{path}"), &given, Some(from)).await;
        assert_eq!(answered, (403, refused()), "{path}");
    }
    let no_origin = on
        .posts(&format!("{own}/view"), &json!({ "code": code }), None)
        .await;
    assert_eq!(no_origin.0, 404);
    assert_eq!(on.result(&code).await, state("pending"));
    // An answer with no proof at all is no try of one; one that proves nothing is.
    let wrong = on.asks(&action(2, "allow")).await.unwrap();
    let answer = format!("{own}/answer");
    assert_eq!(on.page(&answer, &json!({ "code": wrong })).await.0, 403);
    assert_eq!(on.result(&wrong).await, state("pending"));
    let nothing = json!({ "code": wrong, "proof": {} });
    assert_eq!(on.page(&answer, &nothing).await, (403, refused()));
    assert_eq!(on.result(&wrong).await, state("refused"));
    assert_eq!(
        on.page(&format!("{own}/view"), &json!({ "code": wrong }))
            .await
            .0,
        403
    );

    assert_eq!(
        on.confirms(&code, 1).await,
        (200, json!({ "accepted": true }))
    );
    let decided = tokio::time::timeout(Duration::from_secs(10), waits.told).await;
    assert_eq!(decided.unwrap().unwrap().decision, Decided::Allow);
    assert_eq!(on.result(&code).await, state("accepted"));
    let sender = "SELECT d.sender_kind, d.sender_device_id FROM decisions d
        JOIN attention_requests a ON a.permission_request_id = d.permission_request_id";
    let from = Json::List(vec![Json::List(vec![
        Json::from("socket"),
        Json::from(on.device_id.as_str()),
    ])]);
    assert_eq!(on.home.read(sender), from);
    // A second real signature can't say the same command another way, nor is it asked of what is answered.
    assert_eq!(on.confirms(&opposite, 2).await, (403, refused()));
    assert_eq!(on.result(&opposite).await, state("refused"));
    assert!(on.asks(&action(3, "allow")).await.is_none());
    // What is said of it is its receipt's to say.
    let rewrite = |sql: &str| on.home.beside.execute(sql, []).unwrap();
    rewrite("UPDATE api_commands SET state = 'uncertain', result = NULL, error = '{}'");
    assert_eq!(on.result(&code).await, state("refused"));
    rewrite("DELETE FROM api_commands");
    assert_eq!(on.result(&code).await, state("pending"));
    on.identities.revoke(&on.device_id).await.unwrap();
    let given = json!({ "code": code });
    let gone = on.page(&format!("{own}/result"), &given).await;
    assert_eq!(gone, (403, refused()));
    on.listener.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_page_shows_what_the_workspace_has_and_only_what_was_offered_is_kept() {
    let (on, waits) = listening().await;
    let always = r#"{"command":"api.example.com","prefix":"make","kind":"","allow":["exact","prefix","kind"],"deny":["exact"]}"#;
    let offers = "UPDATE attention_requests SET payload = json_set(payload, '$.always', json(?1)) WHERE id = ?2";
    (on.home
        .beside
        .execute(offers, (always, &waits.attention_id)))
    .unwrap();
    let action = |decision: &str, always: &str| json!({ "commandId": command(9), "attentionId": waits.attention_id, "decision": decision, "always": always, "reason": "For\u{202e} this" });
    // Not offered for a denial, and nothing to be kept as.
    assert!(on.asks(&action("reject", "prefix")).await.is_none());
    assert!(on.asks(&action("allow", "kind")).await.is_none());
    let viewed = async |action: Value| {
        let code = on.asks(&action).await.unwrap();
        let given = json!({ "code": code });
        on.page("/v1/permission-approvals/view", &given).await.1
    };
    let mut view = viewed(action("allow", "prefix")).await;
    let asked = view["publicKey"].take();
    let shown = json!({
        "title": "make deploy", "command": "make deploy", "decision": "allow", "reason": "For\\u{202e} this",
        "scope": "prefix", "remembered": "make", "under": false, "publicKey": null,
    });
    assert_eq!(view, shown);
    assert_eq!(asked["rpId"], NAME);
    assert_eq!(asked["userVerification"], "required");
    let own = json!([{ "id": said(&on.key.id), "type": "public-key" }]);
    assert_eq!(asked["allowCredentials"], own);
    let view = viewed(action("reject", "exact")).await;
    assert_eq!(
        (&view["under"], &view["remembered"]),
        (&json!(true), &json!("api.example.com"))
    );
    // One waited out is answered by nothing.
    let code = on.asks(&action("allow", "exact")).await.unwrap();
    on.home.clock.advance(Duration::from_secs(90)).await;
    assert_eq!(on.result(&code).await, (403, refused()));
    drop(waits.told);
    on.listener.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_key_is_offered_for_the_administrator_to_install() {
    let (on, _waits) = listening().await;
    let (status, setup) = on.posts("/v1/approval-keys", &json!({}), None).await;
    assert_eq!(status, 200);
    let code = setup["path"].as_str().unwrap();
    let code = code.strip_prefix("/enroll-approval-key#").unwrap();
    let (_, options) = on
        .page("/v1/approval-keys/view", &json!({ "code": code }))
        .await;
    let options = &options["publicKey"];
    assert_eq!(options["user"]["displayName"], "Desktop");
    assert_eq!(options["user"]["id"], said(on.device_id.as_bytes()));
    let new = SecurityKey::new("another key they keep");
    let given = json!({ "code": code, "proof": new.registers(&options["challenge"], &on.origin) });
    let finished = on.page("/v1/approval-keys/export", &given).await;
    let manifest = json!({
        "version": 1, "homeId": WORKSPACE, "origin": on.origin,
        "credentials": [{ "deviceId": on.device_id, "credentialId": said(&new.id), "publicKey": said(&new.public_key()) }],
    });
    assert_eq!(finished, (200, manifest));
    assert_eq!(on.page("/v1/approval-keys/export", &given).await.0, 403);

    for (path, title) in [
        ("/approve-permission", "Confirm a permission"),
        ("/enroll-approval-key", "Set up a security key"),
    ] {
        let page = on
            .client
            .get(format!("{}{path}", on.origin))
            .send()
            .await
            .unwrap();
        assert_eq!(page.status().as_u16(), 200);
        let policy = page.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .to_owned();
        assert_eq!(page.headers()["x-frame-options"], "DENY");
        let nonce = policy.split("script-src 'nonce-").nth(1).unwrap();
        let nonce = nonce.split('\'').next().unwrap().to_owned();
        assert_eq!(nonce.len(), 24);
        let page = page.text().await.unwrap();
        assert!(page.contains(title) && !page.contains("{{"));
        assert_eq!(page.matches(&format!("nonce=\"{nonce}\"")).count(), 2);
    }
    on.listener.close().await;
}

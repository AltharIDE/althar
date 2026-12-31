//! The account over a cloud faked as its API answers (packages/runtime/tests/connections/cloudAccount.test.ts,
//! cloudAccountChanges.test.ts): a session whose tokens rotate as they are renewed, who is signed in, their picture, ways in,
//! places and deletion, and the refusals a test sets.

use std::collections::VecDeque;

use althar_kit::clock::SteppedClock;
use althar_rt_store::live::Live;
use althar_wire::generated::{
    CloudAccount as Shown, CloudEndedWhy, CloudPlaceVia, CloudProvider, CloudSignInMethod,
};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use futures_util::future::BoxFuture;
use reqwest::Method;
use ring::signature::{ED25519, UnparsedPublicKey};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::asking::Got;
use super::*;

/// The picture the cloud serves, as a PNG's first bytes.
const PNG: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const UNREACHABLE: &str =
    "Althar couldn’t reach Althar Cloud. Check your connection, and try again.";
const OFF: &str = "Althar accounts aren’t available yet.";

/// A call as the cloud got it.
#[derive(Clone, Debug)]
struct Asked {
    route: String,
    body: Value,
    bytes: usize,
    token: Option<String>,
}

/// When a call held is answered: as the cloud stands when it is let go, or as it stood when it came.
#[derive(Clone, Copy, PartialEq)]
enum HeldAt {
    Before,
    After,
}

struct State {
    calls: Vec<Asked>,
    /// What each poll is answered, in turn: `tokens`, or the reason it is refused. The last one stays.
    polls: VecDeque<&'static str>,
    /// Which pair of tokens is the session's now: access-N and refresh-N.
    turn: u32,
    signed_in: bool,
    /// What each renewal is refused with, as the cloud says it.
    renewal: Option<&'static str>,
    /// Every call is turned away as a session that ended.
    ended: bool,
    /// How many calls are turned away before the token is renewed.
    turned_down: u32,
    unreachable: bool,
    /// Every call on the person's session is answered with this, as a cloud failing says it.
    outage: Option<(u16, &'static str)>,
    /// The person proved it is them with their passkey lately.
    confirmed: bool,
    hold: Option<(&'static str, HeldAt, oneshot::Receiver<()>)>,
    me: Value,
    sessions: Vec<Value>,
}

fn answered(status: u16, body: &Value) -> Got {
    Got {
        status,
        content_type: "application/json".to_owned(),
        body: if body.is_null() {
            Vec::new()
        } else {
            body.to_string().into_bytes()
        },
    }
}

fn refuse(reason: &str) -> Got {
    answered(403, &json!({ "error": "refused", "reason": reason }))
}

impl State {
    fn tokens(&self) -> Got {
        let turn = self.turn;
        answered(
            200,
            &json!({ "accessToken": format!("access-{turn}"), "refreshToken": format!("refresh-{turn}"), "expiresIn": 600,
                "person": "act_1", "session": "ses_1", "device": "dev_1" }),
        )
    }

    fn token(&mut self, body: &Value) -> Got {
        if body["deviceCode"].is_string() {
            let answer = match self.polls.len() {
                1 => self.polls[0],
                _ => self.polls.pop_front().unwrap(),
            };
            if answer != "tokens" {
                return refuse(answer);
            }
            if self.signed_in {
                self.turn += 1;
            }
            self.signed_in = true;
            return self.tokens();
        }
        if let Some(reason) = self.renewal {
            return refuse(reason);
        }
        if body["refreshToken"] != format!("refresh-{}", self.turn) {
            return refuse("token_reused");
        }
        self.turn += 1;
        self.tokens()
    }

    fn answer(&mut self, call: Asked) -> Option<Got> {
        let (route, body, bytes) = (call.route.clone(), call.body.clone(), call.bytes);
        let token = call.token.clone();
        self.calls.push(call);
        if self.unreachable {
            return None;
        }
        let path = route.split_once(' ').unwrap().1;
        if let Some((status, reason)) = self.outage
            && path.starts_with("/api/me")
        {
            return Some(answered(
                status,
                &json!({ "error": "unavailable", "reason": reason }),
            ));
        }
        match path {
            "/api/device/code" => {
                return Some(answered(
                    200,
                    &json!({ "deviceCode": "made-up-device-code", "userCode": "KX4-27Q", "verificationUri": "https://cloud.test/device",
                        "verificationUriComplete": "https://cloud.test/device?code=KX4-27Q", "expiresIn": 600, "interval": 5 }),
                ));
            }
            "/api/token" => return Some(self.token(&body)),
            _ => {}
        }
        if let Some(id) = path.strip_prefix("/api/avatars/") {
            let mut got = answered(
                if self.me["avatar"] == id { 200 } else { 404 },
                &Value::Null,
            );
            got.content_type = "image/png; charset=binary".to_owned();
            got.body = PNG.to_vec();
            return Some(got);
        }
        if self.turned_down > 0 {
            self.turned_down -= 1;
            return Some(answered(401, &Value::Null));
        }
        if self.ended || token != Some(format!("access-{}", self.turn)) {
            return Some(answered(401, &Value::Null));
        }
        let done = answered(204, &Value::Null);
        Some(match route.as_str() {
            "GET /api/me" => answered(200, &self.me),
            "PATCH /api/me" => {
                let handle = body["handle"]
                    .as_str()
                    .map(|handle| handle.trim().to_lowercase());
                match handle.as_deref() {
                    Some("admin") => return Some(refuse("handle_taken")),
                    Some(handle) if handle.contains("--") => {
                        return Some(refuse("malformed_handle"));
                    }
                    Some(handle) => self.me["handle"] = json!(handle),
                    None => {}
                }
                if let Some(name) = body["name"].as_str() {
                    self.me["name"] = json!(name.trim());
                }
                let mut profile = self.me.clone();
                profile.as_object_mut().unwrap().remove("deletion");
                answered(200, &profile)
            }
            "PUT /api/me/avatar" if bytes == 0 => answered(422, &Value::Null),
            "PUT /api/me/avatar" => {
                self.me["avatar"] = json!(format!("avt_{}", self.calls.len()));
                answered(200, &json!({ "avatar": self.me["avatar"] }))
            }
            "DELETE /api/me/avatar" => {
                self.me["avatar"] = Value::Null;
                done
            }
            "GET /api/me/sign-in-methods" => {
                let at = "2026-12-02T09:00:00.000Z";
                answered(
                    200,
                    &json!({ "email": "mara@kestrel.dev",
                        "passkeys": [{ "credentialId": "cred_1", "name": "iCloud Keychain", "createdAt": at, "lastUsedAt": null }],
                        "providers": [{ "provider": "github", "linkedAt": at }, { "provider": "gitlab", "linkedAt": at }] }),
                )
            }
            "DELETE /api/me/passkeys/cred_1"
            | "DELETE /api/me/providers/github"
            | "POST /api/me/deletion" => {
                if !self.confirmed {
                    return Some(refuse("confirm_it_is_you"));
                }
                if route != "POST /api/me/deletion" {
                    return Some(done);
                }
                self.me["deletion"] = json!({ "requestedAt": "2026-10-06T10:00:00.000Z", "dueAt": "2026-11-05T10:00:00.000Z" });
                answered(200, &self.me["deletion"])
            }
            "DELETE /api/me/deletion" if self.me["deletion"].is_null() => refuse("not_found"),
            "DELETE /api/me/deletion" => {
                self.me["deletion"] = Value::Null;
                done
            }
            "POST /api/me/confirm/options" => answered(
                200,
                &json!({ "ceremony": "cer_1", "options": {}, "url": "https://cloud.test/confirm?ceremony=cer_1" }),
            ),
            "GET /api/me/sessions" => answered(200, &json!(self.sessions)),
            "DELETE /api/me/sessions/ses_2" => {
                self.sessions.retain(|place| place["id"] != "ses_2");
                done
            }
            "DELETE /api/me/sessions/ses_9" => refuse("not_found"),
            "DELETE /api/me/sessions/ses_1" | "POST /api/sign-out" => done,
            other => panic!("nothing answers {other}"),
        })
    }
}

/// What is kept, readable by the test.
#[derive(Default)]
struct Kept(Mutex<BTreeMap<String, String>>);

impl Kept {
    fn all(&self) -> BTreeMap<String, String> {
        self.0.lock().unwrap().clone()
    }

    fn names(&self) -> Vec<String> {
        self.all().into_keys().collect()
    }

    fn session(&self) -> Value {
        let kept = self.all();
        let kept = kept
            .get(SESSION)
            .map(|kept| serde_json::from_str(kept).unwrap());
        kept.unwrap_or_default()
    }
}

impl Secrets for Kept {
    fn set<'a>(
        &'a self,
        name: &'a str,
        value: Secret,
    ) -> BoxFuture<'a, Result<(), SecretsUnavailable>> {
        self.0
            .lock()
            .unwrap()
            .insert(name.to_owned(), value.told().to_owned());
        Box::pin(async { Ok(()) })
    }

    fn get<'a>(
        &'a self,
        name: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, SecretsUnavailable>> {
        let kept = self.all().remove(name).map(Secret::new);
        Box::pin(async { Ok(kept) })
    }

    fn remove<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<(), SecretsUnavailable>> {
        self.0.lock().unwrap().remove(name);
        Box::pin(async { Ok(()) })
    }
}

struct Home {
    account: CloudAccount,
    state: Arc<Mutex<State>>,
    kept: Arc<Kept>,
    opened: Arc<Mutex<Vec<String>>>,
    clock: SteppedClock,
    live: Live,
    _scope: Scope,
}

fn home_with(polls: &[&'static str], on: bool) -> Home {
    let place = |id: &str, via: &str, device: Value, method: &str, current: bool| {
        let at = "2026-12-02T09:00:00.000Z";
        json!({ "id": id, "via": via, "device": device, "method": method, "signedInAt": at, "lastSeenAt": at, "current": current })
    };
    let state = Arc::new(Mutex::new(State {
        calls: Vec::new(),
        polls: polls.iter().copied().collect(),
        turn: 1,
        signed_in: false,
        renewal: None,
        ended: false,
        turned_down: 0,
        unreachable: false,
        outage: None,
        confirmed: false,
        hold: None,
        me: json!({ "id": "act_1", "name": "Mara Okafor", "handle": "mara", "email": "mara@kestrel.dev", "avatar": null,
            "createdAt": "2026-12-01T09:00:00.000Z", "deletion": null }),
        sessions: vec![
            place("ses_1", "app", json!("Mara’s MacBook Pro"), "passkey", true),
            place("ses_2", "app", json!("build-box"), "saml", false),
            place("ses_3", "browser", Value::Null, "github", false),
        ],
    }));
    let cloud = state.clone();
    let asks: Asks = Arc::new(move |sent| {
        let cloud = cloud.clone();
        Box::pin(async move {
            let path = sent.url.strip_prefix("https://cloud.test").unwrap();
            let route = format!("{} {path}", sent.method);
            let (body, bytes) = match sent.body {
                Body::None => (Value::Null, 0),
                Body::Json(body) => (body, 0),
                Body::Bytes(bytes) => (Value::Null, bytes.len()),
            };
            let token = sent.token.map(|token| token.told().to_owned());
            let call = Asked {
                route,
                body,
                bytes,
                token,
            };
            let held = cloud
                .lock()
                .unwrap()
                .hold
                .take_if(|(route, ..)| *route == call.route);
            let answer = |call| cloud.lock().unwrap().answer(call);
            let Some((_, at, until)) = held else {
                return answer(call);
            };
            if at == HeldAt::Before {
                drop(until.await);
                return answer(call);
            }
            let answer = answer(call);
            drop(until.await);
            answer
        })
    });
    let clock = SteppedClock::at(1_796_000_000_000);
    let (background, scope) = (Background::new(clock.shared()), Scope::new());
    let (accounts, kept, live) = (Accounts::default(), Arc::<Kept>::default(), Live::new());
    accounts.turn(on);
    let opened = Arc::<Mutex<Vec<String>>>::default();
    let opens = opened.clone();
    let account = CloudAccount::begin(Parts {
        accounts,
        asks,
        origin: Some("https://cloud.test/".to_owned()),
        device_name: "Mara’s MacBook Pro".to_owned(),
        secrets: kept.clone(),
        live: live.clone(),
        open_page: Some(Arc::new(move |page| {
            opens.lock().unwrap().push(page.to_owned())
        })),
        background,
        scope: scope.child(),
    });
    Home {
        account,
        state,
        kept,
        opened,
        clock,
        live,
        _scope: scope,
    }
}

fn home() -> Home {
    home_with(&["tokens"], true)
}

/// Lets what goes on run as far as it can before the next move of the clock.
async fn settle() {
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
}

impl Home {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    async fn after(&self, seconds: u64) {
        self.clock.advance(Duration::from_secs(seconds)).await;
        settle().await;
    }

    fn stands(&self, flow_id: &str) -> Value {
        serde_json::to_value(self.account.sign_in_stands(flow_id)).unwrap()
    }

    /// Signed in, as the browser confirms the code.
    async fn signed_in(&self) {
        let (flow_id, _) = self.account.start().await;
        settle().await;
        self.after(5).await;
        assert_eq!(self.stands(&flow_id)["state"], "done");
    }

    fn calls(&self, route: &str) -> Vec<Asked> {
        let calls = self.state().calls.clone();
        calls
            .into_iter()
            .filter(|call| call.route == route)
            .collect()
    }

    fn tokens_of(&self, route: &str) -> Vec<String> {
        self.calls(route)
            .into_iter()
            .map(|call| call.token.unwrap_or_default())
            .collect()
    }

    fn renewals(&self) -> Vec<Asked> {
        let calls = self.calls("POST /api/token").into_iter();
        calls
            .filter(|call| call.body["refreshToken"].is_string())
            .collect()
    }

    fn polls(&self) -> usize {
        self.calls("POST /api/token").len() - self.renewals().len()
    }

    fn since(&self, count: usize) -> Vec<String> {
        self.state().calls[count..]
            .iter()
            .map(|call| call.route.clone())
            .collect()
    }

    fn count(&self) -> usize {
        self.state().calls.len()
    }

    /// The next call of a route held at the cloud until what this gives is let go of.
    fn hold(&self, route: &'static str, at: HeldAt) -> oneshot::Sender<()> {
        let (open, until) = oneshot::channel();
        self.state().hold = Some((route, at, until));
        open
    }

    async fn name(&self) -> Option<String> {
        self.account
            .account()
            .await
            .person
            .map(|person| person.name)
    }
}

fn why<T: std::fmt::Debug>(refused: Done<T>) -> Why {
    refused.unwrap_err().why
}

fn is_signed(call: &Asked, message: &str, key: &str) {
    let signature = URL_SAFE_NO_PAD
        .decode(call.body["signature"].as_str().unwrap())
        .unwrap();
    let key = UnparsedPublicKey::new(&ED25519, URL_SAFE_NO_PAD.decode(key).unwrap());
    key.verify(message.as_bytes(), &signature).unwrap();
}

#[tokio::test]
async fn signs_in_by_a_code_the_browser_confirms_each_poll_signed_by_the_key() {
    let home = home_with(&["authorization_pending", "tokens"], true);
    assert_eq!(home.account.account().await, Shown::default());
    let (flow_id, state) = home.account.start().await;
    assert!(flow_id.starts_with("cloud_") && flow_id.ends_with("_1"));
    assert_eq!(
        serde_json::to_value(state).unwrap(),
        json!({ "state": "starting" })
    );
    settle().await;
    let shown = home.stands(&flow_id);
    assert_eq!(shown["state"], "code");
    assert_eq!(shown["code"], "KX4-27Q");
    assert_eq!(shown["page"], "https://cloud.test/device");
    assert_eq!(
        *home.opened.lock().unwrap(),
        ["https://cloud.test/device?code=KX4-27Q"]
    );
    let asked = &home.calls("POST /api/device/code")[0].body;
    assert_eq!(asked["client"], "desktop");
    assert_eq!(asked["device"]["name"], "Mara’s MacBook Pro");
    let key = asked["device"]["publicKey"].as_str().unwrap();
    // Not yet: it waits its interval, and asks again.
    home.after(5).await;
    assert_eq!(home.stands(&flow_id)["state"], "code");
    home.after(5).await;
    let person = json!({ "id": "act_1", "name": "Mara Okafor", "email": "mara@kestrel.dev", "handle": "mara" });
    assert_eq!(
        home.stands(&flow_id),
        json!({ "state": "done", "person": person })
    );
    let polls = home.calls("POST /api/token");
    assert_eq!(polls.len(), 2);
    for poll in &polls {
        assert_eq!(
            poll.body["grantType"],
            "urn:ietf:params:oauth:grant-type:device_code"
        );
        is_signed(poll, "althar.cloud.device.v1\nmade-up-device-code", key);
    }
    // Who it is, asked with the session's token, and kept: the window reads it with no call to the cloud.
    assert_eq!(home.tokens_of("GET /api/me"), ["access-1"]);
    let before = home.count();
    let account = serde_json::to_value(home.account.account().await).unwrap();
    assert_eq!(account, json!({ "person": person }));
    assert_eq!(home.count(), before);
    assert_eq!(home.kept.names(), [DEVICE_KEY, SESSION]);
}

#[tokio::test]
async fn signs_in_again_on_the_same_key_and_signs_out_with_the_sessions_token() {
    let home = home();
    home.signed_in().await;
    home.signed_in().await;
    let begun = home.calls("POST /api/device/code");
    assert_eq!(
        begun[0].body["device"]["publicKey"],
        begun[1].body["device"]["publicKey"]
    );
    // The one before is ended at the cloud, by its id, on the new one's token.
    assert_eq!(
        home.tokens_of("DELETE /api/me/sessions/ses_1"),
        ["access-2"]
    );
    home.account.sign_out().await;
    assert_eq!(home.account.account().await, Shown::default());
    settle().await;
    assert_eq!(home.tokens_of("POST /api/sign-out"), ["access-2"]);
    // The device key stays, so this computer is the same device when it signs in again.
    assert_eq!(home.kept.names(), [DEVICE_KEY]);
}

#[tokio::test]
async fn a_sign_in_ends_as_the_cloud_says() {
    let ends = [
        ("access_denied", json!({ "state": "stopped" }), true),
        ("expired_token", json!({ "state": "expired" }), true),
        (
            "bad_signature",
            json!({ "state": "failed", "message": UNREACHABLE }),
            true,
        ),
        (
            "device_taken",
            json!({ "state": "failed", "message": "This computer was signed in to another Althar account before. Sign in again, and it signs in as new." }),
            false,
        ),
        (
            "device_revoked",
            json!({ "state": "failed", "message": "This computer was removed from your account. Sign in again, and it signs in as new." }),
            false,
        ),
    ];
    for (reason, says, keeps_key) in ends {
        let home = home_with(&[reason], true);
        let (flow_id, _) = home.account.start().await;
        settle().await;
        home.after(5).await;
        assert_eq!(home.stands(&flow_id), says);
        // A key that is another person's, or was removed, is made anew by the next sign-in.
        assert_eq!(home.kept.names().len(), usize::from(keeps_key), "{reason}");
    }
}

#[tokio::test]
async fn waits_longer_each_time_the_cloud_says_it_polls_too_soon() {
    let home = home_with(&["slow_down", "authorization_pending", "tokens"], true);
    let (flow_id, _) = home.account.start().await;
    settle().await;
    home.after(5).await;
    assert_eq!(home.polls(), 1);
    home.after(5).await;
    assert_eq!(home.polls(), 1);
    home.after(5).await;
    assert_eq!(home.polls(), 2);
    home.after(10).await;
    assert_eq!(home.stands(&flow_id)["state"], "done");
}

#[tokio::test]
async fn says_the_code_ran_out_once_its_time_passes_without_asking_again() {
    let home = home_with(&["authorization_pending"], true);
    let (flow_id, _) = home.account.start().await;
    settle().await;
    for _ in 0..120 {
        home.after(5).await;
    }
    assert_eq!(home.stands(&flow_id), json!({ "state": "expired" }));
    let polled = home.polls();
    home.after(60).await;
    assert_eq!(home.polls(), polled);
}

#[tokio::test]
async fn says_in_words_when_the_cloud_cant_be_reached() {
    let home = home();
    home.state().unreachable = true;
    let (flow_id, _) = home.account.start().await;
    settle().await;
    assert_eq!(
        home.stands(&flow_id),
        json!({ "state": "failed", "message": UNREACHABLE })
    );
}

#[tokio::test]
async fn stops_asking_once_cancelled_and_a_new_sign_in_stops_the_one_before() {
    let home = home_with(&["authorization_pending"], true);
    let (first, _) = home.account.start().await;
    settle().await;
    let (second, _) = home.account.start().await;
    settle().await;
    let left = json!({ "state": "failed", "message": "This sign-in was left." });
    assert_eq!(home.stands(&first), left);
    home.account.cancel(&second).await;
    home.after(30).await;
    assert_eq!(home.polls(), 0);
}

#[tokio::test]
async fn off_reaches_nothing_and_leaves_a_session_kept_from_before_as_it_was() {
    let home = home();
    home.signed_in().await;
    let (was, before) = (home.kept.all(), home.count());
    home.account.turn(false);
    assert_eq!(home.account.account().await, Shown::default());
    let (flow_id, state) = home.account.start().await;
    let off = json!({ "state": "failed", "message": OFF });
    assert_eq!(serde_json::to_value(state).unwrap(), off);
    assert_eq!(home.stands(&flow_id), off);
    let account = &home.account;
    assert_eq!(
        why(account.change_profile(Some("Mara"), None).await),
        Why::SignedOut
    );
    assert_eq!(why(account.places().await), Why::SignedOut);
    assert_eq!(
        why(account.schedule_deletion(Some("act_1")).await),
        Why::SignedOut
    );
    let refused = account.authorized("/relay/pass", Method::POST, None).await;
    assert_eq!(refused.unwrap_err().reason.as_deref(), Some("signed_out"));
    account.sign_out().await;
    account.put_ending_aside().await;
    home.after(60 * 60).await;
    assert_eq!(home.count(), before);
    assert_eq!(home.kept.all(), was);
    // On again: the same session, its token renewed as an hour has gone, and who it is read again at once.
    account.turn(true);
    settle().await;
    assert_eq!(home.name().await.as_deref(), Some("Mara Okafor"));
    assert_eq!(home.since(before), ["POST /api/token", "GET /api/me"]);
}

#[tokio::test]
async fn keeps_nothing_of_an_answer_that_comes_after_it_is_turned_off() {
    let home = home();
    home.signed_in().await;
    let answer = home.hold("GET /api/me", HeldAt::Before);
    home.state().me["name"] = json!("Mara O.");
    home.state().me["avatar"] = json!("av_2");
    home.after(15 * 60).await;
    let was = home.kept.all();
    let before = home.count();
    home.account.turn(false);
    drop(answer);
    settle().await;
    assert_eq!(home.kept.all(), was);
    // The call held came as it was let go; nothing after it, its picture neither.
    assert_eq!(home.since(before), ["GET /api/me"]);
    home.account.turn(true);
    settle().await;
    assert_eq!(home.name().await.as_deref(), Some("Mara O."));
    assert_eq!(
        home.since(before + 1),
        ["GET /api/me", "GET /api/avatars/av_2"]
    );
}

#[tokio::test]
async fn keeps_a_renewal_the_cloud_took_as_it_was_turned_off_though_whoever_asked_stopped_waiting()
{
    let home = home();
    home.signed_in().await;
    home.after(11 * 60).await;
    let answer = home.hold("POST /api/token", HeldAt::Before);
    let account = home.account.clone();
    let asking = tokio::spawn(async move {
        account
            .authorized("/me/computers/home_1/relay-pass", Method::POST, None)
            .await
    });
    settle().await;
    home.account.turn(false);
    asking.abort();
    let before = home.count();
    drop(answer);
    settle().await;
    // The cloud rotated the refresh token: the new pair is kept, and the pass isn't asked for.
    let kept = home.kept.session();
    assert_eq!(kept["accessToken"], "access-2");
    assert_eq!(kept["refreshToken"], "refresh-2");
    assert_eq!(home.since(before), ["POST /api/token"]);
    home.account.turn(true);
    settle().await;
    assert_eq!(home.tokens_of("GET /api/me").last().unwrap(), "access-2");
}

#[tokio::test]
async fn starts_off_unless_turned_on_and_stops_a_sign_in_under_way_as_it_goes_off() {
    let home = home_with(&["authorization_pending"], false);
    home.account.start().await;
    home.after(30).await;
    assert_eq!(home.count(), 0);
    home.account.turn(true);
    let (flow_id, _) = home.account.start().await;
    settle().await;
    assert_eq!(home.stands(&flow_id)["state"], "code");
    home.account.turn(false);
    home.after(30).await;
    assert_eq!(home.polls(), 0);
    assert_eq!(home.kept.names(), [DEVICE_KEY]);
}

#[tokio::test]
async fn renews_a_token_about_to_end_once_signed_by_the_key() {
    let home = home();
    home.signed_in().await;
    // Ten minutes on, the access token has ended: two calls at once renew it once between them.
    home.after(10 * 60).await;
    let (ways, places) = tokio::join!(home.account.ways(), home.account.places());
    assert_eq!(
        (ways.unwrap().passkeys.len(), places.unwrap().len()),
        (1, 3)
    );
    let renewed = home.renewals();
    assert_eq!(renewed.len(), 1);
    assert_eq!(renewed[0].body["grantType"], "refresh_token");
    let begun = home.calls("POST /api/device/code");
    let key = begun[0].body["device"]["publicKey"].as_str().unwrap();
    is_signed(&renewed[0], "althar.cloud.refresh.v1\nrefresh-1", key);
    assert_eq!(home.tokens_of("GET /api/me/sessions"), ["access-2"]);
    assert_eq!(home.kept.session()["refreshToken"], "refresh-2");
}

#[tokio::test]
async fn signed_out_from_elsewhere_says_so_and_forgets_the_session_and_the_key() {
    let home = home();
    home.signed_in().await;
    home.state().renewal = Some("session_ended");
    home.after(10 * 60).await;
    assert_eq!(why(home.account.places().await), Why::SignedOut);
    let shown = home.account.account().await;
    assert!(shown.person.is_none());
    let ended = shown.ended.unwrap();
    assert_eq!((ended.why, ended.aside), (CloudEndedWhy::Elsewhere, false));
    assert_eq!(ended.person.handle.as_deref(), Some("mara"));
    assert_eq!(home.kept.names(), [ENDED]);
    home.account.put_ending_aside().await;
    assert!(home.account.account().await.ended.unwrap().aside);
    home.state().renewal = None;
    home.signed_in().await;
    assert!(home.account.account().await.ended.is_none());
}

#[tokio::test]
async fn finds_out_on_its_own_every_quarter_of_an_hour_that_the_sign_in_ran_out() {
    let home = home();
    home.signed_in().await;
    let events = home.live.listen();
    // Still signed in: who they are is read again, and nothing changed, so the window isn't told.
    home.after(15 * 60).await;
    assert_eq!(home.calls("GET /api/me").len(), 2);
    assert!(events.is_empty());
    home.state().renewal = Some("token_expired");
    home.after(15 * 60).await;
    assert_eq!(
        home.account.account().await.ended.unwrap().why,
        CloudEndedWhy::RanOut
    );
    assert_eq!(events.take().await.ok(), Some(LiveEvent::CloudAccount));
    assert!(events.is_empty());
}

#[tokio::test]
async fn a_token_turned_down_is_renewed_and_the_call_made_again() {
    let home = home();
    home.signed_in().await;
    home.state().turned_down = 1;
    assert_eq!(home.account.places().await.unwrap().len(), 3);
    assert_eq!(home.renewals().len(), 1);
    assert_eq!(
        home.tokens_of("GET /api/me/sessions"),
        ["access-1", "access-2"]
    );
}

#[tokio::test]
async fn changes_the_name_and_the_handle_and_says_which_was_taken() {
    let home = home();
    home.signed_in().await;
    let taken = home
        .account
        .change_profile(None, Some(" Admin "))
        .await
        .unwrap_err();
    assert_eq!(
        (taken.why, taken.handle.as_deref()),
        (Why::HandleTaken, Some("admin"))
    );
    assert_eq!(
        why(home.account.change_profile(None, Some("mara--o")).await),
        Why::HandleMalformed
    );
    let person = home
        .account
        .change_profile(Some("Mara O."), Some("mara-o"))
        .await
        .unwrap();
    assert_eq!(
        (person.name.as_str(), person.handle.as_deref()),
        ("Mara O.", Some("mara-o"))
    );
    assert_eq!(home.account.account().await.person, Some(person));
    assert_eq!(home.kept.session()["person"]["handle"], "mara-o");
}

#[tokio::test]
async fn sends_a_picture_as_it_is_shows_it_as_the_cloud_serves_it_and_removes_it() {
    let home = home();
    home.signed_in().await;
    assert_eq!(
        why(home.account.set_picture(Vec::new()).await),
        Why::PictureUnreadable
    );
    let person = home.account.set_picture(vec![1, 2, 3]).await.unwrap();
    assert_eq!(home.calls("PUT /api/me/avatar").last().unwrap().bytes, 3);
    let picture = format!("data:image/png;base64,{}", STANDARD.encode(PNG));
    assert_eq!(person.picture.as_ref(), Some(&picture));
    assert_eq!(home.account.account().await.person, Some(person));
    assert!(
        home.account
            .remove_picture()
            .await
            .unwrap()
            .picture
            .is_none()
    );
    assert!(
        home.account
            .account()
            .await
            .person
            .unwrap()
            .picture
            .is_none()
    );
}

#[tokio::test]
async fn lists_the_ways_in_and_the_places_leaving_out_what_this_release_cant_name() {
    let home = home();
    home.signed_in().await;
    let ways = serde_json::to_value(home.account.ways().await.unwrap()).unwrap();
    let at = "2026-12-02T09:00:00.000Z";
    let expected = json!({ "email": "mara@kestrel.dev", "passkeys": [{ "id": "cred_1", "name": "iCloud Keychain", "addedAt": at }],
        "providers": [{ "provider": "github", "linkedAt": at }], "addPasskey": "https://cloud.test/passkeys/new" });
    assert_eq!(ways, expected);
    let places = home.account.places().await.unwrap();
    assert!(places[0].here && places[0].method == Some(CloudSignInMethod::Passkey));
    assert_eq!(
        (places[1].device.as_deref(), &places[1].method),
        (Some("build-box"), &None)
    );
    assert_eq!(
        (&places[2].via, &places[2].device),
        (&CloudPlaceVia::Browser, &None)
    );
}

#[tokio::test]
async fn signs_out_elsewhere_and_here_signs_this_computer_out() {
    let home = home();
    home.signed_in().await;
    home.account.end_place("ses_2").await.unwrap();
    let places = home.account.places().await.unwrap();
    assert_eq!(
        places
            .iter()
            .map(|place| place.id.as_str())
            .collect::<Vec<_>>(),
        ["ses_1", "ses_3"]
    );
    // One already ended is as asked.
    home.account.end_place("ses_9").await.unwrap();
    home.account.end_place("ses_1").await.unwrap();
    assert_eq!(home.account.account().await, Shown::default());
    settle().await;
    assert_eq!(home.calls("POST /api/sign-out").len(), 1);
}

#[tokio::test]
async fn asks_for_proof_before_the_riskiest_changes_and_deletes_or_not() {
    let home = home();
    home.signed_in().await;
    let account = &home.account;
    let act = Some("act_1");
    assert_eq!(why(account.schedule_deletion(act).await), Why::Confirm);
    assert_eq!(
        why(account.remove_passkey("cred_1", None).await),
        Why::Confirm
    );
    let page = "https://cloud.test/confirm?ceremony=cer_1";
    assert_eq!(account.confirm().await.unwrap(), page);
    assert_eq!(home.opened.lock().unwrap().last().unwrap(), page);
    home.state().confirmed = true;
    account
        .unlink_provider(CloudProvider::Github, None)
        .await
        .unwrap();
    let due = "2026-11-05T10:00:00.000Z";
    assert_eq!(account.schedule_deletion(act).await.unwrap(), due);
    // A name changed meanwhile keeps the deletion, which the cloud's answer to it doesn't say.
    account.change_profile(Some("Mara"), None).await.unwrap();
    let person = account.account().await.person.unwrap();
    assert_eq!(person.deletion.unwrap().due_at, due);
    account.cancel_deletion().await.unwrap();
    assert!(account.account().await.person.unwrap().deletion.is_none());
    // Nothing to cancel any more is as asked.
    account.cancel_deletion().await.unwrap();
}

#[tokio::test]
async fn a_new_sign_in_or_a_sign_out_moves_the_session_and_a_renewal_or_an_edit_leaves_it() {
    let home = home();
    let out = home.account.session();
    home.signed_in().await;
    let first = home.account.session();
    assert_ne!(first, out);
    home.after(10 * 60).await;
    home.account
        .authorized("/me/sessions", Method::GET, None)
        .await
        .unwrap();
    assert_eq!(home.renewals().len(), 1);
    home.account
        .change_profile(Some("Mara"), None)
        .await
        .unwrap();
    assert_eq!(home.account.session(), first);
    home.signed_in().await;
    let second = home.account.session();
    assert_ne!(second, first);
    home.account.sign_out().await;
    assert_ne!(home.account.session(), second);
}

#[tokio::test]
async fn gives_the_rest_of_the_runtime_a_call_on_the_session() {
    let home = home();
    let asked = || home.account.authorized("/me/sessions", Method::GET, None);
    let refused = |reason: Option<&str>, status| NotDone {
        reason: reason.map(str::to_owned),
        status,
    };
    assert_eq!(asked().await, Err(refused(Some("signed_out"), None)));
    home.signed_in().await;
    home.after(10 * 60).await;
    assert!(asked().await.unwrap().is_array());
    assert_eq!(home.tokens_of("GET /api/me/sessions"), ["access-2"]);
    let deletes = home
        .account
        .authorized("/me/deletion", Method::POST, None)
        .await;
    assert_eq!(deletes, Err(refused(Some("confirm_it_is_you"), Some(403))));
    home.state().unreachable = true;
    assert_eq!(asked().await, Err(refused(None, None)));
    home.state().unreachable = false;
    // A cloud failing with a reason of its own still says it failed, by its status.
    home.state().outage = Some((503, "service_unavailable"));
    assert_eq!(
        asked().await,
        Err(refused(Some("service_unavailable"), Some(503)))
    );
    assert_eq!(why(home.account.places().await), Why::Unreachable);
    home.state().outage = None;
    home.state().ended = true;
    home.state().renewal = Some("session_ended");
    assert_eq!(asked().await, Err(refused(Some("signed_out"), None)));
    assert_eq!(
        home.account.account().await.ended.unwrap().why,
        CloudEndedWhy::Elsewhere
    );
}

#[tokio::test]
async fn signs_out_at_once_unreached_or_slow_and_ends_the_session_behind_it() {
    let home = home();
    home.signed_in().await;
    home.after(10 * 60).await;
    let slow = home.hold("POST /api/sign-out", HeldAt::Before);
    home.account.sign_out().await;
    assert_eq!(home.account.account().await, Shown::default());
    assert_eq!(home.kept.names(), [DEVICE_KEY]);
    settle().await;
    drop(slow);
    settle().await;
    assert_eq!(home.tokens_of("POST /api/sign-out"), ["access-2"]);
    home.signed_in().await;
    home.state().unreachable = true;
    home.account.sign_out().await;
    assert_eq!(home.account.account().await, Shown::default());
    assert_eq!(home.kept.names(), [DEVICE_KEY]);
}

#[tokio::test]
async fn signs_out_without_waiting_on_a_renewal_which_then_keeps_nothing() {
    let home = home();
    home.signed_in().await;
    home.after(10 * 60).await;
    let slow = home.hold("POST /api/token", HeldAt::Before);
    let account = home.account.clone();
    let reading = tokio::spawn(async move { account.places().await });
    settle().await;
    home.account.sign_out().await;
    assert_eq!(home.kept.names(), [DEVICE_KEY]);
    drop(slow);
    assert_eq!(why(reading.await.unwrap()), Why::SignedOut);
    settle().await;
    // Kept nowhere here, nothing said to have ended elsewhere, and ended at the cloud with its new token.
    assert_eq!(home.kept.names(), [DEVICE_KEY]);
    assert_eq!(home.tokens_of("POST /api/sign-out"), ["access-2"]);
}

#[tokio::test]
async fn a_call_turned_down_after_another_account_signed_in_ends_nothing() {
    let home = home();
    home.signed_in().await;
    home.state().confirmed = true;
    // Deleting, slowly: the cloud reads it only after the browser signed this computer in to Lena's account.
    let slow = home.hold("POST /api/me/deletion", HeldAt::Before);
    let account = home.account.clone();
    let deleting = tokio::spawn(async move { account.schedule_deletion(Some("act_1")).await });
    settle().await;
    home.state().me["id"] = json!("act_2");
    home.state().me["name"] = json!("Lena Brandt");
    home.signed_in().await;
    drop(slow);
    assert_eq!(why(deleting.await.unwrap()), Why::AnotherAccount);
    assert!(home.renewals().is_empty());
    assert_eq!(home.calls("POST /api/me/deletion").len(), 1);
    assert!(home.state().me["deletion"].is_null());
    assert_eq!(home.name().await.as_deref(), Some("Lena Brandt"));
    assert_eq!(home.kept.session()["refreshToken"], "refresh-2");
    // Asked of Mara's account now, nothing is asked of the cloud.
    let (account, act, before) = (&home.account, Some("act_1"), home.count());
    assert_eq!(
        why(account.schedule_deletion(act).await),
        Why::AnotherAccount
    );
    assert_eq!(
        why(account.remove_passkey("cred_1", act).await),
        Why::AnotherAccount
    );
    let unlinked = account.unlink_provider(CloudProvider::Github, act).await;
    assert_eq!(why(unlinked), Why::AnotherAccount);
    assert_eq!(home.count(), before);
}

#[tokio::test]
async fn a_call_turned_down_after_the_same_person_signed_in_again_goes_on() {
    let home = home();
    home.signed_in().await;
    let slow = home.hold("GET /api/me/sessions", HeldAt::Before);
    let account = home.account.clone();
    let reading = tokio::spawn(async move { account.places().await });
    settle().await;
    home.signed_in().await;
    drop(slow);
    assert_eq!(reading.await.unwrap().unwrap().len(), 3);
    assert!(home.renewals().is_empty());
    assert_eq!(
        home.tokens_of("GET /api/me/sessions"),
        ["access-1", "access-2"]
    );
}

#[tokio::test]
async fn who_they_are_read_before_a_deletion_is_cancelled_doesnt_bring_it_back() {
    let home = home();
    home.signed_in().await;
    home.state().confirmed = true;
    home.account.schedule_deletion(Some("act_1")).await.unwrap();
    let late = home.hold("GET /api/me", HeldAt::After);
    home.after(15 * 60).await;
    home.account.cancel_deletion().await.unwrap();
    drop(late);
    settle().await;
    assert!(
        home.account
            .account()
            .await
            .person
            .unwrap()
            .deletion
            .is_none()
    );
    // Read again with nothing written meanwhile, it is kept as the cloud says.
    home.state().me["name"] = json!("Mara O.");
    home.after(15 * 60).await;
    assert_eq!(home.name().await.as_deref(), Some("Mara O."));
}

#[tokio::test]
async fn says_each_change_to_the_rest_of_the_runtime_as_it_tells_the_window() {
    let home = home();
    let heard = home.account.changes();
    home.signed_in().await;
    assert_eq!(heard.len(), 1);
    home.state().ended = true;
    home.state().renewal = Some("session_ended");
    home.account
        .authorized("/me/sessions", Method::GET, None)
        .await
        .unwrap_err();
    assert_eq!(heard.len(), 2);
    home.state().ended = false;
    home.state().renewal = None;
    home.signed_in().await;
    home.account.sign_out().await;
    assert_eq!(heard.len(), 4);
}

#[tokio::test]
async fn unreached_it_says_so_and_stays_signed_in() {
    let home = home();
    home.signed_in().await;
    home.state().unreachable = true;
    assert_eq!(why(home.account.places().await), Why::Unreachable);
    home.after(10 * 60).await;
    assert_eq!(why(home.account.ways().await), Why::Unreachable);
    assert_eq!(home.name().await.as_deref(), Some("Mara Okafor"));
}

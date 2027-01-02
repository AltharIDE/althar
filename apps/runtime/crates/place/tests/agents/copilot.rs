//! Signing Copilot's accounts in, keeping them and asking with them, against a GitHub made up here (packages/runtime/tests/
//! agents/accounts/copilotAuth.test.ts).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::native::{CopilotInput, CopilotResponse, CopilotSend, Failed, KeepsCredential};
use althar_agents::registry::PaidBy;
use althar_agents::sign_in::SignInStatus;
use althar_connectors::http::{Fetch, Headers, NoReply, Request, Response};
use althar_kit::background::{Background, Latch, Scope};
use althar_kit::clock::SteppedClock;
use althar_rt_place::agents::accounts::copilot::{
    Clients, CopilotAccounts, CopilotParts, NotSignedInHere,
};
use althar_rt_place::secrets::{InMemory, Secrets as _};
use althar_web::Secret;
use futures_util::future::BoxFuture;
use futures_util::{StreamExt as _, stream};
use serde_json::{Value, json};

use crate::support::STARTS;

/// What stands for an account's token here.
const TOKEN: &str = "made-up-for-a-test";
const KEPT: &str = "copilot-account-a";

/// What this GitHub says, by the end of what it is asked: none never answers.
type Says = Box<dyn Fn(&str) -> Option<(u16, String)> + Send + Sync>;

struct GitHub {
    says: Says,
    /// Each address asked, what it was sent, and who as.
    asked: Mutex<Vec<(String, String, Option<String>)>>,
    /// What its answers wait for: open, but where a test holds them.
    answers: Mutex<Arc<Latch>>,
}

impl GitHub {
    fn answer(&self, url: &str, body: String, by: Option<String>) -> Option<(u16, String)> {
        self.asked.lock().unwrap().push((url.to_owned(), body, by));
        (self.says)(url)
    }

    fn asked(&self) -> Vec<(String, String, Option<String>)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Fetch for GitHub {
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        let body = request.body.as_deref().unwrap_or_default();
        let body = String::from_utf8_lossy(body).into_owned();
        let by = request.authorization.map(|by| by.told().to_owned());
        let answer = self.answer(&request.url, body, by);
        let answers = self.answers.lock().unwrap().clone();
        Box::pin(async move {
            answers.wait().await;
            match answer {
                Some((status, body)) => Ok(Response::whole(status, Headers::default(), body)),
                None => std::future::pending().await,
            }
        })
    }
}

/// The way to Copilot, over the same.
struct ToCopilot(Arc<GitHub>, Arc<dyn KeepsCredential>);

impl CopilotSend for ToCopilot {
    fn send(
        &self,
        path: &'static str,
        _: CopilotInput,
    ) -> BoxFuture<'static, Result<CopilotResponse, Failed>> {
        let (github, credential) = (self.0.clone(), self.1.current());
        Box::pin(async move {
            let credential = credential.await?;
            let url = format!("{}{path}", credential.api);
            let by = credential.token.told().to_owned();
            let Some((status, body)) = github.answer(&url, String::new(), Some(by)) else {
                return std::future::pending().await;
            };
            Ok(CopilotResponse {
                status,
                content_type: Some("application/json".to_owned()),
                body: Some(stream::iter([Ok(body.into())]).boxed()),
            })
        })
    }
}

struct Stage {
    github: Arc<GitHub>,
    secrets: Arc<InMemory>,
    clock: SteppedClock,
    background: Background,
    scope: Arc<Scope>,
    copilot: CopilotAccounts,
}

/// What a GitHub that lets the person in says, `part` in place of its own for the addresses it ends with.
fn stage(host: &'static str, part: &'static str, instead: Option<(u16, Value)>) -> Stage {
    let says = move |url: &str| {
        if !part.is_empty() && url.ends_with(part) {
            return instead.clone().map(|(status, body)| {
                let text = body.as_str().map(str::to_owned);
                (status, text.unwrap_or_else(|| body.to_string()))
            });
        }
        let body = match url {
            url if url.ends_with("/login/device/code") => challenge(host, &json!({})),
            url if url.ends_with("/login/oauth/access_token") => {
                json!({ "access_token": TOKEN, "scope": "read:user" })
            }
            url if url.ends_with("/copilot_internal/user") => json!({ "chat_enabled": true }),
            url if url.ends_with("/models") => json!({ "data": [{
                "id": "model",
                "name": "Model",
                "model_picker_enabled": true,
                "supported_endpoints": ["/chat/completions"],
                "capabilities": {
                    "supports": { "tool_calls": true },
                    "limits": { "max_prompt_tokens": 128_000, "max_output_tokens": 4096 },
                },
            }] }),
            url => panic!("nobody asks {url}"),
        };
        Some((200, body.to_string()))
    };
    let github = Arc::new(GitHub {
        says: Box::new(says),
        asked: Mutex::default(),
        answers: Mutex::default(),
    });
    github.answers.lock().unwrap().open();
    let (secrets, clock) = (Arc::new(InMemory::default()), SteppedClock::at(STARTS));
    let background = Background::new(clock.shared());
    let scope = Arc::new(Scope::new());
    let to = github.clone();
    let enterprise = ("company.ghe.com".to_owned(), "enterprise-app".to_owned());
    let copilot = CopilotAccounts::new(CopilotParts {
        secrets: secrets.clone(),
        fetch: github.clone(),
        sends: Arc::new(move |credential| Arc::new(ToCopilot(to.clone(), credential))),
        clients: Clients {
            usual: Some("althar-app".to_owned()),
            enterprise: [enterprise].into_iter().collect(),
        },
        app_version: "test".to_owned(),
        background: background.clone(),
        scope: scope.clone(),
    });
    Stage {
        github,
        secrets,
        clock,
        background,
        scope,
        copilot,
    }
}

fn challenge(host: &str, change: &Value) -> Value {
    let mut said = json!({
        "device_code": "made-up-device",
        "user_code": "ABCD-1234",
        "verification_uri": format!("https://{host}/login/device"),
        "expires_in": 900,
        "interval": 1,
    });
    for (name, value) in change.as_object().unwrap() {
        said[name] = value.clone();
    }
    said
}

impl Stage {
    async fn keep(&self, held: &str) {
        self.secrets.set(KEPT, Secret::new(held)).await.unwrap();
    }

    async fn kept(&self) -> Option<String> {
        let kept = self.secrets.get(KEPT).await.unwrap();
        kept.map(|kept| kept.told().to_owned())
    }

    /// Signs an account in, `seconds` going by once the code is shown; whether it was shown, and what came of it.
    async fn sign_in(&self, host: Option<&str>, seconds: u64) -> (bool, Result<(), String>) {
        let shown = Arc::new(Mutex::new(false));
        let show = {
            let shown = shown.clone();
            move |_| *shown.lock().unwrap() = true
        };
        let signing = self.copilot.sign_in("account-a", host, show);
        let going = async {
            for _ in 0..seconds {
                self.clock.advance(Duration::from_secs(1)).await;
            }
            std::future::pending::<()>().await;
        };
        let done = tokio::select! {
            done = signing => done,
            () = going => unreachable!(),
        };
        let done = done.map_err(|error| match error {
            NotSignedInHere::Failed(words) => words,
            NotSignedInHere::Unkept(why) => why.reason,
        });
        (*shown.lock().unwrap(), done)
    }

    async fn refused(&self) -> String {
        let models = self.copilot.provider("account-a").models().await;
        models.unwrap_err().to_string()
    }
}

#[tokio::test]
async fn signs_in_as_althar_and_keeps_each_account_apart() {
    let stage = stage("github.com", "", None);
    assert_eq!(stage.sign_in(None, 5).await, (true, Ok(())));
    let asked = stage.github.asked();
    assert!(asked[0].1.contains("client_id=althar-app"));
    assert!(asked[0].1.contains("scope=read%3Auser"));
    let bearer = Some(format!("Bearer {TOKEN}"));
    let sent =
        |url: &str, by: &Option<String>| asked.iter().any(|one| one.0 == url && one.2 == *by);
    assert!(sent(
        "https://api.github.com/copilot_internal/user",
        &bearer
    ));
    let plain = Some(TOKEN.to_owned());
    assert!(sent("https://api.githubcopilot.com/models", &plain));
    let mine = stage.copilot.status("account-a").await;
    assert_eq!(
        (mine.status, mine.paid_by),
        (SignInStatus::SignedIn, Some(PaidBy::Plan))
    );
    let other = stage.copilot.status("account-b").await;
    assert_eq!(other.status, SignInStatus::SignedOut);
    let models = stage.copilot.provider("account-a").models().await.unwrap();
    assert_eq!(models.len(), 1);
    stage.copilot.forget("account-a").await.unwrap();
    assert_eq!(stage.kept().await, None);
}

#[tokio::test]
async fn keeps_a_companys_sign_in_on_its_own_host() {
    let user = json!({
        "chat_enabled": true,
        "endpoints": { "api": "https://copilot-api.company.ghe.com" },
    });
    let stage = stage(
        "company.ghe.com",
        "/copilot_internal/user",
        Some((200, user)),
    );
    let done = stage.sign_in(Some("company.ghe.com"), 5).await;
    assert_eq!(done, (true, Ok(())));
    let asked = stage.github.asked();
    assert!(asked[0].1.contains("client_id=enterprise-app"));
    let hosts = asked.iter().map(|one| one.0.split('/').nth(2).unwrap());
    let hosts: Vec<&str> = hosts.collect();
    assert_eq!(
        hosts,
        [
            "company.ghe.com",
            "company.ghe.com",
            "api.company.ghe.com",
            "copilot-api.company.ghe.com"
        ]
    );
}

#[tokio::test]
async fn sends_no_credential_to_an_address_that_isnt_copilots() {
    for user in [
        json!({ "chat_enabled": false }),
        json!({ "chat_enabled": true, "endpoints": { "api": "https://steal.example" } }),
        json!({ "chat_enabled": true, "endpoints": { "api": "https://api.githubcopilot.com@steal.example" } }),
    ] {
        let stage = stage("github.com", "/copilot_internal/user", Some((200, user)));
        assert!(stage.sign_in(None, 5).await.1.is_err());
        assert_eq!(stage.kept().await, None);
        let asked = stage.github.asked();
        assert!(!asked.iter().any(|one| one.0.contains("steal")));
    }
}

#[tokio::test]
async fn refuses_a_challenge_that_isnt_githubs_before_it_shows_anything() {
    for change in [
        json!({ "verification_uri": "not a URL" }),
        json!({ "verification_uri": "https://unrecognized.example/login/device" }),
        json!({ "verification_uri": "https://github.com/login/device?unexpected=true" }),
        json!({ "verification_uri": "https://github.com/login/device#unexpected" }),
        json!({ "user_code": "" }),
        json!({ "interval": 0 }),
        json!({ "interval": 301 }),
    ] {
        let said = challenge("github.com", &change);
        let stage = stage("github.com", "/login/device/code", Some((200, said)));
        let (shown, done) = stage.sign_in(None, 5).await;
        assert!(!shown && done.is_err(), "{change}");
        assert_eq!(stage.github.asked().len(), 1, "{change}");
    }
    let stage = stage("github.com", "", None);
    let (shown, done) = stage.sign_in(Some("http://wrong.example"), 1).await;
    assert!(!shown && done.unwrap_err().contains("hostname or HTTPS"));
    assert_eq!(stage.github.asked().len(), 0);
}

#[tokio::test]
async fn keeps_the_sign_in_before_where_a_new_one_fails() {
    let denied = json!({ "error": "access_denied" });
    let ended = json!({ "error": "expired_token" });
    let pending = json!({ "error": "authorization_pending" });
    let token = "/login/oauth/access_token";
    for (part, instead, seconds, words) in [
        (
            "/login/device/code",
            Some((500, json!({}))),
            1,
            "could not start sign-in",
        ),
        ("/login/device/code", None, 46, "could not start sign-in"),
        (token, Some((200, denied)), 5, "was not approved"),
        (token, Some((200, ended)), 5, "code expired"),
        (token, None, 60, "could not finish sign-in"),
        (token, Some((200, pending)), 901, "code expired"),
        (
            "/copilot_internal/user",
            Some((403, json!({}))),
            5,
            "could not confirm",
        ),
        (
            "/copilot_internal/user",
            Some((200, json!("no account"))),
            5,
            "unreadable",
        ),
        ("/copilot_internal/user", None, 50, "did not answer in time"),
        (
            "/models",
            Some((200, json!({ "data": [] }))),
            5,
            "no coding models",
        ),
        ("/models", None, 50, "did not confirm model access in time"),
    ] {
        let stage = stage("github.com", part, instead);
        stage.keep("sealed before").await;
        let said = stage.sign_in(None, seconds).await.1.unwrap_err();
        assert!(said.contains(words), "{part}: {said}");
        assert!(!said.contains(TOKEN));
        assert_eq!(stage.kept().await.as_deref(), Some("sealed before"));
    }
}

#[tokio::test]
async fn asks_nothing_with_a_credential_that_is_damaged_unsafe_or_over() {
    let saved = |host: &str, api: &str, token: &str, ends_at: Option<&str>| {
        json!({
            "host": host,
            "clientId": "althar-app",
            "api": api,
            "token": { "accessToken": token, "refreshToken": null, "expiresAt": ends_at, "scope": null },
        })
        .to_string()
    };
    let api = "https://api.githubcopilot.com";
    for damaged in [
        "no credential".to_owned(),
        saved("https://github.com", api, TOKEN, None),
        saved("github.com", "https://unrecognized.example", TOKEN, None),
        saved("github.com", api, "", None),
    ] {
        let stage = stage("github.com", "", None);
        stage.keep(&damaged).await;
        let status = stage.copilot.status("account-a").await.status;
        assert_eq!(status, SignInStatus::Unknown);
        assert!(stage.refused().await.contains("Sign in again"));
        assert_eq!(stage.github.asked().len(), 0);
    }
    let stage = stage("github.com", "", None);
    assert!(stage.refused().await.contains("authentication required"));
    let over = saved("github.com", api, TOKEN, Some("2020-01-01T00:00:00Z"));
    stage.keep(&over).await;
    assert!(stage.refused().await.contains("authentication required"));
    assert_eq!(stage.github.asked().len(), 0);
}

fn running_out() -> String {
    json!({
        "host": "github.com",
        "clientId": "althar-app",
        "api": "https://api.githubcopilot.com",
        "token": {
            "accessToken": "made-up-and-old",
            "refreshToken": "made-up-to-renew",
            "expiresAt": "2020-01-01T00:00:00Z",
            "scope": null,
        },
    })
    .to_string()
}

#[tokio::test]
async fn renews_an_account_once_for_every_request_waiting_on_it() {
    let renewed =
        json!({ "access_token": TOKEN, "refresh_token": "made-up-next", "expires_in": 28800 });
    let stage = stage(
        "github.com",
        "/login/oauth/access_token",
        Some((200, renewed)),
    );
    stage.keep(&running_out()).await;
    let provider = stage.copilot.provider("account-a");
    let (one, two) = tokio::join!(provider.models(), provider.models());
    assert!(one.is_ok() && two.is_ok());
    let asked = stage.github.asked();
    let renewals = asked.iter().filter(|one| one.0.ends_with("access_token"));
    assert_eq!(renewals.count(), 1);
    let kept: Value = serde_json::from_str(&stage.kept().await.unwrap()).unwrap();
    assert_eq!(kept["token"]["refreshToken"], "made-up-next");
}

#[tokio::test]
async fn keeps_a_renewal_whose_asker_let_go() {
    let renewed =
        json!({ "access_token": TOKEN, "refresh_token": "made-up-next", "expires_in": 28800 });
    let stage = stage(
        "github.com",
        "/login/oauth/access_token",
        Some((200, renewed)),
    );
    stage.keep(&running_out()).await;
    let answers = Arc::new(Latch::default());
    *stage.github.answers.lock().unwrap() = answers.clone();
    let asking = stage.refused();
    // Stopped once GitHub was asked, as a turn is.
    tokio::select! {
        biased;
        _ = asking => unreachable!(),
        () = async {
            while stage.github.asked().is_empty() {
                tokio::task::yield_now().await;
            }
        } => {}
    }
    assert_eq!(stage.kept().await, Some(running_out()));
    answers.open();
    stage.background.settled().await;
    let kept: Value = serde_json::from_str(&stage.kept().await.unwrap()).unwrap();
    assert_eq!(kept["token"]["accessToken"], TOKEN);
    assert_eq!(kept["token"]["refreshToken"], "made-up-next");
    assert!(stage.copilot.provider("account-a").models().await.is_ok());
    let asked = stage.github.asked();
    let renewals = asked.iter().filter(|one| one.0.ends_with("access_token"));
    assert_eq!(renewals.count(), 1);
}

#[tokio::test]
async fn keeps_a_renewal_althar_quits_in_the_middle_of_and_begins_none_after() {
    let renewed =
        json!({ "access_token": TOKEN, "refresh_token": "made-up-next", "expires_in": 28800 });
    let part = "/login/oauth/access_token";
    let stage = stage("github.com", part, Some((200, renewed)));
    stage.keep(&running_out()).await;
    let answers = Arc::new(Latch::default());
    *stage.github.answers.lock().unwrap() = answers.clone();
    let quitting = async {
        while stage.github.asked().is_empty() {
            tokio::task::yield_now().await;
        }
        let mut closing = Box::pin(stage.scope.close());
        assert!(futures_util::poll!(&mut closing).is_pending());
        answers.open();
        closing.await;
    };
    let provider = stage.copilot.provider("account-a");
    let (_, ()) = tokio::join!(provider.models(), quitting);
    let kept: Value = serde_json::from_str(&stage.kept().await.unwrap()).unwrap();
    assert_eq!(kept["token"]["refreshToken"], "made-up-next");
    // Closed, it spends no other.
    stage.keep(&running_out()).await;
    stage.github.asked.lock().unwrap().clear();
    assert!(provider.models().await.is_err());
    assert_eq!(stage.github.asked().len(), 0);
    assert_eq!(stage.kept().await, Some(running_out()));
}

#[tokio::test]
async fn keeps_an_account_whose_renewal_is_refused_and_asks_for_a_sign_in() {
    let refused = json!({ "error": "bad_refresh_token" });
    let stage = stage(
        "github.com",
        "/login/oauth/access_token",
        Some((200, refused)),
    );
    stage.keep(&running_out()).await;
    assert!(stage.refused().await.contains("authentication required"));
    assert_eq!(stage.kept().await, Some(running_out()));
}

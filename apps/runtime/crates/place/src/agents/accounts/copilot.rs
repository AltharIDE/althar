//! Copilot's accounts, whose sign-ins Althar keeps itself (packages/runtime/src/agents/accounts/copilot.ts): signed in by a
//! code the person types at GitHub, kept in the store of secrets, renewed as they run out, and let go of. Its agent asks
//! through what is given here and sees answers, never the credential.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use althar_agents::dates::date_parse;
use althar_agents::native::{
    Copilot, CopilotSend, Credential, Failed, HttpCopilot, KeepsCredential, NativeProvider,
    copilot_api,
};
use althar_agents::registry::PaidBy;
use althar_agents::sign_in::{SignInCheck, SignInStatus};
use althar_connectors::credentials::sign_in::{SignIn, TokenSet};
use althar_connectors::errors::{Ended, NotSignedIn};
use althar_connectors::http::{Fetch, Headers, Redirects, Request, Response};
use althar_connectors::model::Product;
use althar_kit::background::{Background, KeyedLock, Scope};
use althar_kit::clock::SharedClock;
use althar_web::{Secret, Web};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use url::Url;

use super::{ForgetsSignIn, sign_in_host, sign_ins};
use crate::secrets::{Secrets, SecretsUnavailable};

/// How long GitHub has to answer.
const ANSWERS_WITHIN: Duration = Duration::from_secs(45);
/// How much of an account's facts is read.
const USER_KEPT: usize = 1024 * 1024;

const SIGN_IN_AGAIN: &str = "GitHub Copilot authentication required. Sign in again.";
const UNREADABLE: &str = "This Copilot sign-in could not be read. Sign in again.";
/// Althar closed before it was over.
const NOT_RENEWED: &str = "This Copilot sign-in could not be renewed. Try again.";
const EXPIRED: &str = "This sign-in code expired. Try again.";

/// Why a sign-in stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotSignedInHere {
    /// In words for the person.
    Failed(String),
    /// It couldn't be kept.
    Unkept(SecretsUnavailable),
}

fn failed(words: &str) -> NotSignedInHere {
    NotSignedInHere::Failed(words.to_owned())
}

/// What the person does to sign in: the code they type, on which page, and until when it is good.
#[derive(Clone, PartialEq, Eq)]
pub struct Challenge {
    /// The code.
    pub code: String,
    /// The page.
    pub page: String,
    /// When it runs out.
    pub expires_at: String,
}

/// A credential as it is kept: opened from the store of secrets, and sealed into it again.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    host: String,
    client_id: String,
    api: String,
    token: Token,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Token {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<String>,
    scope: Option<String>,
}

impl From<TokenSet> for Token {
    fn from(set: TokenSet) -> Self {
        Self {
            access_token: set.access_token.told().to_owned(),
            refresh_token: set.refresh_token.map(|token| token.told().to_owned()),
            expires_at: set.expires_at,
            scope: set.scope,
        }
    }
}

impl Kept {
    /// One the store gave back; none where it isn't one, or names an address that isn't Copilot's.
    fn read(secret: &Secret) -> Option<Self> {
        let kept: Self = serde_json::from_str(secret.told()).ok()?;
        let good = sign_in_host(&kept.host).as_deref() == Some(&kept.host)
            && copilot_api(&kept.host, Some(&kept.api)).is_some()
            && !kept.token.access_token.is_empty();
        good.then_some(kept)
    }

    fn sealed(&self) -> Secret {
        Secret::new(serde_json::to_string(self).unwrap_or_default())
    }

    fn credential(&self) -> Credential {
        Credential {
            host: self.host.clone(),
            api: self.api.clone(),
            token: Secret::new(self.token.access_token.as_str()),
        }
    }
}

/// What GitHub says of an account's Copilot.
#[derive(Deserialize)]
struct User {
    /// Read only to hold it to text.
    #[serde(rename = "login", default)]
    _login: Option<String>,
    #[serde(default)]
    chat_enabled: Option<bool>,
    #[serde(default)]
    endpoints: Option<Endpoints>,
}

#[derive(Deserialize)]
struct Endpoints {
    #[serde(default)]
    api: Option<String>,
}

/// How an account's requests are sent, with the credential given.
pub type Sends = Arc<dyn Fn(Arc<dyn KeepsCredential>) -> Arc<dyn CopilotSend> + Send + Sync>;

/// Althar's apps at GitHub, which are no secrets: no other's identity is taken.
#[derive(Clone, Debug, Default)]
pub struct Clients {
    /// At github.com.
    pub usual: Option<String>,
    /// At a company's own server, each registered there.
    pub enterprise: HashMap<String, String>,
}

/// What Copilot's accounts are reached through.
#[derive(Clone)]
pub struct CopilotParts {
    /// Where their sign-ins are kept.
    pub secrets: Arc<dyn Secrets>,
    /// The way to GitHub.
    pub fetch: Arc<dyn Fetch>,
    /// The way to Copilot.
    pub sends: Sends,
    /// Althar's apps there.
    pub clients: Clients,
    /// The Althar this is.
    pub app_version: String,
    /// Starts background work, by name, and has the time.
    pub background: Background,
    /// Where that work runs.
    pub scope: Arc<Scope>,
}

impl CopilotParts {
    /// Over the network.
    pub fn over(
        web: &Web,
        secrets: Arc<dyn Secrets>,
        clients: Clients,
        app_version: &str,
        background: &Background,
        scope: &Arc<Scope>,
    ) -> Self {
        let (to, version) = (web.clone(), app_version.to_owned());
        Self {
            secrets,
            fetch: Arc::new(web.clone()),
            sends: Arc::new(move |credential| {
                Arc::new(HttpCopilot::new(&to, &version, credential))
            }),
            clients,
            app_version: app_version.to_owned(),
            background: background.clone(),
            scope: scope.clone(),
        }
    }
}

struct Shared {
    parts: CopilotParts,
    locks: KeyedLock,
}

/// The sign-ins of Copilot's accounts. Cloning it shares it.
#[derive(Clone)]
pub struct CopilotAccounts(Arc<Shared>);

fn key(account_id: &str) -> String {
    format!("copilot-{account_id}")
}

/// Where an account's own facts are asked.
fn user_api(host: &str) -> String {
    match host {
        "github.com" => "https://api.github.com".to_owned(),
        host if host.ends_with(".ghe.com") => format!("https://api.{host}"),
        host => format!("https://{host}/api/v3"),
    }
}

/// `work`, or none where it isn't over in time on this clock.
async fn within<F: Future>(clock: &SharedClock, time: Duration, work: F) -> Option<F::Output> {
    tokio::select! {
        biased;
        done = work => Some(done),
        () = clock.sleep(time) => None,
    }
}

impl CopilotAccounts {
    /// Reached through these.
    pub fn new(parts: CopilotParts) -> Self {
        let locks = KeyedLock::new();
        Self(Arc::new(Shared { parts, locks }))
    }

    fn clock(&self) -> &SharedClock {
        self.0.parts.background.clock()
    }

    async fn kept(&self, account_id: &str) -> Result<Option<Kept>, NotSignedInHere> {
        let secret = self.0.parts.secrets.get(&key(account_id)).await;
        match secret.map_err(NotSignedInHere::Unkept)? {
            None => Ok(None),
            Some(secret) => match Kept::read(&secret) {
                Some(kept) => Ok(Some(kept)),
                None => Err(failed(UNREADABLE)),
            },
        }
    }

    async fn keep(&self, account_id: &str, kept: &Kept) -> Result<(), NotSignedInHere> {
        let secrets = &self.0.parts.secrets;
        let done = secrets.set(&key(account_id), kept.sealed()).await;
        done.map_err(NotSignedInHere::Unkept)
    }

    fn at_github(&self, client_id: &str) -> SignIn {
        SignIn {
            product: Product::GitHub,
            fetch: self.0.parts.fetch.clone(),
            clock: self.clock().clone(),
            client_id: client_id.to_owned(),
        }
    }

    /// What is kept of an account that is signed in, and whether it is good for a while yet.
    async fn signed_in(&self, account_id: &str) -> Result<(Kept, bool), NotSignedInHere> {
        let kept = self.kept(account_id).await?;
        let kept = kept.ok_or_else(|| failed(SIGN_IN_AGAIN))?;
        // An end that isn't a time is one gone by, as the TypeScript takes it.
        let good = kept.token.expires_at.as_deref().is_none_or(|ends_at| {
            date_parse(ends_at).is_some_and(|at| at > self.clock().now_millis() + 60_000)
        });
        Ok((kept, good))
    }

    /// An account's credential, good for a while yet: renewed where it is about to run out, one at a time.
    async fn current(&self, account_id: &str) -> Result<Credential, NotSignedInHere> {
        let locks = &self.0.locks;
        let (kept, good) = locks
            .with_lock(account_id, self.signed_in(account_id))
            .await?;
        if good {
            return Ok(kept.credential());
        }
        // Work of its own: GitHub ends the old sign-in as it gives the new one, so whoever asked may let go (a turn is
        // stopped, Althar quits) and the new one is kept all the same.
        let (own, id) = (self.clone(), account_id.to_owned());
        let renewing = async move { own.0.locks.with_lock(&id, own.renewed(&id)).await };
        let CopilotParts {
            background, scope, ..
        } = &self.0.parts;
        let work = background.finish("CopilotAccounts.renew", scope, renewing);
        let renewed = work.join().await.done();
        renewed.unwrap_or_else(|| Err(failed(NOT_RENEWED)))
    }

    /// An account's credential, renewed at GitHub and kept, unless another who waited on it renewed it before.
    async fn renewed(&self, account_id: &str) -> Result<Credential, NotSignedInHere> {
        let (mut kept, good) = self.signed_in(account_id).await?;
        if good {
            return Ok(kept.credential());
        }
        // Its turn came as Althar stops: the sign-in there is stays good for the next start.
        if self.0.parts.scope.is_closed() {
            return Err(failed(NOT_RENEWED));
        }
        let renewing = kept.token.refresh_token.take();
        let renewing = renewing.filter(|one| !one.is_empty());
        let renewing = Secret::new(renewing.ok_or_else(|| failed(SIGN_IN_AGAIN))?);
        let at = format!("https://{}/login/oauth/access_token", kept.host);
        let github = self.at_github(&kept.client_id);
        let token = github.refresh_token(&at, &renewing).await;
        kept.token = token.map_err(|_| failed(SIGN_IN_AGAIN))?.into();
        self.keep(account_id, &kept).await?;
        Ok(kept.credential())
    }

    /// The models of an account and the way to ask one, for the agent Althar is there.
    pub fn provider(&self, account_id: &str) -> Arc<dyn NativeProvider> {
        let credential = Arc::new(Current {
            accounts: self.clone(),
            account_id: account_id.to_owned(),
        });
        Arc::new(Copilot::new((self.0.parts.sends)(credential)))
    }

    /// Whether an account is signed in: its credential is kept.
    pub async fn status(&self, account_id: &str) -> SignInCheck {
        let status = match self.kept(account_id).await {
            Ok(Some(_)) => SignInStatus::SignedIn,
            Ok(None) => SignInStatus::SignedOut,
            Err(_) => return sign_ins::unknown(),
        };
        SignInCheck {
            status,
            paid_by: Some(PaidBy::Plan),
            ..sign_ins::unknown()
        }
    }

    /// Lets go of an account's credential.
    pub async fn forget(&self, account_id: &str) -> Result<(), SecretsUnavailable> {
        let key = key(account_id);
        let gone = self.0.parts.secrets.remove(&key);
        self.0.locks.with_lock(account_id, gone).await
    }

    /// Signs an account in, at github.com or the company's own GitHub named, showing the person the code they type there.
    pub async fn sign_in(
        &self,
        account_id: &str,
        host: Option<&str>,
        show: impl FnOnce(Challenge) + Send,
    ) -> Result<(), NotSignedInHere> {
        let host = match host {
            None => "github.com".to_owned(),
            Some(host) => sign_in_host(host)
                .ok_or_else(|| failed("Enter a GitHub Enterprise hostname or HTTPS address."))?,
        };
        let clients = &self.0.parts.clients;
        let client_id = clients.enterprise.get(&host).or(clients.usual.as_ref());
        let client_id = client_id.filter(|id| !id.is_empty()).ok_or_else(|| {
            failed("Copilot sign-in is not available in this build. Contact the Althar team.")
        })?;
        let token = self.token(&self.at_github(client_id), &host, show).await?;
        let api = self.api_of(&host, &token.access_token).await?;
        let kept = Kept {
            host,
            client_id: client_id.clone(),
            api,
            token: token.into(),
        };
        self.offers_models(kept.credential()).await?;
        let keep = self.keep(account_id, &kept);
        self.0.locks.with_lock(account_id, keep).await
    }

    /// The token GitHub gives once the person typed the code there.
    async fn token(
        &self,
        github: &SignIn,
        host: &str,
        show: impl FnOnce(Challenge) + Send,
    ) -> Result<TokenSet, NotSignedInHere> {
        let clock = self.clock();
        let code_url = format!("https://{host}/login/device/code");
        let start = github.start_device_flow(&code_url, Some("read:user"));
        let authorization = within(clock, ANSWERS_WITHIN, start).await;
        let authorization = authorization.and_then(Result::ok).ok_or_else(|| {
            failed("GitHub could not start sign-in. Check your connection or your organization’s application policy.")
        })?;
        let page = Url::parse(&authorization.verification_uri)
            .map_err(|_| failed("GitHub returned an invalid sign-in address."))?;
        let there = page.origin().ascii_serialization() == format!("https://{host}")
            && page.path() == "/login/device"
            && page.query().unwrap_or_default().is_empty()
            && page.fragment().unwrap_or_default().is_empty();
        let interval = authorization.interval.0;
        if !there || authorization.user_code.is_empty() || !(interval > 0.0 && interval <= 300.0) {
            return Err(failed(
                "GitHub returned an invalid sign-in challenge. Try again.",
            ));
        }
        show(Challenge {
            code: authorization.user_code.clone(),
            page: page.to_string(),
            expires_at: authorization.expires_at.clone(),
        });
        let left = date_parse(&authorization.expires_at).unwrap_or(0) - clock.now_millis();
        let left = Duration::from_millis(u64::try_from(left).unwrap_or(0).max(1));
        let token_url = format!("https://{host}/login/oauth/access_token");
        let wait = github.await_device_flow(&token_url, &authorization);
        match within(clock, left, wait).await {
            None => Err(failed(EXPIRED)),
            Some(Ok(token)) => Ok(token),
            Some(Err(NotSignedIn::Ended(ended))) => Err(failed(match ended.reason {
                Ended::Denied => "GitHub sign-in was not approved.",
                Ended::Expired => EXPIRED,
            })),
            Some(Err(_)) => Err(failed("GitHub could not finish sign-in. Try again.")),
        }
    }

    /// Where the account's Copilot is, once GitHub said it has one.
    async fn api_of(&self, host: &str, token: &Secret) -> Result<String, NotSignedInHere> {
        let answer = self.user(host, token).await?;
        if !(200..300).contains(&answer.status) {
            return Err(failed(
                "GitHub could not confirm Copilot access. Check your subscription and your organization’s application policy.",
            ));
        }
        let body = answer.read(USER_KEPT).await.ok().flatten();
        let user = body.and_then(|body| serde_json::from_slice::<User>(&body).ok());
        let user = user.ok_or_else(|| failed("GitHub returned an unreadable Copilot account."))?;
        if user.chat_enabled == Some(false) {
            return Err(failed(
                "This account does not have Copilot Chat access. Check your subscription or ask your organization to assign a Copilot seat.",
            ));
        }
        let api = user.endpoints.and_then(|endpoints| endpoints.api);
        copilot_api(host, api.as_deref()).ok_or_else(|| {
            failed(
                "GitHub returned an unrecognized Copilot address. No credentials were sent to it.",
            )
        })
    }

    async fn user(&self, host: &str, token: &Secret) -> Result<Response, NotSignedInHere> {
        let parts = &self.0.parts;
        let headers = [
            ("accept", "application/json".to_owned()),
            ("user-agent", format!("Althar/{}", parts.app_version)),
            ("x-github-api-version", "2025-04-01".to_owned()),
        ];
        let request = Request {
            method: "GET".to_owned(),
            url: format!("{}/copilot_internal/user", user_api(host)),
            authorization: Some(Secret::new(format!("Bearer {}", token.told()))),
            headers: headers.into_iter().collect::<Headers>(),
            body: None,
            redirects: Redirects::Manual,
        };
        let answer = within(self.clock(), ANSWERS_WITHIN, parts.fetch.fetch(request)).await;
        answer
            .ok_or_else(|| failed("GitHub Copilot did not answer in time. Try again."))?
            .map_err(|_| {
                failed("GitHub Copilot could not be reached. Check your connection and try again.")
            })
    }

    /// Holds the credential to offering a model, before it takes the place of the account's earlier one or is said to work.
    async fn offers_models(&self, credential: Credential) -> Result<(), NotSignedInHere> {
        let parts = &self.0.parts;
        let copilot = Copilot::new((parts.sends)(Arc::new(AsGiven(credential))));
        match within(self.clock(), ANSWERS_WITHIN, copilot.models()).await {
            Some(Ok(_)) => Ok(()),
            Some(Err(_)) => Err(failed(
                "Copilot offers no coding models for Althar on this account. Check your plan and your organization’s application policy.",
            )),
            None => Err(failed(
                "GitHub Copilot did not confirm model access in time. Try again.",
            )),
        }
    }
}

impl ForgetsSignIn for CopilotAccounts {
    fn forget(&self, account_id: &str) -> BoxFuture<'_, bool> {
        let account_id = account_id.to_owned();
        Box::pin(async move { Self::forget(self, &account_id).await.is_ok() })
    }
}

/// A credential not kept yet.
struct AsGiven(Credential);

impl KeepsCredential for AsGiven {
    fn current(&self) -> BoxFuture<'static, Result<Credential, Failed>> {
        let credential = self.0.clone();
        Box::pin(async move { Ok(credential) })
    }
}

/// An account's credential as it stands when it is asked for.
struct Current {
    accounts: CopilotAccounts,
    account_id: String,
}

impl KeepsCredential for Current {
    fn current(&self) -> BoxFuture<'static, Result<Credential, Failed>> {
        let (accounts, account_id) = (self.accounts.clone(), self.account_id.clone());
        Box::pin(async move {
            let current = accounts.current(&account_id).await;
            current.map_err(|error| {
                Failed::new(match error {
                    NotSignedInHere::Failed(words) => words,
                    NotSignedInHere::Unkept(why) => why.reason,
                })
            })
        })
    }
}

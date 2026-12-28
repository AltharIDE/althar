//! Signing in to a service without a secret (docs/architecture/06, "Signing in"). The device flow (RFC 8628, GitHub and
//! GitLab): the person types a short code on the service's own page while Althar waits. And OAuth with PKCE (RFC 7636, Linear
//! and Trello): the person approves in their browser, which comes back to a loopback address with a code only this process can
//! redeem. Either way the service hands over a token, and maybe a refresh token; no secret of Althar's is involved.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::clock::SharedClock;
use althar_kit::js::slice_to;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use sha2::{Digest as _, Sha256};
use url::Url;
use url::form_urlencoded::Serializer;

use crate::dates::{date_parse, iso};
use crate::errors::{ConnectorFailed, Ended, NotSignedIn, Reason, SignInEnded};
use crate::http::{Fetch, Headers, NoReply, Redirects, Request, decoded};
use crate::json::{Num, parse};
use crate::model::Product;
use crate::secret::Secret;
use crate::shape::{Shape, shape};

/// How long a sign-in endpoint is waited for. A renewal can't be called off once asked, since its refresh token may be spent
/// by then, so the request bounds itself.
const ANSWERS_WITHIN: Duration = Duration::from_secs(30);

/// How big a sign-in endpoint's answer may be: a token is a line.
const ANSWER_LIMIT: usize = 1024 * 1024;

/// What a service hands over: a token, and when it expires and how to renew it, where it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenSet {
    /// The token.
    pub access_token: Secret,
    /// What renews it.
    pub refresh_token: Option<Secret>,
    /// When the access token expires; none when it doesn't.
    pub expires_at: Option<String>,
    /// What it may do.
    pub scope: Option<String>,
}

/// A device sign-in under way: the code the person types, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceAuthorization {
    /// What this process asks with.
    pub device_code: Secret,
    /// What the person types.
    pub user_code: String,
    /// Where they type it.
    pub verification_uri: String,
    /// The page with the code filled in, where the service offers one.
    pub verification_uri_complete: Option<String>,
    /// When the code runs out.
    pub expires_at: String,
    /// Seconds between polls, as the service asks.
    pub interval: Num,
}

/// The service signed in to: how it is reached, and Althar's app there.
#[derive(Clone)]
pub struct SignIn {
    /// The service.
    pub product: Product,
    /// The way to the network.
    pub fetch: Arc<dyn Fetch>,
    /// The time.
    pub clock: SharedClock,
    /// Althar's app there, which is no secret.
    pub client_id: String,
}

shape! {
    struct TokenAnswer {
        access_token?: String,
        refresh_token?: Option<String>,
        expires_in?: Option<Num>,
        scope?: Option<String>,
        error?: String,
        error_description?: String,
        interval?: Num,
    }

    struct DeviceAnswer {
        device_code: String,
        user_code: String,
        verification_uri: String,
        verification_uri_complete?: String,
        expires_in: Num,
        interval?: Num,
    }
}

/// The time a number of seconds from now is.
fn after(now: i64, seconds: Num) -> Option<String> {
    iso((now as f64 + seconds.0 * 1000.0) as i64)
}

impl SignIn {
    fn failed(&self, reason: Reason, message: impl Into<String>) -> ConnectorFailed {
        ConnectorFailed::new(self.product, reason, message)
    }

    /// A form POST to a sign-in endpoint, its JSON answer read as a shape, whatever its status (errors come in the body).
    /// Its form may carry a refresh token or a code, so a redirect of it is followed nowhere.
    async fn post<S: Shape>(&self, url: &str, form: &[(&str, &str)]) -> Result<S, ConnectorFailed> {
        let form = Serializer::new(String::new()).extend_pairs(form).finish();
        let headers = [
            ("accept", "application/json"),
            ("content-type", "application/x-www-form-urlencoded"),
            ("user-agent", "Althar"),
        ];
        let request = Request {
            method: "POST".to_owned(),
            url: url.to_owned(),
            authorization: None,
            headers: Headers::from_iter(headers),
            body: Some(Bytes::from(form)),
            redirects: Redirects::Manual,
        };
        let asked = async {
            let response = self.fetch.fetch(request).await?;
            let status = response.status;
            Ok((
                status,
                response.read(ANSWER_LIMIT).await?.unwrap_or_default(),
            ))
        };
        let answered = tokio::select! {
            biased;
            answered = asked => answered,
            () = self.clock.sleep(ANSWERS_WITHIN) =>
                Err(NoReply("TimeoutError: The operation was aborted due to timeout")),
        };
        let (status, body) =
            answered.map_err(|why| self.failed(Reason::Unreachable, why.to_string()))?;
        let text = decoded(&body);
        let refused = |reason| self.failed(reason, said(&text)).with_status(status);
        if status >= 500 {
            return Err(refused(Reason::Unreachable));
        }
        let read = parse(&text).ok().and_then(|value| S::fits(&value));
        read.ok_or_else(|| {
            refused(match status {
                401 => Reason::Unauthorized,
                _ => Reason::InvalidResponse,
            })
        })
    }

    fn token_set(&self, answer: TokenAnswer, now: i64) -> Result<TokenSet, ConnectorFailed> {
        let Some(access_token) = answer.access_token else {
            // The errors that say a grant can't be redeemed again, so the person signs in again: OAuth's own, and
            // Atlassian's for a refresh token spent or run out (Trello's are single-use, and last 90 days).
            let spent = matches!(
                answer.error.as_deref(),
                Some("invalid_grant" | "unauthorized_client")
            );
            let reason = if spent {
                Reason::Unauthorized
            } else {
                Reason::Rejected
            };
            let why = answer.error_description.or(answer.error);
            let why = why.unwrap_or_else(|| "No token in the answer".to_owned());
            return Err(self.failed(reason, why));
        };
        let expires_at = match answer.expires_in.flatten() {
            None => None,
            Some(seconds) => Some(after(now, seconds).ok_or_else(|| self.no_such_time())?),
        };
        Ok(TokenSet {
            access_token: Secret::new(access_token),
            refresh_token: answer.refresh_token.flatten().map(Secret::new),
            expires_at,
            scope: answer.scope.flatten(),
        })
    }

    fn no_such_time(&self) -> ConnectorFailed {
        self.failed(Reason::InvalidResponse, "Invalid time value")
    }

    /// Starts a device sign-in: the code to show the person, and where they type it.
    pub async fn start_device_flow(
        &self,
        code_url: &str,
        scope: Option<&str>,
    ) -> Result<DeviceAuthorization, ConnectorFailed> {
        let mut form = vec![("client_id", self.client_id.as_str())];
        form.extend(scope.map(|scope| ("scope", scope)));
        let answer: DeviceAnswer = self.post(code_url, &form).await?;
        let expires_at = after(self.clock.now_millis(), answer.expires_in);
        Ok(DeviceAuthorization {
            device_code: Secret::new(answer.device_code),
            user_code: answer.user_code,
            verification_uri: answer.verification_uri,
            verification_uri_complete: answer.verification_uri_complete,
            expires_at: expires_at.ok_or_else(|| self.no_such_time())?,
            interval: answer.interval.unwrap_or(Num(5.0)),
        })
    }

    /// Waits for the person to finish a device sign-in, asking the service at the pace it sets, and slower when it says so.
    /// Ends with the token, or with `SignInEnded` when they say no or the code expires.
    pub async fn await_device_flow(
        &self,
        token_url: &str,
        authorization: &DeviceAuthorization,
    ) -> Result<TokenSet, NotSignedIn> {
        let ended = |reason| {
            let product = self.product;
            NotSignedIn::Ended(SignInEnded { product, reason })
        };
        let mut interval = authorization.interval.0;
        let expires_at = date_parse(&authorization.expires_at);
        loop {
            let wait = Duration::try_from_secs_f64(interval).unwrap_or_default();
            self.clock.sleep(wait).await;
            let now = self.clock.now_millis();
            if expires_at.is_some_and(|at| now >= at) {
                return Err(ended(Ended::Expired));
            }
            let form = [
                ("client_id", self.client_id.as_str()),
                ("device_code", authorization.device_code.told()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ];
            let answer: TokenAnswer = self.post(token_url, &form).await?;
            match answer.error.as_deref() {
                Some("authorization_pending") => {}
                Some("slow_down") => {
                    interval = answer.interval.map_or(interval + 5.0, |said| said.0)
                }
                Some("expired_token") => return Err(ended(Ended::Expired)),
                Some("access_denied") => return Err(ended(Ended::Denied)),
                _ => return Ok(self.token_set(answer, now)?),
            }
        }
    }

    /// Renews a token with its refresh token. Device-flow tokens need no secret to renew.
    pub async fn refresh_token(
        &self,
        token_url: &str,
        refresh_token: &Secret,
    ) -> Result<TokenSet, ConnectorFailed> {
        let form = [
            ("client_id", self.client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.told()),
        ];
        let answer = self.post(token_url, &form).await?;
        let set = self.token_set(answer, self.clock.now_millis())?;
        // A service that doesn't rotate refresh tokens keeps the one it had; one that does (Trello's are single-use) hands
        // over the next.
        Ok(TokenSet {
            refresh_token: Some(set.refresh_token.unwrap_or_else(|| refresh_token.clone())),
            ..set
        })
    }

    /// Redeems the code the browser came back with.
    pub async fn exchange_code(
        &self,
        token_url: &str,
        redirect_uri: &str,
        code: &Secret,
        pkce: &Pkce,
    ) -> Result<TokenSet, ConnectorFailed> {
        let form = [
            ("client_id", self.client_id.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.told()),
            ("redirect_uri", redirect_uri),
            ("code_verifier", pkce.verifier.told()),
        ];
        let answer = self.post(token_url, &form).await?;
        self.token_set(answer, self.clock.now_millis())
    }
}

/// What a sign-in endpoint said that isn't an answer Althar reads: its first words, unless a token or a code may be among
/// them, as one of another shape has.
fn said(text: &str) -> String {
    let small = text.to_ascii_lowercase();
    if small.contains("token") || small.contains("code") {
        "The service’s answer couldn’t be read".to_owned()
    } else {
        slice_to(text, 300)
    }
}

/// A PKCE pair: the verifier this process keeps, and the challenge the browser carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pkce {
    /// What redeems the code.
    pub verifier: Secret,
    /// What the browser carries.
    pub challenge: String,
    /// What the browser brings back, so what comes back is what was asked for.
    pub state: String,
}

impl Pkce {
    /// A new pair: none where the computer gives no random bytes.
    pub fn new() -> Result<Self, getrandom::Error> {
        let (mut verifier, mut state) = ([0; 32], [0; 16]);
        getrandom::fill(&mut verifier)?;
        getrandom::fill(&mut state)?;
        let verifier = URL_SAFE_NO_PAD.encode(verifier);
        Ok(Self {
            challenge: URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier)),
            verifier: Secret::new(verifier),
            state: URL_SAFE_NO_PAD.encode(state),
        })
    }
}

/// The page the person approves on: none where `page` is no address.
pub fn authorize_url(
    page: &str,
    client_id: &str,
    redirect_uri: &str,
    scope: &str,
    pkce: &Pkce,
    extra: &[(&str, &str)],
) -> Option<String> {
    let mut url = Url::parse(page).ok()?;
    let asked = [
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("scope", scope),
        ("state", &pkce.state),
        ("code_challenge", &pkce.challenge),
        ("code_challenge_method", "S256"),
    ];
    let mut form = Serializer::new(String::new());
    form.extend_pairs(asked).extend_pairs(extra);
    url.set_query(Some(&form.finish()));
    Some(url.to_string())
}

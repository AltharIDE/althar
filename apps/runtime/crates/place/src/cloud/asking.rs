//! A call to Althar Cloud's API, JSON both ways, and what came of it. Nothing of a call is logged: its head and its body carry
//! the session's tokens.

use std::sync::Arc;
use std::time::Duration;

use althar_web::{Secret, Web, bearer};
use futures_util::future::BoxFuture;
pub use reqwest::Method;
use reqwest::Url;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderValue};
use serde_json::Value;

/// How long the cloud has to answer, as Node's `fetch` gives it.
const ANSWERS_WITHIN: Duration = Duration::from_secs(5 * 60);

/// A body sent.
#[derive(Clone)]
pub enum Body {
    /// None.
    None,
    /// JSON.
    Json(Value),
    /// A picture, as it is.
    Bytes(Vec<u8>),
}

/// A call as it goes out.
#[derive(Clone)]
pub struct Sent {
    /// Its method.
    pub method: Method,
    /// Where it goes.
    pub url: String,
    /// What it takes back: JSON of the API, or anything, as a picture.
    pub accepts: &'static str,
    /// What it carries.
    pub body: Body,
    /// The session's access token, where it goes on one.
    pub token: Option<Secret>,
}

/// What came back, whole.
#[derive(Clone, Debug, Default)]
pub struct Got {
    /// Its status.
    pub status: u16,
    /// What it says it is.
    pub content_type: String,
    /// What it is.
    pub body: Vec<u8>,
}

/// What asks the network: none where nothing answered.
pub type Asks = Arc<dyn Fn(Sent) -> BoxFuture<'static, Option<Got>> + Send + Sync>;

/// Asking as the rest of the runtime does.
pub fn over(web: Web) -> Asks {
    Arc::new(move |sent| {
        let web = web.clone();
        Box::pin(async move { asked(&web, sent).await })
    })
}

async fn asked(web: &Web, sent: Sent) -> Option<Got> {
    let mut request = reqwest::Request::new(sent.method, Url::parse(&sent.url).ok()?);
    let headers = request.headers_mut();
    headers.insert(ACCEPT, HeaderValue::from_static(sent.accepts));
    if let Some(token) = &sent.token {
        headers.insert(AUTHORIZATION, bearer(token).ok()?);
    }
    let body = match sent.body {
        Body::None => None,
        Body::Json(body) => Some(("application/json", serde_json::to_vec(&body).ok()?)),
        Body::Bytes(bytes) => Some(("application/octet-stream", bytes)),
    };
    if let Some((kind, body)) = body {
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(kind));
        *request.body_mut() = Some(body.into());
    }
    *request.timeout_mut() = Some(ANSWERS_WITHIN);
    let response = web.send(request).await.ok()?;
    let kind = response.headers().get(CONTENT_TYPE);
    Some(Got {
        status: response.status().as_u16(),
        content_type: kind
            .and_then(|kind| kind.to_str().ok())
            .unwrap_or_default()
            .to_owned(),
        body: response.bytes().await.ok()?.to_vec(),
    })
}

/// Why the cloud didn't do what a call asked: its reason (`status_…` where it gave none) and its status; neither where it
/// couldn't be reached.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotDone {
    /// Why, as it says it.
    pub reason: Option<String>,
    /// The status it answered with.
    pub status: Option<u16>,
}

/// What the cloud answered: its body where it took the call.
pub type Answer = Result<Value, NotDone>;

/// What came back, as the API's answer.
pub(super) fn answer_of(got: Option<Got>) -> Answer {
    let Got { status, body, .. } = got.ok_or_else(NotDone::default)?;
    let text = String::from_utf8_lossy(&body);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let body: Value = serde_json::from_str(text).unwrap_or_default();
    if (200..300).contains(&status) {
        return Ok(body);
    }
    let reason = body["reason"].as_str().map(str::to_owned);
    Err(NotDone {
        reason: Some(reason.unwrap_or_else(|| format!("status_{status}"))),
        status: Some(status),
    })
}

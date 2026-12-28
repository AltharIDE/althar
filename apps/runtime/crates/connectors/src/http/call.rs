//! The calls an adapter makes.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::clock::SharedClock;
use althar_kit::js::slice_to;
use bytes::Bytes;
use serde_json::{Value, json};
use url::Url;

use super::allowance::{Allowance, retry_at_of};
use super::etags::{Etags, Kept};
use super::failures::{MESSAGE_KEPT, failure_of};
use super::fetch::{Fetch, Headers, NoReply, Redirects, Request, decoded};
use super::graphql::{Envelope, answered_any, graphql_failure, is_mutation};
use crate::credentials::{AdapterOptions, Credentials};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{parse, stringify};
use crate::model::Product;
use crate::shape::Shape;

/// How long a service has to answer a call whole.
const ANSWERS_WITHIN: Duration = Duration::from_secs(30);

/// How big an answer may be.
const ANSWER_LIMIT: usize = 16 * 1024 * 1024;

/// How big an answer to `request` may be.
const REQUEST_LIMIT: usize = 4 * 1024 * 1024;

/// How many redirects a call follows: GitHub's and Bitbucket's logs take one, to the storage that keeps them.
pub(crate) const REDIRECTS_FOLLOWED: usize = 5;

/// Whether a status sends a call elsewhere, by its `Location`.
pub(crate) fn redirects(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// HTTP to one service, signed in. What a service refuses it for is in its failures; what signed it in is in none.
pub struct Http {
    product: Product,
    fetch: Arc<dyn Fetch>,
    credentials: Arc<dyn Credentials>,
    clock: SharedClock,
    headers: &'static [(&'static str, &'static str)],
    free_when_unchanged: bool,
    signed_in: Option<SignedIn>,
    etags: Mutex<Etags>,
    allowance: Mutex<Allowance>,
}

/// How a service whose 401 is also its word for an account that may not do something says whether its token still signs one in.
pub struct SignedIn {
    /// What is asked, whose answer's headers say it.
    pub at: String,
    /// Whether they do.
    pub said: fn(&Headers) -> Result<(), ConnectorFailed>,
}

/// A bounded JSON answer.
#[derive(Debug)]
pub struct Answered {
    /// Its status.
    pub status: u16,
    /// Its headers.
    pub headers: Headers,
    /// Its body.
    pub body: Value,
}

/// What a call carries, and how it is made.
#[derive(Default)]
struct Call<'a> {
    body: Option<&'a Value>,
    /// Bytes sent as they are, of their type, in place of a JSON body.
    raw: Option<(&'a [u8], &'a str)>,
    accept: Option<&'a str>,
    etag: Option<&'a str>,
    /// A redirect is answered as itself.
    manual: bool,
    /// Off the service's origin: it goes without the sign-in or the service's headers.
    elsewhere: bool,
    limit: Option<usize>,
}

struct Answer {
    status: u16,
    headers: Headers,
    body: Vec<u8>,
}

impl Http {
    /// HTTP as an adapter's options say.
    pub fn new(product: Product, options: &AdapterOptions) -> Self {
        Self {
            product,
            fetch: Arc::clone(&options.fetch),
            credentials: Arc::clone(&options.credentials),
            clock: Arc::clone(&options.clock),
            headers: &[],
            free_when_unchanged: false,
            signed_in: None,
            etags: Mutex::default(),
            allowance: Mutex::default(),
        }
    }

    /// With headers every call carries, such as the API's version.
    pub fn with_headers(mut self, headers: &'static [(&'static str, &'static str)]) -> Self {
        self.headers = headers;
        self
    }

    /// Of a service that leaves an answer of 304 out of what it counts against the account: GitHub does.
    pub fn free_when_unchanged(mut self) -> Self {
        self.free_when_unchanged = true;
        self
    }

    /// Of a service whose 401 to a JSON call is a refusal of the account, unless the token signs no one in.
    pub fn with_refusals_of(mut self, signed_in: SignedIn) -> Self {
        self.signed_in = Some(signed_in);
        self
    }

    /// The product it goes to.
    pub fn product(&self) -> Product {
        self.product
    }

    /// The time.
    pub fn now(&self) -> i64 {
        self.clock.now_millis()
    }

    /// The clock it goes by.
    pub fn clock(&self) -> &SharedClock {
        &self.clock
    }

    /// What the service has let this connection ask of it so far.
    pub fn allowance(&self) -> Allowance {
        lock(&self.allowance).clone()
    }

    fn failed(&self, reason: Reason, message: impl Into<String>) -> ConnectorFailed {
        ConnectorFailed::new(self.product, reason, message)
    }

    fn invalid(&self, detail: &str) -> ConnectorFailed {
        self.failed(Reason::InvalidResponse, slice_to(detail, MESSAGE_KEPT))
    }

    /// One call: its status, headers and body, or why it never got an answer.
    async fn call(
        &self,
        method: &str,
        url: &str,
        call: Call<'_>,
    ) -> Result<Answer, ConnectorFailed> {
        let late = self.clock.sleep(ANSWERS_WITHIN);
        tokio::select! {
            biased;
            answer = self.asked(method, url, call) => answer,
            () = late => Err(self.failed(Reason::Unreachable, "The service did not answer in time")),
        }
    }

    async fn asked(
        &self,
        method: &str,
        url: &str,
        call: Call<'_>,
    ) -> Result<Answer, ConnectorFailed> {
        let mut headers = Headers::new();
        headers.set("user-agent", "Althar");
        headers.set("accept", call.accept.unwrap_or("application/json"));
        let authorization = if call.elsewhere {
            None
        } else {
            for (name, value) in self.headers {
                headers.set(name, *value);
            }
            Some(self.credentials.credential().await?.authorization())
        };
        if call.body.is_some() {
            headers.set("content-type", "application/json");
        }
        if let Some((_, media_type)) = call.raw {
            headers.set("content-type", media_type);
        }
        if let Some(etag) = call.etag {
            headers.set("if-none-match", etag);
        }
        let raw = call.raw.map(|(bytes, _)| Bytes::copy_from_slice(bytes));
        let request = Request {
            method: method.to_owned(),
            url: url.to_owned(),
            authorization,
            headers,
            body: raw.or_else(|| call.body.map(|body| Bytes::from(stringify(body)))),
            redirects: if call.manual {
                Redirects::Manual
            } else {
                Redirects::Follow
            },
        };
        let unanswered = |why: NoReply| self.failed(Reason::Unreachable, why.to_string());
        let response = self.fetch.fetch(request).await.map_err(unanswered)?;
        let (status, headers) = (response.status, response.headers.clone());
        let free = status == 304 && self.free_when_unchanged;
        lock(&self.allowance).count(free, &headers, self.now());
        let limit = call.limit.unwrap_or(ANSWER_LIMIT);
        let body = response.read(limit).await.map_err(unanswered)?;
        let body = body.ok_or_else(|| ConnectorFailed {
            size_limit: Some(limit as u64),
            ..self.failed(
                Reason::Rejected,
                format!("Error: Response exceeds {limit} byte size cap"),
            )
        })?;
        Ok(Answer {
            status,
            headers,
            body,
        })
    }

    /// An answer's text where it is a success, or its failure.
    fn success(&self, answer: &Answer) -> Result<String, ConnectorFailed> {
        let body = decoded(&answer.body);
        if (200..300).contains(&answer.status) {
            return Ok(body);
        }
        Err(self.failure(answer, &body, None))
    }

    fn failure(&self, answer: &Answer, body: &str, fallback: Option<&str>) -> ConnectorFailed {
        let Answer {
            status, headers, ..
        } = answer;
        failure_of(self.product, *status, headers, body, self.now(), fallback)
    }

    fn decode<S: Shape>(&self, body: &str) -> Result<S, ConnectorFailed> {
        let value = if body.is_empty() {
            Value::Null
        } else {
            parse(body).map_err(|_| self.invalid("The answer was not JSON"))?
        };
        self.read(&value)
    }

    fn read<S: Shape>(&self, value: &Value) -> Result<S, ConnectorFailed> {
        S::read(value).map_err(|wrong| self.invalid(&wrong.to_string()))
    }

    /// One bounded JSON answer, without following redirects with the connection's credential.
    pub async fn request(
        &self,
        method: &str,
        url: &str,
        body: Option<&Value>,
    ) -> Result<Answered, ConnectorFailed> {
        let call = Call {
            body,
            manual: true,
            limit: Some(REQUEST_LIMIT),
            ..Call::default()
        };
        let writes = !matches!(method, "GET" | "HEAD");
        let uncertain = |failed: ConnectorFailed| {
            let message = "The write’s response exceeded its size cap; its outcome is uncertain.";
            self.uncertain(failed, writes, message)
        };
        let answer = self.call(method, url, call).await.map_err(uncertain)?;
        let text = self.success(&answer)?;
        Ok(Answered {
            status: answer.status,
            headers: answer.headers,
            body: self.decode(&text)?,
        })
    }

    /// A write whose answer was too big to read may have been made: it is no refusal.
    fn uncertain(&self, failed: ConnectorFailed, writes: bool, message: &str) -> ConnectorFailed {
        match failed.size_limit {
            Some(limit) if writes => ConnectorFailed {
                size_limit: Some(limit),
                ..self.failed(Reason::InvalidResponse, message)
            },
            _ => failed,
        }
    }

    /// An answer, a 401 in it told apart where the service means two things by one.
    async fn told_apart<T>(&self, asked: Result<T, ConnectorFailed>) -> Result<T, ConnectorFailed> {
        match (asked, &self.signed_in) {
            (Err(refused), Some(signed_in)) if refused.status == Some(401) => {
                (signed_in.said)(&self.headers(&signed_in.at).await?)?;
                Err(self
                    .failed(Reason::Forbidden, refused.message)
                    .with_status(401))
            }
            (asked, _) => asked,
        }
    }

    /// A JSON call, its answer read as a shape.
    pub async fn json<S: Shape>(
        &self,
        method: &str,
        url: &str,
        body: Option<&Value>,
    ) -> Result<S, ConnectorFailed> {
        let asked = self.json_as_said(method, url, body).await;
        self.told_apart(asked).await
    }

    /// The same, a 401 left as the service says it.
    pub async fn json_as_said<S: Shape>(
        &self,
        method: &str,
        url: &str,
        body: Option<&Value>,
    ) -> Result<S, ConnectorFailed> {
        let call = Call {
            body,
            ..Call::default()
        };
        let answer = self.call(method, url, call).await?;
        self.decode(&self.success(&answer)?)
    }

    /// A JSON GET.
    pub async fn get<S: Shape>(&self, url: &str) -> Result<S, ConnectorFailed> {
        self.json("GET", url, None).await
    }

    /// A POST of bytes, such as a picture, of their type; its JSON answer read as a shape.
    pub async fn upload<S: Shape>(
        &self,
        url: &str,
        bytes: &[u8],
        media_type: &str,
    ) -> Result<S, ConnectorFailed> {
        let call = Call {
            raw: Some((bytes, media_type)),
            manual: true,
            ..Call::default()
        };
        let uncertain = |failed: ConnectorFailed| {
            let message = "The upload response exceeded its size cap; its outcome is uncertain.";
            self.uncertain(failed, true, message)
        };
        let answer = self.call("POST", url, call).await.map_err(uncertain)?;
        self.decode(&self.success(&answer)?)
    }

    /// A JSON GET, answered from the cache when its ETag says nothing changed.
    pub async fn cached<S: Shape>(&self, url: &str) -> Result<S, ConnectorFailed> {
        let asked = self.cached_as_said(url).await;
        self.told_apart(asked).await
    }

    async fn cached_as_said<S: Shape>(&self, url: &str) -> Result<S, ConnectorFailed> {
        let known = lock(&self.etags).get(url);
        let call = Call {
            etag: known.as_ref().map(|known| known.etag.as_str()),
            ..Call::default()
        };
        let answer = self.call("GET", url, call).await?;
        if let Some(known) = known.filter(|_| answer.status == 304) {
            let body = Arc::clone(&known.body);
            lock(&self.etags).keep(url, known);
            return self.decode(&body);
        }
        let body: Arc<str> = self.success(&answer)?.into();
        match answer.headers.get("etag") {
            None => lock(&self.etags).forget(url),
            Some(etag) => {
                let body = Arc::clone(&body);
                lock(&self.etags).keep(url, Kept { etag, body });
            }
        }
        self.decode(&body)
    }

    /// A GET whose answer is bytes, to a limit. A redirect is followed here: the sign-in goes only to the service's own
    /// origin, never to storage elsewhere that a log is sent to, which refuses a request signed twice.
    pub async fn bytes(&self, url: &str, limit: usize) -> Result<Vec<u8>, ConnectorFailed> {
        let unreadable = |_| self.invalid("The service named an address Althar can’t read");
        let origin = Url::parse(url).map_err(unreadable)?.origin();
        let mut at = url.to_owned();
        for _ in 0..=REDIRECTS_FOLLOWED {
            let place = Url::parse(&at).map_err(unreadable)?;
            let elsewhere = place.origin() != origin;
            let call = Call {
                accept: Some("*/*"),
                manual: true,
                elsewhere,
                limit: Some(limit),
                ..Call::default()
            };
            let answer = self.call("GET", &at, call).await?;
            let location = answer.headers.get("location");
            let Some(location) = location.filter(|_| redirects(answer.status)) else {
                if (200..300).contains(&answer.status) {
                    return Ok(answer.body);
                }
                return Err(self.refused(&answer, &place, elsewhere));
            };
            at = place.join(&location).map_err(unreadable)?.to_string();
        }
        Err(self.invalid(&format!(
            "The service redirected more than {REDIRECTS_FOLLOWED} times"
        )))
    }

    /// Why bytes weren't given. Storage elsewhere says why in its own XML, which isn't words Althar can read: where it was,
    /// and its status, are. Its refusal is of the signed address it was sent to, not of Althar's sign-in, which never went
    /// there.
    fn refused(&self, answer: &Answer, at: &Url, elsewhere: bool) -> ConnectorFailed {
        let body = decoded(&answer.body);
        if !elsewhere {
            return self.failure(answer, &body, None);
        }
        let said = format!("{} answered {}", host_of(at), answer.status);
        let failed = self.failure(answer, &body, Some(&said));
        match failed.reason {
            Reason::Unauthorized | Reason::Forbidden => self
                .failed(Reason::Rejected, failed.message)
                .with_status(answer.status),
            _ => failed,
        }
    }

    /// A GET whose answer is text, such as a log, its redirects followed as `bytes` follows them.
    pub async fn text(&self, url: &str) -> Result<String, ConnectorFailed> {
        Ok(decoded(&self.bytes(url, ANSWER_LIMIT).await?))
    }

    /// A GET whose answer is its headers, such as who Bitbucket Data Center says is signed in.
    pub async fn headers(&self, url: &str) -> Result<Headers, ConnectorFailed> {
        let answer = self.call("GET", url, Call::default()).await?;
        self.success(&answer)?;
        Ok(answer.headers)
    }

    /// A GraphQL query or mutation; its `data` read as a shape, its `errors` classified.
    pub async fn graphql<S: Shape>(
        &self,
        url: &str,
        query: &str,
        variables: Value,
    ) -> Result<S, ConnectorFailed> {
        let body = json!({ "query": query, "variables": variables });
        let call = Call {
            body: Some(&body),
            ..Call::default()
        };
        let answer = self.call("POST", url, call).await?;
        // A GraphQL service may say what went wrong in a 400 or a 200 alike.
        let Ok(envelope) = self.decode::<Envelope>(&decoded(&answer.body)) else {
            self.success(&answer)?;
            return Err(self.invalid("The answer was not GraphQL"));
        };
        let data = envelope.data.flatten().unwrap_or_default();
        if let Some(first) = envelope.errors.iter().flatten().next() {
            let failed = graphql_failure(self.product, first, answer.status);
            // A mutation that answered some field may have done that part: never a refusal, its words kept for the log. One
            // whose every field came back null (GitHub's `{ enqueuePullRequest: null }`) did none of it, and is refused as
            // it says.
            if is_mutation(query) && answered_any(&data) {
                return Err(self.invalid(&format!(
                    "The mutation returned partial data with errors: {}",
                    failed.message
                )));
            }
            if failed.reason == Reason::RateLimited {
                return Err(ConnectorFailed {
                    retry_at: retry_at_of(&answer.headers, self.now()),
                    ..failed.with_status(answer.status)
                });
            }
            return Err(failed);
        }
        self.success(&answer)?;
        self.read(&data)
    }
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `url.host`: its port too, where it isn't its scheme's own.
pub(crate) fn host_of(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    url.port()
        .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"))
}

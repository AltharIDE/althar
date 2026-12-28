//! A case the TypeScript kept (packages/connectors/tests/held.ts), played again: what stands behind an adapter here answers
//! as it did there, and hears whether the same is asked of it, in the same order, with the same sign-in, at the same time.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_connectors::code_hosts::branch_copy::{BranchAt, CopyMerge, CopyMerged, MergeInCopy};
use althar_connectors::credentials::{AdapterOptions, Credential, Credentials};
use althar_connectors::errors::{
    CallRefused, ConnectorFailed, NotCalled, NotSignedIn, Reason, SignInEnded,
};
use althar_connectors::http::{Fetch, Headers, NoReply, Redirects, Request, Response, UNANSWERED};
use althar_connectors::json::{Fields, stringify};
use althar_connectors::model::{Asked, PushTarget};
use althar_connectors::secret::Secret;
use althar_kit::clock::{Clock as _, SteppedClock};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A case: what an adapter was made with, each call made of it, and what each ended as.
#[derive(Deserialize)]
pub struct Case {
    pub name: String,
    pub input: Input,
    pub output: Vec<Value>,
}

#[derive(Deserialize)]
pub struct Input {
    pub make: String,
    pub options: Value,
    pub steps: Vec<Step>,
}

/// One call, and all that was asked of what stands behind the adapter for it.
#[derive(Clone, Deserialize)]
pub struct Step {
    pub call: String,
    pub input: Vec<Value>,
    now: i64,
    credentials: Vec<Value>,
    asked: Vec<Sent>,
    merges: Vec<Value>,
}

impl Step {
    /// A call that asks nothing of anything behind the adapter, as a fake's do.
    pub fn of(call: &str, input: Vec<Value>) -> Self {
        Self {
            call: call.to_owned(),
            input,
            now: 0,
            credentials: Vec::new(),
            asked: Vec::new(),
            merges: Vec::new(),
        }
    }
}

#[derive(Clone, Deserialize)]
struct Sent {
    #[serde(default)]
    after: i64,
    method: String,
    url: String,
    headers: Fields,
    body: Option<String>,
    bytes: Option<String>,
    redirect: Option<String>,
    answered: Answered,
}

#[derive(Clone, Deserialize)]
struct Answered {
    status: Option<u16>,
    #[serde(default)]
    headers: Fields,
    text: Option<String>,
    bytes: Option<String>,
    breaks: Option<String>,
    failed: Option<String>,
    #[serde(default)]
    never: bool,
}

#[derive(Default)]
struct Playing {
    step: Option<Step>,
    credentials: usize,
    asked: usize,
    merges: usize,
    /// What was asked that wasn't there.
    differs: Vec<String>,
}

/// What stands behind an adapter while a case is played.
#[derive(Clone, Default)]
pub struct Stage {
    playing: Arc<Mutex<Playing>>,
    pub clock: SteppedClock,
}

fn text(fields: &Fields, name: &str) -> String {
    fields[name].as_str().expect("a text").to_owned()
}

/// A credential as the vectors hold one.
pub fn credential(kept: &Value) -> Credential {
    let kept = kept.as_object().expect("a credential");
    let token = Secret::new(text(kept, "token"));
    match kept["kind"].as_str() {
        Some("bearer") => Credential::Bearer { token },
        Some("key") => Credential::Key { token },
        Some("basic") => Credential::Basic {
            user: text(kept, "user"),
            token,
        },
        Some("app") => Credential::App {
            key: Secret::new(text(kept, "key")),
            token,
        },
        other => panic!("no credential is of kind {other:?}"),
    }
}

/// Something the vectors hold, read as what the crate has for it.
pub fn read<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_else(|wrong| panic!("{wrong} in {value}"))
}

impl Stage {
    fn lock(&self) -> MutexGuard<'_, Playing> {
        self.playing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// An adapter's options, as a case keeps them, with this behind it.
    pub fn options(&self, kept: &Value) -> AdapterOptions {
        let text = |name: &str| kept[name].as_str().unwrap_or_default().to_owned();
        AdapterOptions {
            fetch: Arc::new(self.clone()),
            api_url: text("apiUrl"),
            web_url: text("webUrl"),
            credentials: Arc::new(self.clone()),
            clock: self.clock.shared(),
            merge: Arc::new(self.clone()),
        }
    }

    fn matches(&self, playing: &mut Playing, request: &Request) -> Option<Answered> {
        let step = playing
            .step
            .clone()
            .unwrap_or_else(|| panic!("asked outside any call"));
        let at = playing.asked;
        playing.asked += 1;
        let mut sent: Vec<(String, String)> = request
            .headers
            .iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        if let Some(signed) = &request.authorization {
            sent.push(("authorization".to_owned(), signed.told().to_owned()));
        }
        sent.sort();
        let Some(wanted) = step.asked.get(at) else {
            let more = format!("one more request: {} {}", request.method, request.url);
            playing.differs.push(more);
            return None;
        };
        let mut headers: Vec<(String, String)> = wanted
            .headers
            .iter()
            .map(|(name, value)| (name.clone(), value.as_str().expect("a header").to_owned()))
            .collect();
        headers.sort();
        let body = match (&wanted.body, &wanted.bytes) {
            (Some(text), _) => Some(text.clone().into_bytes()),
            (None, Some(held)) => Some(STANDARD.decode(held).expect("base64")),
            (None, None) => None,
        };
        let body_of =
            |body: Option<&[u8]>| body.map(|body| String::from_utf8_lossy(body).into_owned());
        // A sign-in's form carries a refresh token or a code: the TypeScript leaves its redirects to `fetch`, and the Rust
        // follows none.
        let form = wanted.headers.get("content-type").and_then(Value::as_str)
            == Some("application/x-www-form-urlencoded");
        // One that is an error is a redirect the Rust is shown, and takes for no success.
        let told = matches!(wanted.redirect.as_deref(), Some("manual" | "error"));
        let manual = form || told;
        let pairs = [
            ("method", wanted.method.clone(), request.method.clone()),
            ("url", wanted.url.clone(), request.url.clone()),
            ("headers", format!("{headers:?}"), format!("{sent:?}")),
            (
                "body",
                format!("{:?}", body_of(body.as_deref())),
                format!("{:?}", body_of(request.body.as_deref())),
            ),
            (
                "redirects",
                manual.to_string(),
                (request.redirects == Redirects::Manual).to_string(),
            ),
            (
                "after",
                wanted.after.to_string(),
                (self.clock.now_millis() - step.now).to_string(),
            ),
        ];
        for (what, wanted, sent) in pairs {
            if wanted != sent {
                playing.differs.push(format!(
                    "request {at}'s {what}\n      TypeScript: {wanted}\n      Rust:       {sent}"
                ));
            }
        }
        Some(wanted.answered.clone())
    }

    /// Plays one call: what it gave, and what of it differed. Time goes by only when nothing else can happen.
    async fn play(
        &self,
        step: &Step,
        call: impl Future<Output = Option<Value>>,
    ) -> (Option<Value>, Vec<String>) {
        self.clock.advance_to(step.now).await;
        *self.lock() = Playing {
            step: Some(step.clone()),
            ..Playing::default()
        };
        let mut call = std::pin::pin!(call);
        let said = loop {
            tokio::select! {
                biased;
                said = &mut call => break said,
                () = still() => {
                    let by = self.next();
                    self.clock.advance(by).await;
                    tokio::time::advance(by).await;
                }
            }
        };
        let playing = std::mem::take(&mut *self.lock());
        let mut differs = playing.differs;
        let counts = [
            ("requests", step.asked.len(), playing.asked),
            ("credentials", step.credentials.len(), playing.credentials),
            ("merges", step.merges.len(), playing.merges),
        ];
        for (what, wanted, made) in counts {
            if wanted != made {
                differs.push(format!("{what}: {wanted} in the TypeScript, {made} here"));
            }
        }
        (said, differs)
    }

    /// Plays one call of an adapter: what it gave, and all in which it isn't what the TypeScript did.
    pub async fn compare(
        &self,
        made: &dyn Play,
        step: &Step,
        wanted: &Value,
    ) -> (Value, Vec<String>) {
        let (said, mut differs) = self.play(step, made.play(step)).await;
        let said = said.unwrap_or_else(|| json!("no such call"));
        if said != *wanted {
            differs.push(format!(
                "the answer\n      TypeScript: {}\n      Rust:       {}",
                stringify(wanted),
                stringify(&said)
            ));
        }
        (said, differs)
    }

    /// How far the clock goes when all waits on it: to when the next request was sent, or a second on.
    fn next(&self) -> Duration {
        let playing = self.lock();
        let Some(step) = &playing.step else {
            return Duration::from_secs(1);
        };
        let next = step.asked.get(playing.asked);
        let until = next.map(|next| step.now + next.after - self.clock.now_millis());
        let until = until
            .and_then(|until| u64::try_from(until).ok())
            .filter(|until| *until > 0);
        until.map_or(Duration::from_secs(1), Duration::from_millis)
    }
}

/// Long enough for whatever can happen without time going by to have happened.
async fn still() {
    for _ in 0..64 {
        tokio::task::yield_now().await;
    }
}

impl Fetch for Stage {
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        let answered = {
            let mut playing = self.lock();
            self.matches(&mut playing, &request)
        };
        Box::pin(async move {
            // An answer takes a while: what is asked at once is asked before any of it is answered.
            tokio::task::yield_now().await;
            let answered = answered.ok_or(UNANSWERED)?;
            if answered.never {
                std::future::pending::<()>().await;
            }
            if let Some(why) = answered.failed {
                return Err(NoReply(why.leak()));
            }
            let headers = answered.headers.iter();
            let headers: Headers = headers
                .map(|(name, value)| (name, value.as_str().expect("a header")))
                .collect();
            let status = answered.status.expect("a status");
            if let Some(why) = answered.breaks {
                return Ok(Response {
                    status,
                    headers,
                    body: stream::iter([Err(NoReply(why.leak()))]).boxed(),
                });
            }
            let body = match (answered.text, answered.bytes) {
                (Some(text), _) => Bytes::from(text),
                (None, Some(held)) => Bytes::from(STANDARD.decode(held).expect("base64")),
                (None, None) => Bytes::new(),
            };
            Ok(Response::whole(status, headers, body))
        })
    }
}

impl Credentials for Stage {
    fn credential(&self) -> Asked<'_, Credential> {
        let mut playing = self.lock();
        let at = playing.credentials;
        playing.credentials += 1;
        let step = playing.step.as_ref().expect("asked within a call");
        let given = match step.credentials.get(at) {
            Some(kept) if kept.get("failed").is_some() => Err(failure(&kept["failed"])),
            Some(kept) => Ok(credential(kept)),
            None => Ok(Credential::Key {
                token: Secret::new("one more than the TypeScript asked for"),
            }),
        };
        Box::pin(std::future::ready(given))
    }
}

/// A failure the vectors hold.
pub fn failure(kept: &Value) -> ConnectorFailed {
    let status = kept["status"]
        .as_u64()
        .and_then(|status| u16::try_from(status).ok());
    ConnectorFailed {
        status,
        ..ConnectorFailed::new(
            read(&kept["product"]),
            read::<Reason>(&kept["reason"]),
            kept["message"].as_str().unwrap_or_default(),
        )
    }
}

/// Where git pushes, its sign-in told: only a test tells it.
pub fn target(to: &PushTarget) -> Value {
    json!({ "url": to.url, "header": to.header.as_ref().map(Secret::told) })
}

fn branch_at(branch: &BranchAt) -> Value {
    json!({ "target": target(&branch.target), "branch": branch.branch })
}

impl MergeInCopy for Stage {
    fn merge(&self, merge: CopyMerge) -> BoxFuture<'_, CopyMerged> {
        let mut playing = self.lock();
        let at = playing.merges;
        playing.merges += 1;
        let step = playing.step.as_ref().expect("merged within a call");
        let kept = step.merges.get(at).cloned().unwrap_or_default();
        let mut into = branch_at(&merge.into);
        into["head"] = json!(merge.head);
        let asked = json!({ "into": into, "from": branch_at(&merge.from), "push": merge.push });
        if kept["merge"] != asked {
            let wanted = &kept["merge"];
            playing.differs.push(format!(
                "merge {at}\n      TypeScript: {wanted}\n      Rust:       {asked}"
            ));
        }
        let said = &kept["merged"];
        let text = |name: &str| said[name].as_str().map(str::to_owned);
        let merged = match said["outcome"].as_str() {
            Some("updated") => CopyMerged::Updated(text("head").expect("a head")),
            Some("current") => CopyMerged::Current,
            Some("conflict") => CopyMerged::Conflict(read(&said["files"])),
            Some("moved") => CopyMerged::Moved(text("head")),
            _ => CopyMerged::Refused(text("message").unwrap_or_default()),
        };
        Box::pin(std::future::ready(merged))
    }
}

/// A failure as the vectors hold one.
pub trait Failed {
    fn kept(&self) -> Value;
}

fn tagged(tag: &str, failure: &impl Serialize) -> Value {
    let mut kept = serde_json::to_value(failure).expect("a failure is JSON");
    kept["_tag"] = json!(tag);
    kept
}

impl Failed for ConnectorFailed {
    fn kept(&self) -> Value {
        tagged("ConnectorFailed", self)
    }
}

impl Failed for CallRefused {
    fn kept(&self) -> Value {
        tagged("CallRefused", self)
    }
}

impl Failed for SignInEnded {
    fn kept(&self) -> Value {
        let mut kept = tagged("SignInEnded", self);
        // It has no words of its own in the TypeScript.
        kept["message"] = json!("");
        kept
    }
}

impl Failed for NotCalled {
    fn kept(&self) -> Value {
        match self {
            Self::Failed(failed) => failed.kept(),
            Self::Refused(refused) => refused.kept(),
        }
    }
}

impl Failed for NotSignedIn {
    fn kept(&self) -> Value {
        match self {
            Self::Failed(failed) => failed.kept(),
            Self::Ended(ended) => ended.kept(),
        }
    }
}

/// What a call gave, as the vectors hold it.
pub fn ok(value: impl Serialize) -> Option<Value> {
    Some(json!({ "ok": serde_json::to_value(value).expect("an answer is JSON") }))
}

/// What a call that can fail ended as.
pub fn ended<T: Serialize, E: Failed>(result: Result<T, E>) -> Option<Value> {
    match result {
        Ok(value) => ok(value),
        Err(failed) => Some(json!({ "failed": failed.kept() })),
    }
}

/// An adapter, or none, as a case's calls are made of it: what each gave, or none for one it doesn't know.
pub trait Play {
    fn play<'a>(&'a self, step: &'a Step) -> BoxFuture<'a, Option<Value>>;
}

/// The cases of a file.
pub fn cases(file: &str) -> Vec<Case> {
    serde_json::from_str(file).expect("the vectors are JSON")
}

/// Plays every case, each call of it in order, and says at once all that isn't what the TypeScript did.
pub async fn held(cases: &[Case], make: impl Fn(&Stage, &Case) -> Box<dyn Play>) {
    let mut differ = Vec::new();
    let mut steps = 0;
    for case in cases {
        let stage = Stage::default();
        let made = make(&stage, case);
        for (step, wanted) in case.input.steps.iter().zip(&case.output) {
            steps += 1;
            let (_, differs) = stage.compare(made.as_ref(), step, wanted).await;
            if !differs.is_empty() {
                let input = stringify(&json!(step.input));
                let input: String = input.chars().take(600).collect();
                differ.push(format!(
                    "{} :: {} {input}\n    {}",
                    case.name,
                    step.call,
                    differs.join("\n    ")
                ));
            }
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {steps} calls aren't what the TypeScript did:\n{}",
        differ.len(),
        differ
            .iter()
            .take(12)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    );
}

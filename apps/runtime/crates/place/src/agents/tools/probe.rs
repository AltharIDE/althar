//! Althar's own count of one of the person's MCP servers' tools, for the server's sheet in Settings (packages/runtime/src/
//! agents/tools/mcpProbe.ts): it starts the server (or calls its address) as an MCP client would, asks for its tools page by
//! page, and stops it. It is only asked when the person opens a server, may start a server of theirs, and never fails: what
//! it couldn't count is said, in plain words. It takes the spec with its references filled in.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use althar_agents::json::{Texts, parse, stringify};
use althar_agents::processes::ProcessExit;
use althar_agents::registry::LaunchSpec;
use althar_agents::servers::{ServerSpec, ServerTransport};
use althar_agents::system::Computer;
use althar_kit::background::{Background, Exit, Scope};
use althar_kit::js::{self, patterns};
use althar_web::Web;
use futures_util::FutureExt as _;
use futures_util::future::{BoxFuture, Shared};
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::command::command_env;
use super::talking::Talking;

/// What Althar's own check of a server found: how many tools it offers, or why it couldn't count them.
pub type Probed = Result<i64, String>;

/// How long a probe may take, and how much it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub within: Duration,
    pub bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            within: Duration::from_secs(8),
            bytes: 5 * 1024 * 1024,
        }
    }
}

const PROTOCOL: &str = "2025-06-18";
/// The most pages of tools it follows: a server that hands out cursors for ever is counted no further.
const PAGES: usize = 100;
/// How long what was found is kept, in milliseconds, so opening and closing a server's sheet doesn't start it again.
const KEPT_FOR: i64 = 60_000;

const SIGN_IN: &str = "It needs a sign-in first.";
const TOO_MUCH: &str = "It said more than Althar reads before answering.";

patterns! {
    ENDED = new(r"[.!?…]$");
}

fn too_slow(limits: Limits) -> String {
    let seconds = (limits.within.as_secs_f64().round() as u64).max(1);
    let word = if seconds == 1 { "second" } else { "seconds" };
    format!("It didn’t answer in {seconds} {word}.")
}

/// Words as a sentence's end: at most 300 characters, ending in a stop where they had none.
fn sentence(words: &str) -> String {
    let short = if js::length(words) > 300 {
        format!("{}…", js::trim_end(&js::slice_to(words, 299)))
    } else {
        words.to_owned()
    };
    if ENDED.test(&short) {
        short
    } else {
        format!("{short}.")
    }
}

/// Why it didn't start, by the error it answered with.
fn answered_error(error: &Value) -> String {
    let message = error.get("message").and_then(Value::as_str).map(js::trim);
    let first = message.and_then(|message| message.split('\n').next());
    let words = first.filter(|first| !first.is_empty());
    let words = words.unwrap_or("it answered with an error");
    format!("It didn’t start: {}", sentence(words))
}

fn initialize() -> Value {
    json!({
        "protocolVersion": PROTOCOL,
        "capabilities": {},
        "clientInfo": { "name": "althar", "version": "0" },
    })
}

/// One way of sending a server a request and hearing its answer's result.
trait Asks: Send {
    fn request<'a>(
        &'a mut self,
        method: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<Value, String>>;
}

/// Asks for the tools page by page; the count of them all.
async fn count_tools(server: &mut dyn Asks) -> Probed {
    let mut count: i64 = 0;
    let mut cursor: Option<String> = None;
    for _ in 0..PAGES {
        let params = match &cursor {
            Some(cursor) => json!({ "cursor": cursor }),
            None => json!({}),
        };
        let page = server.request("tools/list", params).await?;
        let Some(tools) = page.get("tools").and_then(Value::as_array) else {
            return Err("It answered, but not with a list of tools.".to_owned());
        };
        count = count.saturating_add(i64::try_from(tools.len()).unwrap_or(i64::MAX));
        let next = page.get("nextCursor").and_then(Value::as_str);
        let next = next.filter(|next| !next.is_empty()).map(str::to_owned);
        if next.is_none() || next == cursor {
            break;
        }
        cursor = next;
    }
    Ok(count)
}

/// A message as a line of JSON-RPC.
fn message(mut fields: Value) -> String {
    let mut whole = json!({ "jsonrpc": "2.0" });
    if let (Some(whole), Some(fields)) = (whole.as_object_mut(), fields.as_object_mut()) {
        whole.append(fields);
    }
    stringify(&whole)
}

/// A server that runs as a command, spoken to over its input and output, a JSON-RPC message a line.
struct Command<'a> {
    talking: &'a mut Talking,
    most: usize,
    read: usize,
    /// What it has said that isn't a whole line yet.
    said: Vec<u8>,
    next: i64,
}

impl Command<'_> {
    async fn send(&mut self, fields: Value) {
        self.talking.write(&(message(fields) + "\n")).await;
    }

    /// The next line it says; or why there is no more.
    async fn line(&mut self) -> Result<String, String> {
        loop {
            if let Some(end) = self.said.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.said.drain(..=end).collect();
                return Ok(js::trim(&String::from_utf8_lossy(&line)).to_owned());
            }
            let before = self.said.len();
            if !self.talking.hear(&mut self.said).await {
                let (exit, stderr) = self.talking.over().await;
                return Err(stopped(exit, stderr));
            }
            self.read += self.said.len() - before;
            if self.read > self.most {
                return Err(TOO_MUCH.to_owned());
            }
        }
    }
}

/// Why a server that has gone didn't start, in the first words of its stderr, or how it went.
fn stopped(exit: ProcessExit, stderr: Option<String>) -> String {
    let words = stderr.unwrap_or_else(|| match (exit.code, exit.signal) {
        (Some(code), _) => format!("it exited with code {code}"),
        (None, signal) => {
            let signal = signal.as_deref().unwrap_or("a signal");
            format!("it was stopped by {signal}")
        }
    });
    format!("It didn’t start: {}", sentence(&words))
}

impl Asks for Command<'_> {
    fn request<'a>(
        &'a mut self,
        method: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let id = self.next;
            self.next += 1;
            self.send(json!({ "id": id, "method": method, "params": params }))
                .await;
            loop {
                let line = self.line().await?;
                // A line that isn't JSON-RPC, as a server that logs to its output writes, is no answer.
                let Ok(Value::Object(said)) = parse(&line) else {
                    continue;
                };
                if let (Some(Value::String(asked)), Some(id)) = (said.get("method"), said.get("id"))
                {
                    // A request of the server's own, such as a ping, is answered, so it doesn't wait on Althar.
                    let answer = if asked == "ping" {
                        json!({ "id": id, "result": {} })
                    } else {
                        let why = "Althar only counts the tools.";
                        json!({ "id": id, "error": { "code": -32601, "message": why } })
                    };
                    self.send(answer).await;
                    continue;
                }
                if !is_id(said.get("id"), id) {
                    continue;
                }
                return match said.get("error") {
                    Some(error) => Err(answered_error(error)),
                    None => Ok(said.get("result").cloned().unwrap_or_default()),
                };
            }
        })
    }
}

fn is_id(said: Option<&Value>, id: i64) -> bool {
    said.and_then(Value::as_f64) == Some(id as f64)
}

/// The address a server is at, spoken to over streamable HTTP.
struct Address {
    client: reqwest::Client,
    url: String,
    headers: HeaderMap,
    most: usize,
    next: i64,
}

const NO_REPLY: &str = "The address didn’t answer.";
const NOT_MCP: &str = "It answered, but not as an MCP server does.";
const SESSION: HeaderName = HeaderName::from_static("mcp-session-id");
const VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");

fn no_reply<E>(_: E) -> String {
    NO_REPLY.to_owned()
}

/// A server's headers, none of which is ever printed: a token may be among them.
fn headers_of(headers: Option<&Texts>) -> Result<HeaderMap, String> {
    let mut made = HeaderMap::new();
    for (name, value) in headers.into_iter().flat_map(Texts::iter) {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(no_reply)?;
        let mut value = althar_web::header_value(value).map_err(no_reply)?;
        value.set_sensitive(true);
        made.append(name, value);
    }
    let own = "application/json, text/event-stream";
    made.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    made.insert(ACCEPT, HeaderValue::from_static(own));
    Ok(made)
}

impl Address {
    async fn post(&mut self, fields: Value) -> Result<reqwest::Response, String> {
        let request = self.client.post(&self.url).headers(self.headers.clone());
        let response = request.body(message(fields)).send().await;
        let response = response.map_err(no_reply)?;
        let status = response.status().as_u16();
        if status == 401 || response.headers().contains_key("www-authenticate") {
            return Err(SIGN_IN.to_owned());
        }
        if !response.status().is_success() {
            return Err(format!("The address answered {status}."));
        }
        if let Some(session) = response.headers().get(&SESSION) {
            self.headers.insert(SESSION, session.clone());
        }
        Ok(response)
    }

    /// The JSON-RPC answer to a request, from a reply that is JSON or a stream of server-sent events; read up to the limit.
    async fn answer(&self, mut response: reqwest::Response, id: i64) -> Result<Value, String> {
        if matches!(response.status().as_u16(), 204 | 205) {
            return Err("It answered with nothing.".to_owned());
        }
        let kind = response.headers().get(CONTENT_TYPE);
        let kind = kind.and_then(|kind| kind.to_str().ok()).unwrap_or_default();
        let events = kind.contains("text/event-stream");
        let (mut said, mut read) = (Vec::new(), 0);
        while let Some(more) = response.chunk().await.map_err(no_reply)? {
            read += more.len();
            if read > self.most {
                return Err(TOO_MUCH.to_owned());
            }
            said.extend_from_slice(&more);
            while let Some(event) = events.then(|| next_event(&mut said)).flatten() {
                if let Some(found) = in_event(&event, id) {
                    return Ok(found);
                }
            }
        }
        let last = String::from_utf8_lossy(&said);
        let found = if events {
            in_event(&last.replace("\r\n", "\n"), id)
        } else {
            matching(last.trim_start_matches('\u{feff}'), id)
        };
        found.ok_or_else(|| NOT_MCP.to_owned())
    }
}

/// The next whole event of a stream, taken off its start: it ends at a blank line.
fn next_event(said: &mut Vec<u8>) -> Option<String> {
    let mut line = 0;
    for (at, byte) in said.iter().enumerate() {
        if *byte != b'\n' {
            continue;
        }
        let written = said.get(line..at).unwrap_or_default();
        if matches!(written, b"" | b"\r") && line > 0 {
            let event: Vec<u8> = said.drain(..=at).collect();
            return Some(String::from_utf8_lossy(&event).replace("\r\n", "\n"));
        }
        line = at + 1;
    }
    None
}

/// The answer to a request in an event's data, where it is a `message`.
fn in_event(event: &str, id: i64) -> Option<Value> {
    let mut lines = event.trim_start_matches('\u{feff}').split('\n');
    let kind = lines.clone().find_map(|line| line.strip_prefix("event:"));
    if kind.is_some_and(|kind| js::trim(kind) != "message") {
        return None;
    }
    let data = lines.by_ref().filter_map(|line| line.strip_prefix("data:"));
    let data = data.map(|line| line.strip_prefix(' ').unwrap_or(line));
    matching(&data.collect::<Vec<_>>().join("\n"), id)
}

fn matching(data: &str, id: i64) -> Option<Value> {
    let said = match parse(data).ok()? {
        Value::Array(all) => all,
        one => vec![one],
    };
    let mut said = said.into_iter().filter(Value::is_object);
    said.find(|each| is_id(each.get("id"), id))
}

impl Asks for Address {
    fn request<'a>(
        &'a mut self,
        method: &'a str,
        params: Value,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let id = self.next;
            self.next += 1;
            let asked = json!({ "id": id, "method": method, "params": params });
            let response = self.post(asked).await?;
            let mut answer = self.answer(response, id).await?;
            match answer.get("error") {
                Some(error) => Err(answered_error(error)),
                None => Ok(answer["result"].take()),
            }
        })
    }
}

/// What a probe is made with.
#[derive(Clone)]
pub struct Probe {
    /// This computer, and the environment Althar runs in.
    pub computer: Arc<Computer>,
    pub web: Web,
    pub background: Background,
    pub scope: Arc<Scope>,
    pub limits: Limits,
}

impl Probe {
    async fn command(&self, spec: &ServerSpec, command: &str) -> Probed {
        let env = command_env(&self.computer, &self.computer.env);
        let own: althar_agents::system::Variables = spec.env.iter().flat_map(Texts::iter).collect();
        let launch = LaunchSpec::new(command, spec.args.iter().flatten().cloned());
        let folder = std::env::temp_dir();
        let runs = (&self.background, &self.scope);
        let started = Talking::start(runs, launch, env.with(&own), &folder).await;
        let mut talking = started.map_err(|not| {
            if not.missing {
                format!("It didn’t start: {command} isn’t on this computer.")
            } else {
                format!("It didn’t start: {}", not.why)
            }
        })?;
        let mut server = Command {
            talking: &mut talking,
            most: self.limits.bytes,
            read: 0,
            said: Vec::new(),
            next: 1,
        };
        let asked = async {
            server.request("initialize", initialize()).await?;
            server
                .send(json!({ "method": "notifications/initialized" }))
                .await;
            count_tools(&mut server).await
        };
        let counted = tokio::time::timeout(self.limits.within, asked).await;
        talking.stop(());
        counted.unwrap_or_else(|_| Err(too_slow(self.limits)))
    }

    async fn address(&self, spec: &ServerSpec, url: &str) -> Probed {
        let asked = async {
            let client = self.web.client_within_origin(url).await;
            let mut server = Address {
                client: client.map_err(no_reply)?,
                url: url.to_owned(),
                headers: headers_of(spec.headers.as_ref())?,
                most: self.limits.bytes,
                next: 1,
            };
            server.request("initialize", initialize()).await?;
            server
                .headers
                .insert(VERSION, HeaderValue::from_static(PROTOCOL));
            drop(
                server
                    .post(json!({ "method": "notifications/initialized" }))
                    .await?,
            );
            count_tools(&mut server).await
        };
        let counted = tokio::time::timeout(self.limits.within, asked).await;
        counted.unwrap_or_else(|_| Err(too_slow(self.limits)))
    }

    /// Starts the server (or calls its address), asks it for its tools and stops it, within the limits.
    pub async fn of(&self, spec: &ServerSpec) -> Probed {
        let said = |text: &'_ Option<String>| text.clone().filter(|text| !text.is_empty());
        match spec.transport {
            ServerTransport::Sse => {
                Err("It is a server-sent-events server, which Althar can’t ask.".to_owned())
            }
            ServerTransport::Http => match said(&spec.url) {
                Some(url) => self.address(spec, &url).await,
                None => Err("It has no address.".to_owned()),
            },
            ServerTransport::Stdio => match said(&spec.command) {
                Some(command) => self.command(spec, &command).await,
                None => Err("It has no command.".to_owned()),
            },
        }
    }
}

type Asked = Shared<BoxFuture<'static, Probed>>;

/// What was found, or is being, by the server's whole set-up, with when it was asked.
type Kept = BTreeMap<[u8; 32], (i64, Asked)>;

/// Probes by the server's whole set-up, each kept a minute, and one asked while it runs gets the first one's answer.
/// Cloning them shares them.
#[derive(Clone)]
pub struct Probes {
    probe: Probe,
    kept: Arc<Mutex<Kept>>,
}

/// A server's whole set-up, but whether it is off, whatever order its file has it in.
fn key_of(spec: &ServerSpec) -> [u8; 32] {
    let sorted = |texts: &Option<Texts>| {
        let texts = texts
            .as_ref()
            .map(|texts| texts.iter().collect::<BTreeMap<_, _>>());
        json!(texts)
    };
    let whole = json!([
        spec.name,
        spec.transport,
        spec.command,
        spec.args,
        sorted(&spec.env),
        spec.url,
        sorted(&spec.headers),
        spec.token_variable,
    ]);
    Sha256::digest(stringify(&whole)).into()
}

impl Probes {
    pub fn new(probe: Probe) -> Self {
        Self {
            probe,
            kept: Arc::default(),
        }
    }

    /// What Althar's own check of a server finds, from the last minute's where there is one.
    pub async fn ask(&self, spec: ServerSpec) -> Probed {
        let key = key_of(&spec);
        let now = self.probe.background.clock().now_millis();
        let asked = {
            let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            kept.retain(|_, (at, _)| now - *at < KEPT_FOR);
            let asked =
                kept.entry(key).or_insert_with(|| {
                    let probe = self.probe.clone();
                    let (background, scope) = (probe.background.clone(), probe.scope.clone());
                    let work = background.fork("AgentTools.probe", &scope, async move {
                        probe.of(&spec).await
                    });
                    let found = work.join().map(|exit| match exit {
                        Exit::Done(found) => found,
                        _ => Err("Althar stopped before it answered.".to_owned()),
                    });
                    (now, found.boxed().shared())
                });
            asked.1.clone()
        };
        asked.await
    }
}

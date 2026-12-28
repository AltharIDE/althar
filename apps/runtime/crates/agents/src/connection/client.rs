//! What Althar hears of one agent, by session: what the agent says and asks, put in each session's inbox in the order
//! it came, and what is remembered of it for what it asks next.
//!
//! Everything that reaches a session goes into its inbox the moment it is read: updates, permission answers, and the end
//! of each prompt. One reader per session takes from it, so a permission answer never overtakes the tool call it
//! answers, and a turn's last update never follows its end.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use agent_client_protocol_schema::v1::{RequestPermissionRequest, ToolKind};
use althar_kit::background::{Background, Scope};
use althar_kit::js;
use serde::Deserialize as _;
use serde_json::Value;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::background::{STOP, Taken, take_background};
use super::events::SessionEvent;
use super::rpc::{Peer, Reply, Rpc, invalid_params, method_not_found};
use super::session::SessionState;
use super::{Asks, Checkpoint, Decides};
use crate::failures::{AgentError, AgentExited, AgentRequestFailed, Now, classify, raw_of};
use crate::json::{filled, text, words};
use crate::processes::{ProcessExit, StderrTail};
use crate::registry::PermissionMeanings;

/// How long a request that failed waits to hear that its agent has gone, which says more than its error.
const GONE_WITHIN: Duration = Duration::from_millis(250);

/// How long an agent is given to stop what a session left running.
const STOPPED_WITHIN: Duration = Duration::from_secs(2);

/// How long an agent is given to close a session: it stops the servers it started, which takes some a few seconds each.
const CLOSED_WITHIN: Duration = Duration::from_secs(10);

/// What reaches a session from the agent, in the order it arrived.
pub(super) enum Inbound {
    Update(Value),
    Event(Box<SessionEvent>),
    /// What was answered to a permission request.
    Answered(Box<Answered>),
    Stopped(Value),
    PromptFailed(Value),
}

/// A permission request's answer, and what its turn has to know of it.
pub(super) struct Answered {
    pub(super) event: SessionEvent,
    pub(super) allowed: bool,
    /// The refusal as the agent is told it at the turn's end, where it isn't told in the refused call itself.
    pub(super) resume_with: Option<String>,
    /// The refusal as the agent is told it.
    pub(super) refused_because: Option<String>,
    /// The refusal as the person reads it.
    pub(super) refusal: Option<String>,
    pub(super) stops: bool,
}

/// A request of the agent's waiting for the person or the rules.
pub(super) struct Pending {
    /// The event its withdrawal records, and the session it is recorded in.
    withdraws: Option<(String, SessionEvent)>,
    settled: AtomicBool,
    dropped: CancellationToken,
}

impl Pending {
    pub(super) fn new(withdraws: Option<(String, SessionEvent)>) -> Arc<Self> {
        Arc::new(Self {
            withdraws,
            settled: AtomicBool::new(false),
            dropped: CancellationToken::new(),
        })
    }

    /// Settles it, once: whether it wasn't yet.
    pub(super) fn settle(&self) -> bool {
        !self.settled.swap(true, Ordering::SeqCst)
    }

    /// Drops it. Recorded the moment it is, before the agent can end its turn.
    pub(super) fn let_go(&self, client: &Client) {
        if let Some((session, event)) = &self.withdraws
            && self.settle()
        {
            client.receive(session, Inbound::Event(Box::new(event.clone())));
        }
        self.dropped.cancel();
    }

    /// Over once it is dropped.
    pub(super) async fn dropped(&self) {
        self.dropped.cancelled().await;
    }
}

/// What a tool call said about itself. Codex asks permission for an MCP tool with no title or input of its own; the call
/// it asks about said both when it began, so the request takes them from it.
#[derive(Clone, Default)]
pub(super) struct Known {
    pub(super) title: Option<String>,
    kind: Option<ToolKind>,
    raw_input: Option<Value>,
}

/// What the agent has said in its turn: its words since its last tool call, and the last it said before that. A question
/// it asks carries them, as what it said before asking.
#[derive(Default)]
struct Said {
    current: String,
    last: String,
}

#[derive(Default)]
struct Heard {
    sessions: HashMap<String, Arc<SessionState>>,
    /// What arrived for a session before `session/new` returned, kept while one is starting.
    early: HashMap<String, Vec<Inbound>>,
    starting: usize,
    /// The commands each session left running, as the agent last said, so closing it can stop them.
    left_running: HashMap<String, Vec<String>>,
    /// Permission requests and questions waiting for an answer, by session.
    waiting: HashMap<String, Vec<Arc<Pending>>>,
    /// A call is kept until it ends, or its session does: what it said, the whole file of a write among it, is asked
    /// about only while it runs.
    calls: HashMap<String, HashMap<String, Known>>,
    said: HashMap<String, Said>,
}

/// Althar's end of one connection.
pub(super) struct Client {
    pub(super) background: Background,
    pub(super) rpc: Rpc,
    /// Where the connection's own work runs.
    pub(super) work: Scope,
    /// Where questions wait: longer than the connection, as its agent going isn't the agent withdrawing them (ADR-021).
    pub(super) asking: Arc<Scope>,
    pub(super) permissions: PermissionMeanings,
    pub(super) fails_in_text: Option<String>,
    pub(super) on_permission: Decides,
    pub(super) on_question: Option<Asks>,
    pub(super) checkpoint: Option<Checkpoint>,
    heard: Mutex<Heard>,
    /// How the agent went, once it has.
    pub(super) gone: watch::Receiver<Option<ProcessExit>>,
    /// Whether it may say so a moment after its connection closed: it is a process.
    pub(super) exits: bool,
    pub(super) stderr: Option<StderrTail>,
    /// Sessions being closed, which the connection waits for.
    releasing: TaskTracker,
}

/// What a client is made of.
pub(super) struct Parts {
    pub(super) background: Background,
    pub(super) rpc: Rpc,
    pub(super) asking: Arc<Scope>,
    pub(super) permissions: PermissionMeanings,
    pub(super) fails_in_text: Option<String>,
    pub(super) on_permission: Decides,
    pub(super) on_question: Option<Asks>,
    pub(super) checkpoint: Option<Checkpoint>,
    pub(super) gone: watch::Receiver<Option<ProcessExit>>,
    pub(super) exits: bool,
    pub(super) stderr: Option<StderrTail>,
}

impl Client {
    pub(super) fn new(parts: Parts) -> Arc<Self> {
        Arc::new(Self {
            background: parts.background,
            rpc: parts.rpc,
            work: Scope::new(),
            asking: parts.asking,
            permissions: parts.permissions,
            fails_in_text: parts.fails_in_text,
            on_permission: parts.on_permission,
            on_question: parts.on_question,
            checkpoint: parts.checkpoint,
            heard: Mutex::default(),
            gone: parts.gone,
            exits: parts.exits,
            stderr: parts.stderr,
            releasing: TaskTracker::new(),
        })
    }

    fn heard(&self) -> MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The time, as a limit's reset is read by.
    pub(super) fn now(&self) -> Now {
        Now::at(self.background.clock().now_millis())
    }

    /// `work`, where it is over within `time`.
    pub(super) async fn within<F: Future>(&self, time: Duration, work: F) -> Option<F::Output> {
        tokio::select! {
            biased;
            done = work => Some(done),
            () = self.background.clock().sleep(time) => None,
        }
    }

    pub(super) fn receive(&self, session: &str, inbound: Inbound) {
        let mut heard = self.heard();
        if let Some(state) = heard.sessions.get(session) {
            state.inbox.offer(inbound);
        } else if heard.starting > 0 {
            let early = heard.early.entry(session.to_owned()).or_default();
            early.push(inbound);
        }
    }

    /// A session is being started: what comes for one not known yet is kept until none is.
    pub(super) fn starting(self: &Arc<Self>) -> Starting {
        self.heard().starting += 1;
        Starting(self.clone())
    }

    /// A session has started: what came for it before is the first it reads.
    pub(super) fn started(&self, session: &str, state: &Arc<SessionState>) {
        let mut heard = self.heard();
        state
            .inbox
            .offer_all(heard.early.remove(session).unwrap_or_default());
        heard.sessions.insert(session.to_owned(), state.clone());
    }

    /// A new turn: what it says before a question is of this turn only.
    pub(super) fn turn_begins(&self, session: &str) {
        self.heard().said.remove(session);
    }

    /// Drops everything a session waits for an answer to.
    pub(super) fn let_go(&self, session: &str) {
        let waiting = self.heard().waiting.get(session).cloned();
        for pending in waiting.unwrap_or_default() {
            pending.let_go(self);
        }
    }

    pub(super) fn waits(&self, session: &str, pending: &Arc<Pending>) {
        let mut heard = self.heard();
        let waiting = heard.waiting.entry(session.to_owned()).or_default();
        waiting.push(pending.clone());
    }

    pub(super) fn waits_no_more(&self, session: &str, pending: &Arc<Pending>) {
        if let Some(waiting) = self.heard().waiting.get_mut(session) {
            waiting.retain(|one| !Arc::ptr_eq(one, pending));
        }
    }

    /// What the agent said just before: since its last tool call, or else the last it said before that, in this turn.
    pub(super) fn said_before(&self, session: &str) -> Option<String> {
        let heard = self.heard();
        let said = heard.said.get(session)?;
        let said = [&said.current, &said.last].map(|text| js::trim(text));
        let said = said.into_iter().find(|text| !text.is_empty())?;
        Some(said.to_owned())
    }

    pub(super) fn known(&self, session: &str, call: &str) -> Option<Known> {
        self.heard().calls.get(session)?.get(call).cloned()
    }

    /// What an update says of a tool call, kept for what is asked about it, and its words, for a question's.
    fn remember(&self, session: &str, update: &Value) {
        let get = |key: &str| update.get(key);
        let kind = get("sessionUpdate").and_then(Value::as_str);
        let mut heard = self.heard();
        match kind {
            Some("agent_message_chunk") => {
                let content = get("content").and_then(Value::as_object);
                if text(content, "type") == Some("text") {
                    let said = heard.said.entry(session.to_owned()).or_default();
                    said.current += text(content, "text").unwrap_or_default();
                }
            }
            Some("tool_call") => {
                let said = heard.said.entry(session.to_owned()).or_default();
                let current = std::mem::take(&mut said.current);
                if !js::trim(&current).is_empty() {
                    said.last = current;
                }
            }
            _ => {}
        }
        if !matches!(kind, Some("tool_call" | "tool_call_update")) {
            return;
        }
        let Some(call) = get("toolCallId").and_then(Value::as_str) else {
            return;
        };
        let calls = heard.calls.entry(session.to_owned()).or_default();
        if let Some("completed" | "failed") = get("status").and_then(Value::as_str) {
            calls.remove(call);
            return;
        }
        let known = calls.entry(call.to_owned()).or_default();
        if let Some(title) = filled(get("title")) {
            known.title = Some(title.to_owned());
        }
        if let Some(kind) = get("kind").and_then(|kind| ToolKind::deserialize(kind).ok()) {
            known.kind = Some(kind);
        }
        if let Some(input) = get("rawInput").filter(|input| !input.is_null()) {
            known.raw_input = Some(input.clone());
        }
    }

    /// A permission request with what it leaves out, from the tool call it is about.
    fn described(&self, mut params: RequestPermissionRequest) -> RequestPermissionRequest {
        let call = &mut params.tool_call;
        let known = self.known(
            &params.session_id.to_string(),
            &call.tool_call_id.to_string(),
        );
        let Some(known) = known else { return params };
        let said = &mut call.fields;
        if said.title.as_deref().is_none_or(str::is_empty) {
            said.title = known.title;
        }
        said.kind = said.kind.or(known.kind);
        if said.raw_input.is_none() {
            said.raw_input = known.raw_input;
        }
        params
    }

    fn left_running(&self, session: &str, event: SessionEvent) {
        {
            let mut heard = self.heard();
            let running = heard.left_running.entry(session.to_owned()).or_default();
            match &event {
                SessionEvent::BackgroundStarted { id, .. } if !running.contains(id) => {
                    running.push(id.clone());
                }
                SessionEvent::BackgroundEnded { id, .. } => running.retain(|one| one != id),
                _ => {}
            }
        }
        self.receive(session, Inbound::Event(Box::new(event)));
    }

    /// An agent's error made an agent that has gone, or a classified request failure.
    pub(super) async fn failure(&self, method: &str, cause: Value) -> AgentError {
        let mut gone = self.gone.clone();
        let exit = if self.exits {
            let gone = async { gone.wait_for(Option::is_some).await.ok()?.clone() };
            self.within(GONE_WITHIN, gone).await.flatten()
        } else {
            self.rpc.is_closed().then(ProcessExit::default)
        };
        if let Some(exit) = exit {
            let stderr = self.stderr.as_ref().map(StderrTail::text);
            return AgentError::Exited(AgentExited {
                code: exit.code,
                signal: exit.signal,
                stderr: stderr.unwrap_or_default(),
                reason: exit.reason,
            });
        }
        let classified = classify(&cause, &self.now());
        AgentError::RequestFailed(AgentRequestFailed {
            method: method.to_owned(),
            failure: classified.failure,
            message: classified.message,
            resets_at: classified.resets_at,
            raw: raw_of(&cause),
        })
    }

    /// Asks the agent something. Cut short, the agent is asked to drop it.
    pub(super) async fn call(&self, method: &str, params: Value) -> Result<Value, AgentError> {
        match self.rpc.ask(method, params).await {
            Ok(answer) => Ok(answer),
            Err(cause) => Err(self.failure(method, cause).await),
        }
    }

    /// Asks the agent to stop a command a session left running; whether it did.
    pub(super) async fn stop_background(
        &self,
        session: &str,
        id: &str,
    ) -> Result<bool, AgentError> {
        let params = serde_json::json!({ "sessionId": session, "asyncTaskId": id });
        let answer = self.call(STOP, params).await?;
        Ok(answer.get("stopped") == Some(&Value::Bool(true)))
    }

    /// Closes a session, whoever asks for it first: what it left running is stopped, and the agent told. Over once that
    /// is done, and done whether or not this is waited for.
    pub(super) fn release(self: &Arc<Self>, session: &str, closes: bool) -> Option<Releasing> {
        let (state, running) = {
            let mut heard = self.heard();
            let state = heard.sessions.remove(session)?;
            heard.waiting.remove(session);
            heard.said.remove(session);
            heard.calls.remove(session);
            (state, heard.left_running.remove(session))
        };
        state.over();
        // Outside a runtime there is nothing to ask the agent with: what holds its process kills it.
        tokio::runtime::Handle::try_current().ok()?;
        let (client, session) = (self.clone(), session.to_owned());
        let held = self.releasing.token();
        let work = async move {
            let _held = held;
            // What it left running is stopped first: it runs in a process group of its own, which stopping the agent's
            // misses.
            for id in running.unwrap_or_default() {
                if client.rpc.is_closed() {
                    break;
                }
                let stop = client.stop_background(&session, &id);
                let _ = client.within(STOPPED_WITHIN, stop).await;
            }
            if closes && !client.rpc.is_closed() {
                let params = serde_json::json!({ "sessionId": session });
                let close = client.rpc.ask("session/close", params);
                let _ = client.within(CLOSED_WITHIN, close).await;
            }
        };
        let work = self
            .background
            .fork("closing an agent's session", &self.work, work);
        Some(Releasing(work))
    }

    /// Closes every session still open, and waits for those being closed.
    pub(super) async fn release_all(self: &Arc<Self>, closes: bool) {
        let open: Vec<String> = self.heard().sessions.keys().cloned().collect();
        for session in open {
            self.release(&session, closes);
        }
        self.releasing.close();
        self.releasing.wait().await;
    }
}

/// A session being closed.
pub(super) struct Releasing(althar_kit::background::Work<()>);

impl Releasing {
    pub(super) async fn over(self) {
        self.0.join().await;
    }
}

/// A session being started.
pub(super) struct Starting(Arc<Client>);

impl Drop for Starting {
    fn drop(&mut self) {
        let mut heard = self.0.heard();
        heard.starting -= 1;
        if heard.starting == 0 {
            heard.early.clear();
        }
    }
}

/// What the reader of the agent's messages tells the client.
pub(super) struct Listening(pub(super) Arc<Client>);

impl Peer for Listening {
    fn notified(&self, method: &str, params: Option<Value>) {
        if method != "session/update" {
            return;
        }
        match take_background(params.as_ref()) {
            Taken::Heard(session, event) => return self.0.left_running(&session, *event),
            Taken::Unheard => return,
            Taken::NotIt => {}
        }
        let Some(Value::Object(mut params)) = params else {
            return;
        };
        let update = params.shift_remove("update");
        if let (Some(session), Some(update)) =
            (params.get("sessionId").and_then(Value::as_str), update)
        {
            self.0.remember(session, &update);
            self.0.receive(session, Inbound::Update(update));
        }
    }

    fn asked(&self, method: &str, params: Option<Value>, reply: Reply) {
        let client = &self.0;
        let params = params.unwrap_or_default();
        match method {
            "session/request_permission" => {
                let params = match RequestPermissionRequest::deserialize(&params) {
                    Ok(params) => params,
                    Err(error) => return reply.send(Err(invalid_params(&error.to_string()))),
                };
                let asks = client.permissions.questions.as_deref();
                let call = params.tool_call.tool_call_id.to_string();
                if asks.is_some_and(|start| call.starts_with(start)) {
                    client.ask_choice(params, reply);
                } else {
                    client.answer_permission(client.described(params), reply);
                }
            }
            "elicitation/create" => client.ask_question(&params, reply),
            method => reply.send(Err(method_not_found(method))),
        }
    }
}

/// A tool call's title, where it says something.
pub(super) fn titled(title: Option<&str>) -> Option<String> {
    words(title.map(Value::from).as_ref()).map(str::to_owned)
}

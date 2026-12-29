//! What a session's agent says, in a turn or between, beyond what its thread keeps of it (`heardPlan`, `heardWork`,
//! `heardBackground`, packages/runtime/src/sessions/sessions.ts): what the session costs and how its account's plan stands,
//! whether it is at work outside a turn, and what it leaves running, with where that answers once its output says.

use std::path::Path;
use std::sync::Arc;

use althar_agents::connection::{BackgroundEnd, SessionEvent, ToolCallStatus};
use althar_kit::background::{Loop, Queue};
use althar_kit::clock::iso_of_millis;
use althar_record::json::Json;
use althar_record::sql;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::Core;
use super::left_running::{
    LeftEnded, LeftRunning, command_of_call, exit_code_in, printed_more, serving_at, tail_of,
};
use super::running::{Running, StopRequest};
use crate::state::limits::{SERVING_EVERY, SERVING_TRIES};

/// A call's item, what it says, and where what it printed is kept.
type CallItem = (String, Option<Json>, Option<String>);

impl Core {
    /// Hears what comes between turns, for as long as the session runs.
    pub(super) async fn hear_between(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
        events: &Queue<SessionEvent>,
    ) {
        while let Ok(event) = looping.take(events).await {
            let lost = matches!(
                &event,
                SessionEvent::AgentFailure {
                    connection_lost: Some(true),
                    ..
                }
            );
            if lost && !running.in_turn() {
                running.now().stopping = true;
                running.ask_to_stop(StopRequest::Lost);
                continue;
            }
            looping.round(self.heard_between(running, event)).await;
        }
    }

    async fn heard_between(self: &Arc<Self>, running: &Arc<Running>, event: SessionEvent) {
        running.now().context.heard(&running.thread, &event);
        self.heard_plan(running, &event);
        if let Err(error) = running.between.record(&event).await {
            tracing::warn!(session = running.session_id, %error, "Could not record an agent event");
        }
        self.heard_work(running, &event);
        self.heard_background(running, &event).await;
        self.live.tell(LiveEvent::Agent {
            thread_id: running.thread_id().to_owned(),
            event: Arc::new(event),
        });
    }

    /// Keeps what the session costs, how its account's plan stands, and what it says of one of the person's servers.
    pub(super) fn heard_plan(self: &Arc<Self>, running: &Running, event: &SessionEvent) {
        let windows = match event {
            SessionEvent::PlanWindows { windows } => Some(windows),
            SessionEvent::ContextUsage {
                cost, plan_windows, ..
            } => {
                if let Some(cost) = cost {
                    self.keep_cost(running, cost.amount, &cost.currency);
                }
                plan_windows.as_ref()
            }
            SessionEvent::Notice {
                title,
                description,
                server: Some(server),
                ..
            } => {
                let words = [Some(title.as_str()), description.as_deref()];
                let words = words
                    .into_iter()
                    .flatten()
                    .filter(|words| !words.trim().is_empty());
                let why: Vec<&str> = words.collect();
                self.outfit.server_said(server, &why.join(" "));
                None
            }
            _ => None,
        };
        let Some(windows) = windows.cloned() else {
            return;
        };
        let (agents, account) = (self.agents.clone(), running.account.clone());
        let heard = async move { agents.heard(&account, windows).await };
        self.background
            .fork("Sessions.heardPlan", &self.scope, heard);
    }

    fn keep_cost(&self, running: &Running, amount: f64, currency: &str) {
        let known = running.now().cost.replace(amount) == Some(amount);
        if !amount.is_finite() || amount < 0.0 || known {
            return;
        }
        let (ledger, session) = (self.ledger.clone(), running.session_id.clone());
        let currency = currency.to_owned();
        let kept = async move {
            let kept = ledger.write(None, move |writing| {
                writing.run(
                    sql!("UPDATE provider_sessions SET reported_cost = ?1, reported_currency = ?2 WHERE id = ?3"),
                    (amount, currency, session),
                )?;
                Ok::<_, ActError>(())
            });
            if let Err(error) = kept.await {
                tracing::warn!(%error, "Could not keep what a session cost");
            }
        };
        self.background
            .fork("Sessions.heardCost", &self.scope, kept);
    }

    /// Keeps that the agent is at work outside a turn Althar sent, from an event it streamed between turns: it speaks, or
    /// makes a call and has not finished it. Nothing says when such a turn ends, so it is taken as over once the agent has
    /// said nothing for a while. What it says just after its turn ended is that turn's last words, heard late: no more work,
    /// unless it begins a call.
    pub(super) fn heard_work(&self, running: &Running, event: &SessionEvent) {
        let at = self.now();
        let mut now = running.now();
        let begins = match event {
            SessionEvent::AgentMessage { .. }
            | SessionEvent::AgentContent { .. }
            | SessionEvent::AgentThought { .. }
            | SessionEvent::Plan { .. } => false,
            SessionEvent::ToolCall(call) => {
                let begins = matches!(
                    call.status,
                    ToolCallStatus::Pending | ToolCallStatus::InProgress
                );
                if begins {
                    now.calls_open.insert(call.tool_call_id.clone());
                } else {
                    now.calls_open.remove(&call.tool_call_id);
                }
                begins
            }
            SessionEvent::ToolCallUpdate(update) => {
                let id = update.tool_call_id.as_str();
                let over = [ToolCallStatus::Completed, ToolCallStatus::Failed];
                if update.status.is_some_and(|status| over.contains(&status)) {
                    now.calls_open.remove(id);
                }
                // What a command it left running prints isn't the agent at work.
                let left = &now.background;
                if left
                    .iter()
                    .any(|left| left.tool_call_id.as_deref() == Some(id))
                {
                    return;
                }
                false
            }
            _ => return,
        };
        let trails = i64::try_from(self.times.trails.as_millis()).unwrap_or(i64::MAX);
        let trailing = now
            .last
            .turn_ended_at
            .is_some_and(|ended| at - ended < trails);
        // Heard before its turn is recorded as ended, or just after, it is still the turn's.
        if !begins && (now.turn.is_some() || trailing) {
            return;
        }
        now.last.worked_at = Some(at);
        now.wake_at = None;
    }

    /// Keeps what the agent says of what it left running, from an event it streamed, in a turn or between.
    pub(super) async fn heard_background(
        self: &Arc<Self>,
        running: &Arc<Running>,
        event: &SessionEvent,
    ) {
        match event {
            SessionEvent::BackgroundStarted {
                id,
                name,
                tool_call_id,
                output_path,
            } => {
                let left = LeftRunning {
                    id: id.clone(),
                    name: name.clone(),
                    tool_call_id: tool_call_id.clone(),
                    output_path: output_path.clone(),
                    ..LeftRunning::default()
                };
                self.left(running, left).await;
            }
            SessionEvent::ToolCallUpdate(update) => {
                let Some(more) = update
                    .says
                    .terminal
                    .as_ref()
                    .and_then(|said| said.output.as_deref())
                else {
                    return;
                };
                let of = Some(update.tool_call_id.as_str());
                for left in &mut running.now().background {
                    if left.tool_call_id.as_deref() == of {
                        left.printed = printed_more(&left.printed, more);
                    }
                }
            }
            SessionEvent::BackgroundOutput { id, output_path } => {
                for left in &mut running.now().background {
                    if left.id == *id {
                        left.output_path = Some(output_path.clone());
                    }
                }
            }
            SessionEvent::BackgroundEnded { id, end } => self.left_ended(running, id, *end).await,
            _ => {}
        }
    }

    /// One it left running: the thread has its tool call already, as the agent says what it left running once the call is
    /// made.
    async fn left(self: &Arc<Self>, running: &Arc<Running>, mut left: LeftRunning) {
        let call = match left.tool_call_id.clone() {
            Some(call) => self.call_item(&running.session_id, call).await,
            None => None,
        };
        let (content, printed) = match call {
            None => (None, String::new()),
            Some((item, content, kept)) => {
                // In the turn still, or kept when the turn ended.
                let recording = running
                    .now()
                    .turn
                    .as_ref()
                    .and_then(|turn| turn.recording.clone());
                let recording = recording.unwrap_or_else(|| running.between_items.clone());
                let printed = match (recording.output_of(&item), kept) {
                    (Some(so_far), _) => so_far.text,
                    (None, Some(sha256)) => self.kept_output(sha256).await,
                    (None, None) => String::new(),
                };
                (content, printed)
            }
        };
        left.command = command_of_call(content.as_ref(), &left.name);
        left.printed = printed;
        left.started_at = iso_of_millis(self.now());
        let id = left.id.clone();
        {
            let mut now = running.now();
            // Left running, its call is no longer one the agent has open.
            if let Some(call) = &left.tool_call_id {
                now.calls_open.remove(call);
            }
            now.background.retain(|one| one.id != id);
            now.background.push(left);
        }
        self.tell_background(running);
        let (core, of) = (self.clone(), running.clone());
        self.background.run(
            "Sessions.watchServing",
            &running.scope,
            |looping| async move {
                core.watch_serving(&looping, &of, &id).await;
            },
        );
    }

    async fn left_ended(&self, running: &Running, id: &str, end: BackgroundEnd) {
        let Some(left) = running
            .now()
            .background
            .iter()
            .find(|left| left.id == id)
            .cloned()
        else {
            return;
        };
        let code = match end {
            BackgroundEnd::Stopped => None,
            BackgroundEnd::Completed => exit_code_in(&printed_by(&left).await).or(Some(0)),
            BackgroundEnd::Failed => exit_code_in(&printed_by(&left).await),
        };
        let at = self.now();
        {
            let mut now = running.now();
            // Claude Code may start a turn of its own now (ADR-022).
            now.last.worked_at = Some(at);
            if now.turn.is_none() && end != BackgroundEnd::Stopped {
                now.wake_at = Some(at);
            }
            // Stopped, it goes, whoever stopped it. Ended by itself, it stays, to say how.
            if end == BackgroundEnd::Stopped {
                now.background.retain(|left| left.id != id);
            } else if let Some(left) = now.background.iter_mut().find(|left| left.id == id) {
                let at = iso_of_millis(at);
                left.ended = Some(LeftEnded { at, code });
            }
        }
        self.tell_background(running);
    }

    /// Tells watching clients what a session has left running, whole.
    fn tell_background(&self, running: &Running) {
        let background = running
            .now()
            .background
            .iter()
            .map(LeftRunning::shown)
            .collect();
        self.live.tell(LiveEvent::Background {
            thread_id: running.thread_id().to_owned(),
            background,
        });
    }

    /// Reads what one prints, now and then, until it says where it answers, it ends, or ten minutes go by.
    async fn watch_serving(&self, looping: &Loop, running: &Running, id: &str) {
        for _ in 0..SERVING_TRIES {
            let going = |left: &&LeftRunning| left.id == id && left.ended.is_none();
            let Some(left) = running.now().background.iter().find(going).cloned() else {
                return;
            };
            if let Some(url) = serving_at(&printed_by(&left).await) {
                let told = {
                    let mut now = running.now();
                    let left = now
                        .background
                        .iter_mut()
                        .find(|left| left.id == id && left.ended.is_none());
                    left.map(|left| left.url = Some(url)).is_some()
                };
                if told {
                    self.tell_background(running);
                }
                return;
            }
            looping.sleep(SERVING_EVERY).await;
        }
    }

    /// A session's tool call, by the agent's id for it: its item, what it says, and where what it printed is kept.
    async fn call_item(&self, session_id: &str, tool_call_id: String) -> Option<CallItem> {
        let session = session_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            first(
                connection,
                "SELECT id, content, json_extract(content, '$.output.sha256') FROM thread_items
                WHERE provider_session_id = ?1 AND tool_call_id = ?2",
                [&session, &tool_call_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        Json::parse(&row.get::<_, String>(1)?).ok(),
                        row.get(2)?,
                    ))
                },
            )
        });
        let found: Result<Option<CallItem>, ReadError> = read.await;
        found.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read the call that left a command running");
            None
        })
    }

    async fn kept_output(&self, sha256: String) -> String {
        let artifacts = self.artifacts.clone();
        let read = on_disk(move || artifacts.read(&sha256)).await;
        let bytes = read.flatten().unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// What one has printed: its file, where the agent says, else what came on its tool call.
async fn printed_by(left: &LeftRunning) -> String {
    let Some(path) = left.output_path.clone() else {
        return left.printed.clone();
    };
    on_disk(move || tail_of(Path::new(&path)))
        .await
        .unwrap_or_default()
}

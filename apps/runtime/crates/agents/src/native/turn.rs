//! One turn: the model is asked, what it asks for is done as Althar allows it, and it is asked again with what came of
//! it, until it asks for nothing more or the turn is stopped.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_kit::js;
use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;

use super::compact::{compact, estimated_size};
use super::session::Session;
use super::tools::{Image, Kind, Terminal, Tool};
use super::{
    Content, Failed, Initiator, NativeCall, NativeContent, NativeMessage, NativeModel,
    NativeProvider, NativeReply, NativeRequest, OfferedTool, Role, StopReason,
};
use crate::connection::rpc::Rpc;
use crate::json::{number_value, text};
use crate::registry::REFUSAL_META;

/// How many times a turn asks its model.
const STEPS: usize = 64;

/// Why a turn ended before it was done.
enum Ended {
    /// It was stopped.
    Stopped,
    /// It failed.
    Failed(Failed),
}

impl From<Failed> for Ended {
    fn from(failed: Failed) -> Self {
        Self::Failed(failed)
    }
}

/// A turn that runs.
pub(super) struct Turn {
    pub session: Arc<Session>,
    pub provider: Arc<dyn NativeProvider>,
    pub rpc: Rpc,
    pub signal: CancellationToken,
}

/// What a call came to.
struct Done {
    result: Content,
    failed: bool,
    terminal: Option<Terminal>,
}

/// What the person's prompt says, as a message says it.
fn user_content(blocks: Option<&Value>) -> Result<Content, Failed> {
    let blocks = blocks.and_then(Value::as_array).map(Vec::as_slice);
    let parts = blocks.unwrap_or_default().iter().map(|block| {
        let fields = block.as_object();
        let own = |name| text(fields, name).unwrap_or_default().to_owned();
        let kind = own("type");
        let resource = block.get("resource").and_then(Value::as_object);
        let said = match (kind.as_str(), text(resource, "text")) {
            ("image", _) => {
                return Ok(NativeContent::Image {
                    data: own("data"),
                    mime_type: own("mimeType"),
                });
            }
            ("text", _) => own("text"),
            ("resource", Some(said)) => {
                let uri = text(resource, "uri").unwrap_or_default();
                format!("Attached resource {uri}:\n{said}")
            }
            ("resource_link", _) => {
                let uri = own("uri");
                let path = path_of(&uri).unwrap_or(uri);
                format!(
                    "Attached {}: {path}. Inspect it with your tools.",
                    own("name")
                )
            }
            _ => {
                return Err(Failed(format!(
                    "This input type is not supported by Althar's native agent: {kind}."
                )));
            }
        };
        Ok(NativeContent::Text { text: said })
    });
    let parts = parts.collect::<Result<Vec<_>, _>>()?;
    let words: Option<Vec<&str>> = parts.iter().map(NativeContent::text).collect();
    Ok(match words {
        Some(words) => Content::Text(words.join("\n")),
        None => Content::Parts(parts),
    })
}

/// `fileURLToPath(uri)`; none for what isn't a file here, which stays its address.
fn path_of(uri: &str) -> Option<String> {
    let url = url::Url::parse(uri).ok()?;
    let coded = url.path().to_ascii_lowercase();
    // An encoded slash is part of no path.
    if url.scheme() != "file" || coded.contains("%2f") || (cfg!(windows) && coded.contains("%5c")) {
        return None;
    }
    let path = url.to_file_path().ok()?;
    path.to_str().map(str::to_owned)
}

/// The words of a content, each part's own.
fn texts(content: &Content) -> Vec<&str> {
    match content {
        Content::Text(text) => vec![text],
        Content::Parts(parts) => parts.iter().filter_map(NativeContent::text).collect(),
    }
}

/// A conversation as a model that reads no images is given it.
fn without_images(messages: Vec<Arc<NativeMessage>>) -> Vec<Arc<NativeMessage>> {
    let messages = messages.into_iter().map(|message| {
        let Content::Parts(parts) = &message.content else {
            return message;
        };
        let parts = parts.iter().map(|part| match part {
            NativeContent::Image { .. } => NativeContent::Text {
                text: "[An earlier image is unavailable to this model.]".to_owned(),
            },
            part => part.clone(),
        });
        let content = Content::Parts(parts.collect());
        Arc::new(NativeMessage {
            content,
            ..(*message).clone()
        })
    });
    messages.collect()
}

impl Turn {
    /// Runs it to its end, and gives what the prompt is answered with, or why it failed.
    pub async fn run(self, prompt: Option<&Value>) -> Result<Value, Failed> {
        let mut pending = Vec::new();
        let ended = self.steps(prompt, &mut pending).await;
        for id in pending {
            let why = "This action was interrupted before its result was confirmed. Inspect the current state before retrying it.";
            self.answer(id, Content::Text(why.to_owned()));
        }
        self.session.end();
        match ended {
            Ok(answer) => Ok(answer),
            Err(Ended::Failed(failed)) if !self.signal.is_cancelled() => Err(failed),
            Err(_) => Ok(json!({ "stopReason": "cancelled" })),
        }
    }

    fn update(&self, update: Value) {
        // Once the connection is closed, no one hears it, and the turn is stopped.
        let _ = self.rpc.notify(
            "session/update",
            json!({ "sessionId": self.session.id, "update": update }),
        );
    }

    fn says(&self, text: &str) {
        self.update(chunk(text));
    }

    fn uses(&self, used: f64, model: &NativeModel) {
        let (used, size) = (number_value(used), number_value(model.context));
        self.update(json!({ "sessionUpdate": "usage_update", "used": used, "size": size }));
    }

    fn answer(&self, id: String, content: Content) {
        let mut message = NativeMessage::new(Role::Tool, content);
        message.tool_call_id = Some(id);
        self.session.say(message);
    }

    fn check(&self) -> Result<(), Ended> {
        if self.signal.is_cancelled() {
            Err(Ended::Stopped)
        } else {
            Ok(())
        }
    }

    /// Work that is dropped where the turn is stopped.
    async fn unless_stopped<T>(
        &self,
        work: impl Future<Output = Result<T, Failed>>,
    ) -> Result<T, Ended> {
        tokio::select! {
            biased;
            () = self.signal.cancelled() => Err(Ended::Stopped),
            done = work => Ok(done?),
        }
    }

    async fn steps(
        &self,
        prompt: Option<&Value>,
        pending: &mut Vec<String>,
    ) -> Result<Value, Ended> {
        let session = &*self.session;
        let content = user_content(prompt)?;
        let settings = session.settings();
        let model = session
            .models
            .iter()
            .find(|model| model.id == settings.model);
        let model =
            model.ok_or_else(|| Failed::new("Choose an available GitHub Copilot model."))?;
        if matches!(&content, Content::Text(text) if js::trim(text) == "/compact") {
            self.unless_stopped(compact(session, &*self.provider, model, true))
                .await?;
            let size = estimated_size(&session.messages());
            self.uses((size / 3.0).ceil(), model);
            self.says("Compacted the conversation.");
            return Ok(json!({ "stopReason": "end_turn" }));
        }
        if !model.images && matches!(content, Content::Parts(_)) {
            let why = "This model cannot read images. Choose a Copilot model with image support.";
            return Err(Failed::new(why).into());
        }
        session.say(NativeMessage::new(Role::User, content));
        let (mut read, mut wrote) = (0.0, 0.0);
        let reads_only = settings.mode == "read-only";
        let available = session.tools.iter();
        let available: Vec<&Tool> = available
            .filter(|tool| !reads_only || !tool.writes)
            .collect();
        for step in 0..STEPS {
            self.check()?;
            self.unless_stopped(compact(session, &*self.provider, model, false))
                .await?;
            let effort = Some(settings.effort.clone()).filter(|effort| !effort.is_empty());
            let reply = self.asked(model, &available, effort, step == 0).await?;
            let mut message = NativeMessage::new(Role::Assistant, Content::Text(reply.text));
            message.tools = Some(reply.tools.clone());
            message.continuation = reply.continuation;
            session.say(message);
            pending.extend(reply.tools.iter().map(|call| call.id.clone()));
            let usage = reply.usage.unwrap_or_default();
            read += usage.input;
            wrote += usage.output;
            self.uses(usage.input + usage.output, model);
            if reply.tools.is_empty() {
                let stopped = match reply.stopped {
                    None => "end_turn",
                    Some(StopReason::MaxTokens) => "max_tokens",
                    Some(StopReason::Refusal) => "refusal",
                };
                return Ok(json!({
                    "stopReason": stopped,
                    "usage": {
                        "inputTokens": number_value(read),
                        "outputTokens": number_value(wrote),
                        "totalTokens": number_value(read + wrote),
                    },
                }));
            }
            for call in reply.tools {
                self.check()?;
                let tool = available.iter().find(|tool| tool.called() == call.name);
                let done = self.did(&call, tool.copied(), &settings.mode).await?;
                pending.retain(|id| *id != call.id);
                self.answer(call.id.clone(), done.result.clone());
                self.update(done.update(&call.id));
            }
        }
        Ok(json!({ "stopReason": "max_turn_requests" }))
    }

    /// Asks the model, saying what it says as it comes.
    async fn asked(
        &self,
        model: &NativeModel,
        available: &[&Tool],
        effort: Option<String>,
        first: bool,
    ) -> Result<NativeReply, Ended> {
        let messages = self.session.messages();
        let streamed = Arc::new(AtomicBool::new(false));
        let offered = available.iter().map(|tool| OfferedTool {
            name: tool.called().to_owned(),
            description: tool.description.clone(),
            input_schema: tool.input_schema.clone(),
        });
        let request = NativeRequest {
            model: model.clone(),
            messages: if model.images {
                messages
            } else {
                without_images(messages)
            },
            tools: offered.collect(),
            initiator: if first {
                Initiator::User
            } else {
                Initiator::Agent
            },
            session_id: self.session.id.clone(),
            effort,
            purpose: None,
            on_text: {
                let (rpc, id) = (self.rpc.clone(), self.session.id.clone());
                let streamed = Arc::clone(&streamed);
                Arc::new(move |text| {
                    streamed.store(true, Ordering::Relaxed);
                    let said = json!({ "sessionId": id, "update": chunk(text) });
                    let _ = rpc.notify("session/update", said);
                })
            },
        };
        let reply = self.unless_stopped(self.provider.complete(request)).await?;
        self.check()?;
        if !streamed.load(Ordering::Relaxed) && !reply.text.is_empty() {
            self.says(&reply.text);
        }
        Ok(reply)
    }

    /// Does what a call asks for, as Althar allows it. What fails is told to the model; only a stop ends the turn.
    async fn did(&self, call: &NativeCall, tool: Option<&Tool>, mode: &str) -> Result<Done, Ended> {
        let mut announced = false;
        let done = match tool {
            Some(tool) => self.allowed(call, tool, &mut announced).await,
            None => Err(Failed(format!(
                "This tool is unavailable in {mode} mode: {}.",
                call.name
            ))),
        };
        let failed = match done {
            Ok(done) => return Ok(done),
            Err(failed) => failed,
        };
        self.check()?;
        if !announced {
            self.update(json!({
                "sessionUpdate": "tool_call",
                "toolCallId": call.id,
                "title": tool.map_or(&call.name, |tool| &tool.name),
                "kind": tool.map_or(Kind::Other, |tool| tool.kind),
                "status": "pending",
                "rawInput": call.input,
            }));
        }
        Ok(Done {
            result: Content::Text(failed.0),
            failed: true,
            terminal: None,
        })
    }

    async fn allowed(
        &self,
        call: &NativeCall,
        tool: &Tool,
        announced: &mut bool,
    ) -> Result<Done, Failed> {
        let bench = &self.session.bench;
        let path = tool.path(bench, &call.input).await?;
        let mut input = call.input.clone();
        input.insert("cwd".to_owned(), bench.cwd.clone().into());
        let mut asked = Map::new();
        for (name, value) in [
            ("toolCallId", json!(call.id)),
            ("title", json!(tool.name)),
            ("kind", json!(tool.kind)),
            ("status", json!("pending")),
            ("rawInput", Value::Object(input)),
        ] {
            asked.insert(name.to_owned(), value);
        }
        if let Some(path) = &path {
            asked.insert("locations".to_owned(), json!([{ "path": path }]));
        }
        let mut said = Map::new();
        said.insert("sessionUpdate".to_owned(), "tool_call".into());
        said.extend(asked.clone());
        self.update(Value::Object(said));
        *announced = true;
        self.permitted(asked).await?;
        // A link made while the person decided would take what they allowed elsewhere.
        if path.is_some() && tool.path(bench, &call.input).await? != path {
            let why = "The file’s location changed while permission was pending. Ask again.";
            return Err(Failed::new(why));
        }
        self.update(json!({
            "sessionUpdate": "tool_call_update", "toolCallId": call.id, "status": "in_progress",
        }));
        let output = tool.run(bench, &call.input, &self.signal).await?;
        let failed = output.terminal.as_ref();
        let failed = failed.is_some_and(|terminal| terminal.code != Some(0));
        let plain = tool.answers_words();
        let images = output.images.into_iter();
        let images =
            images.map(|Image { data, mime_type }| NativeContent::Image { data, mime_type });
        let words = NativeContent::Text { text: output.text };
        Ok(Done {
            result: match words {
                NativeContent::Text { text } if plain => Content::Text(text),
                words => Content::Parts(std::iter::once(words).chain(images).collect()),
            },
            failed,
            terminal: output.terminal,
        })
    }

    /// Asks Althar whether it may be done.
    async fn permitted(&self, call: Map<String, Value>) -> Result<(), Failed> {
        let asked = json!({
            "sessionId": self.session.id,
            "toolCall": call,
            "options": [
                { "optionId": "allow", "name": "Allow once", "kind": "allow_once" },
                { "optionId": "reject", "name": "Decline", "kind": "reject_once" },
            ],
        });
        let stopped = || Failed::new("The turn was stopped.");
        let answer = tokio::select! {
            biased;
            () = self.signal.cancelled() => return Err(stopped()),
            answer = self.rpc.ask("session/request_permission", asked) => answer,
        };
        let answer = answer.map_err(|error| {
            let why = error.get("message").and_then(Value::as_str);
            Failed::new(why.unwrap_or("The tool could not complete."))
        })?;
        let outcome = answer.get("outcome").and_then(Value::as_object);
        if text(outcome, "outcome") == Some("selected")
            && text(outcome, "optionId") == Some("allow")
        {
            return if self.signal.is_cancelled() {
                Err(stopped())
            } else {
                Ok(())
            };
        }
        let reason = text(answer.get("_meta").and_then(Value::as_object), REFUSAL_META);
        Err(Failed::new(reason.unwrap_or(
            "Althar declined this action. Continue without it.",
        )))
    }
}

fn chunk(text: &str) -> Value {
    json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } })
}

impl Done {
    fn update(&self, id: &str) -> Value {
        let content: Value = match (&self.terminal, &self.result) {
            (Some(_), _) => json!([]),
            (None, Content::Text(text)) => {
                json!([{ "type": "content", "content": { "type": "text", "text": text } }])
            }
            (None, Content::Parts(parts)) => {
                let parts = parts.iter();
                parts
                    .map(|part| json!({ "type": "content", "content": part }))
                    .collect()
            }
        };
        let raw = match &self.result {
            Content::Text(text) => json!(text),
            parts @ Content::Parts(_) => json!(texts(parts)),
        };
        let mut update = json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": id,
            "status": if self.failed { "failed" } else { "completed" },
            "rawOutput": raw,
            "content": content,
        });
        if let Some(terminal) = &self.terminal {
            update["_meta"] = json!({
                "terminal_output_delta": { "data": texts(&self.result).join("\n") },
                "terminal_exit": { "exit_code": terminal.code, "signal": terminal.signal },
            });
        }
        update
    }
}
